use crate::core::audio::{extract_and_normalize_wav, probe_media, split_wav_into_chunks};
use crate::core::checkpoint::{compute_checkpoint_key, TranscriptionCheckpoint};
use crate::core::dependencies::AppPaths;
use crate::core::diarization::diarize_segments;
use crate::core::export::export_all;
use crate::core::hardware::recommended_threads;
use crate::core::report::{ReportInput, TranscriptionReport};
use crate::core::security::{
    log_security_event, restrict_dir_permissions, set_confidential_logging, verify_managed_binary,
    zeroize_segments, SecuritySeverity, TempDirGuard,
};
use crate::core::types::{
    ComputeBackend, EtaEstimator, JobProgress, Language, OutputConfig, PipelineStage,
    ResourceProfile, WhisperModel,
};
use crate::core::whisper::{is_gpu_runtime_error, transcribe_chunk, TranscribeChunkRequest};
use crossbeam_channel::Sender;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// Configuração imutável de um lote enviado ao worker de transcrição.
#[derive(Debug, Clone)]
pub struct BatchConfig {
    pub paths: AppPaths,
    pub files: Vec<PathBuf>,
    pub backend: ComputeBackend,
    pub resource_profile: ResourceProfile,
    pub physical_cores: usize,
    pub model: WhisperModel,
    pub language: Language,
    pub glossary_prompt: String,
    pub diarization_enabled: bool,
    pub resume_checkpoints: bool,
    pub confidential_mode: bool,
    pub output_config: OutputConfig,
}

/// Eventos enviados do worker para a thread de GUI (um único escritor por job).
#[derive(Debug, Clone)]
pub enum PipelineEvent {
    JobStarted { file_path: PathBuf },
    Progress(JobProgress),
    JobCompleted {
        file_path: PathBuf,
        report: TranscriptionReport,
    },
    JobFailed { file_path: PathBuf, error: String },
    JobCanceled { file_path: PathBuf },
    BatchFinished,
}

/// Calcula o progresso geral ponderado em `[0.0, 1.0]`.
/// Pesos: extração/regulagem 15%, split 3%, transcrição 72%, diarização 7%, exportação 3%.
pub fn overall_progress_fraction(stage: &PipelineStage, diarization_enabled: bool) -> f64 {
    let trans_weight = if diarization_enabled { 0.72 } else { 0.79 };
    match stage {
        PipelineStage::Inspecting => 0.01,
        PipelineStage::ExtractingAudio { percent } => 0.02 + (*percent as f64).clamp(0.0, 1.0) * 0.13,
        PipelineStage::SplittingAudio => 0.16,
        PipelineStage::Transcribing {
            chunk,
            total,
            chunk_percent,
        } => {
            let t = (*total).max(1) as f64;
            let done = chunk.saturating_sub(1) as f64;
            let frac = ((done + (*chunk_percent as f64).clamp(0.0, 1.0)) / t).clamp(0.0, 1.0);
            0.18 + frac * trans_weight
        }
        PipelineStage::Diarizing => 0.93,
        PipelineStage::Exporting => 0.98,
        PipelineStage::Completed => 1.0,
    }
}

/// Verifica se um arquivo já possui checkpoint parcial retomável.
pub fn inspect_resumable_checkpoint(
    paths: &AppPaths,
    file: &Path,
    model: WhisperModel,
    language: Language,
) -> Option<(usize, usize)> {
    let key = compute_checkpoint_key(file, model, language).ok()?;
    let cp = TranscriptionCheckpoint::load(&paths.checkpoints_dir, &key).ok()??;
    if cp.completed_chunks.is_empty() || cp.total_chunks == 0 {
        return None;
    }
    Some((cp.completed_chunks.len(), cp.total_chunks))
}

/// Executa uma fila de arquivos em sequência em thread dedicada.
pub fn run_batch(mut config: BatchConfig, cancel: Arc<AtomicBool>, tx: Sender<PipelineEvent>) {
    let files = config.files.clone();
    for file_path in &files {
        if cancel.load(Ordering::Relaxed) {
            let _ = tx.send(PipelineEvent::JobCanceled {
                file_path: file_path.clone(),
            });
            continue;
        }
        let _ = tx.send(PipelineEvent::JobStarted {
            file_path: file_path.clone(),
        });
        match process_single_file(&config, file_path, &cancel, &tx) {
            Ok(report) => {
                if report.export_fallback_notice.is_some() {
                    config.output_config.output_dir = Some(config.paths.fallback_exports_dir());
                }
                let _ = tx.send(PipelineEvent::JobCompleted {
                    file_path: file_path.clone(),
                    report,
                });
            }
            Err(JobError::Canceled) => {
                let _ = tx.send(PipelineEvent::JobCanceled {
                    file_path: file_path.clone(),
                });
            }
            Err(JobError::Failed(error)) => {
                let _ = tx.send(PipelineEvent::JobFailed {
                    file_path: file_path.clone(),
                    error,
                });
            }
        }
    }
    let _ = tx.send(PipelineEvent::BatchFinished);
}

enum JobError {
    Canceled,
    Failed(String),
}

fn process_single_file(
    config: &BatchConfig,
    file_path: &Path,
    cancel: &AtomicBool,
    tx: &Sender<PipelineEvent>,
) -> Result<TranscriptionReport, JobError> {
    config
        .paths
        .ensure_dirs()
        .map_err(|e| JobError::Failed(format!("Falha ao criar diretórios internos: {}", e)))?;

    let job_start = Instant::now();
    let mut eta = EtaEstimator::new();
    let emit = |eta: &mut EtaEstimator, stage: PipelineStage, rt_factor: Option<f64>| {
        let elapsed = job_start.elapsed().as_secs_f64();
        let frac = overall_progress_fraction(&stage, config.diarization_enabled);
        let eta_secs = eta.update(frac, elapsed);
        let _ = tx.send(PipelineEvent::Progress(JobProgress {
            file_path: file_path.to_path_buf(),
            stage,
            overall_percent: (frac * 100.0) as f32,
            elapsed_secs: elapsed,
            eta_secs,
            realtime_factor: rt_factor,
        }));
    };

    set_confidential_logging(config.confidential_mode);
    emit(&mut eta, PipelineStage::Inspecting, None);
    let manifest_path = config.paths.integrity_manifest_file();
    let ffmpeg = config.paths.ffmpeg_binary();
    let ffprobe = config.paths.ffprobe_binary();
    let whisper_cli = config.paths.whisper_cli_binary();
    let model_path = config.paths.whisper_model_path(config.model);

    for bin in [&ffmpeg, &ffprobe, &whisper_cli, &model_path] {
        verify_managed_binary(&config.paths.root_dir, &manifest_path, bin)
            .map_err(|e| JobError::Failed(e.to_string()))?;
    }

    let meta = probe_media(&ffprobe, file_path).map_err(|e| JobError::Failed(e.to_string()))?;
    let key = compute_checkpoint_key(file_path, config.model, config.language)
        .map_err(|e| JobError::Failed(e.to_string()))?;

    let job_work_dir = config.paths.work_dir.join(&key);
    fs::create_dir_all(&job_work_dir)
        .map_err(|e| JobError::Failed(format!("Falha ao criar pasta temporária: {}", e)))?;
    restrict_dir_permissions(&job_work_dir);
    let _work_dir_guard = TempDirGuard::new(job_work_dir.clone());
    let full_wav = job_work_dir.join("normalized_16k_mono.wav");

    let extract_start = Instant::now();
    extract_and_normalize_wav(
        &ffmpeg,
        file_path,
        &full_wav,
        meta.duration_secs,
        cancel,
        |pct| emit(&mut eta, PipelineStage::ExtractingAudio { percent: pct }, None),
    )
    .map_err(|e| map_cancel_or_fail(e.to_string(), cancel))?;

    emit(&mut eta, PipelineStage::SplittingAudio, None);
    let chunks_dir = job_work_dir.join("chunks");
    let chunks = split_wav_into_chunks(&ffmpeg, &full_wav, &chunks_dir, meta.duration_secs, cancel)
        .map_err(|e| map_cancel_or_fail(e.to_string(), cancel))?;
    let extract_time_secs = extract_start.elapsed().as_secs_f64();

    let allow_checkpoint_disk = !config.confidential_mode;
    let existing_cp = if allow_checkpoint_disk && config.resume_checkpoints {
        TranscriptionCheckpoint::load(&config.paths.checkpoints_dir, &key)
            .ok()
            .flatten()
            .filter(|cp| cp.total_chunks == chunks.len())
    } else {
        None
    };

    let resumed_from_checkpoint = existing_cp
        .as_ref()
        .map(|cp| !cp.completed_chunks.is_empty())
        .unwrap_or(false);

    let mut checkpoint = existing_cp.unwrap_or_else(|| {
        TranscriptionCheckpoint::new(
            key.clone(),
            file_path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| file_path.display().to_string()),
            config.model,
            config.language,
            chunks.len(),
        )
    });

    let threads = recommended_threads(config.physical_cores, config.resource_profile);
    let mut use_gpu = config.backend.uses_gpu();
    let mut effective_backend = config.backend.clone();
    let transcribe_start = Instant::now();
    let total_chunks = chunks.len();
    let mut processed_audio_ms = 0u64;

    for chunk in &chunks {
        if cancel.load(Ordering::Relaxed) {
            return Err(JobError::Canceled);
        }
        if checkpoint.is_chunk_done(chunk.index) {
            processed_audio_ms += chunk.end_ms.saturating_sub(chunk.start_ms);
            emit(
                &mut eta,
                PipelineStage::Transcribing {
                    chunk: chunk.index + 1,
                    total: total_chunks,
                    chunk_percent: 1.0,
                },
                None,
            );
            continue;
        }

        let chunk_num = chunk.index + 1;
        let chunk_dur_ms = chunk.end_ms.saturating_sub(chunk.start_ms);
        let run_chunk = |gpu_flag: bool, eta: &mut EtaEstimator| {
            transcribe_chunk(
                TranscribeChunkRequest {
                    whisper_cli: &whisper_cli,
                    model_path: &model_path,
                    chunk_wav: &chunk.path,
                    work_dir: &job_work_dir,
                    chunk_index: chunk.index,
                    chunk_offset_ms: chunk.start_ms,
                    language: config.language,
                    threads,
                    glossary_prompt: &config.glossary_prompt,
                    use_gpu: gpu_flag,
                },
                cancel,
                |pct| {
                    let trans_elapsed = transcribe_start.elapsed().as_secs_f64();
                    let est_done_secs =
                        (processed_audio_ms as f64 + chunk_dur_ms as f64 * pct as f64) / 1000.0;
                    let rt = (trans_elapsed > 0.5 && est_done_secs > 0.1)
                        .then_some(est_done_secs / trans_elapsed);
                    emit(
                        eta,
                        PipelineStage::Transcribing {
                            chunk: chunk_num,
                            total: total_chunks,
                            chunk_percent: pct,
                        },
                        rt,
                    );
                },
            )
        };

        let segs = match run_chunk(use_gpu, &mut eta) {
            Ok(s) => s,
            Err(err)
                if use_gpu
                    && !cancel.load(Ordering::Relaxed)
                    && is_gpu_runtime_error(&err.to_string()) =>
            {
                log_security_event(
                    &config.paths.root_dir,
                    "gpu_fallback_cpu",
                    SecuritySeverity::Warning,
                    &err.to_string(),
                );
                use_gpu = false;
                effective_backend = ComputeBackend::Cpu;
                run_chunk(false, &mut eta).map_err(|e| map_cancel_or_fail(e.to_string(), cancel))?
            }
            Err(err) => return Err(map_cancel_or_fail(err.to_string(), cancel)),
        };

        processed_audio_ms += chunk_dur_ms;
        checkpoint.record_chunk(chunk.index, segs);
        if allow_checkpoint_disk {
            let _ = checkpoint.save_atomic(&config.paths.checkpoints_dir);
        }
    }

    let transcribe_time_secs = transcribe_start.elapsed().as_secs_f64();
    let mut segments = checkpoint.merged_segments();
    if config.confidential_mode {
        for segs in checkpoint.completed_chunks.values_mut() {
            zeroize_segments(segs);
        }
        checkpoint.completed_chunks.clear();
    }

    let finalize_res: Result<TranscriptionReport, JobError> = (|| {
        if config.output_config.normalize_itapeva_toponyms {
            let _ = crate::core::toponyms::normalize_segments(&mut segments);
        }

        let mut diarize_time_secs = 0.0;
        if config.diarization_enabled {
            emit(&mut eta, PipelineStage::Diarizing, None);
            let ort_lib = config.paths.onnxruntime_lib_path();
            let emb_model = config.paths.diarization_embedding_model();
            for asset in [&ort_lib, &emb_model] {
                verify_managed_binary(&config.paths.root_dir, &manifest_path, asset)
                    .map_err(|e| JobError::Failed(e.to_string()))?;
            }
            let d_start = Instant::now();
            diarize_segments(&full_wav, &ort_lib, &emb_model, &mut segments)
                .map_err(|e| JobError::Failed(e.to_string()))?;
            diarize_time_secs = d_start.elapsed().as_secs_f64();
        }

        emit(&mut eta, PipelineStage::Exporting, None);
        let output_dir = config
            .output_config
            .output_dir
            .clone()
            .or_else(|| file_path.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));

        let source_name = file_path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| file_path.display().to_string());

        let mut report = TranscriptionReport::build(ReportInput {
            source_file: source_name,
            source_size_bytes: meta.file_size_bytes,
            audio_duration_secs: meta.duration_secs,
            extract_time_secs,
            transcribe_time_secs,
            diarize_time_secs,
            backend: effective_backend,
            resource_profile: config.resource_profile,
            threads_used: threads,
            model: config.model,
            language: config.language,
            diarization_enabled: config.diarization_enabled,
            resumed_from_checkpoint,
            segments: &segments,
            output_files: vec![],
        });

        let written = match export_all(
            file_path,
            &output_dir,
            &segments,
            &config.output_config,
            Some(&report),
        ) {
            Ok(files) => files,
            Err(err) if err.is_permission_denied() => {
                let fallback_dir = config.paths.fallback_exports_dir();
                fs::create_dir_all(&fallback_dir).map_err(|e| JobError::Failed(e.to_string()))?;
                restrict_dir_permissions(&fallback_dir);
                log_security_event(
                    &config.paths.root_dir,
                    "export_permission_denied_fallback",
                    SecuritySeverity::Warning,
                    &format!("{} -> {}", output_dir.display(), fallback_dir.display()),
                );
                report.export_fallback_notice = Some(format!(
                    "Transcrição salva com segurança em '{}' (o Windows bloqueou a gravação em '{}', provavelmente por Proteção contra Ransomware). Essa pasta segura foi definida como destino padrão para as próximas transcrições.",
                    fallback_dir.display(),
                    output_dir.display()
                ));
                export_all(
                    file_path,
                    &fallback_dir,
                    &segments,
                    &config.output_config,
                    Some(&report),
                )
                .map_err(|e| JobError::Failed(e.to_string()))?
            }
            Err(err) => return Err(JobError::Failed(err.to_string())),
        };
        report.output_files = written;
        emit(&mut eta, PipelineStage::Completed, Some(report.realtime_factor));
        Ok(report)
    })();

    if config.confidential_mode {
        zeroize_segments(&mut segments);
    }

    let report = finalize_res?;

    // Limpa checkpoint e diretório temporário após conclusão bem-sucedida.
    let _ = TranscriptionCheckpoint::remove(&config.paths.checkpoints_dir, &key);
    let _ = fs::remove_dir_all(&job_work_dir);

    Ok(report)
}

fn map_cancel_or_fail(msg: String, cancel: &AtomicBool) -> JobError {
    if cancel.load(Ordering::Relaxed) {
        JobError::Canceled
    } else {
        JobError::Failed(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overall_progress_is_monotonic_across_stages() {
        let p1 = overall_progress_fraction(&PipelineStage::Inspecting, true);
        let p2 = overall_progress_fraction(&PipelineStage::ExtractingAudio { percent: 0.5 }, true);
        let p3 = overall_progress_fraction(&PipelineStage::SplittingAudio, true);
        let p4 = overall_progress_fraction(
            &PipelineStage::Transcribing {
                chunk: 1,
                total: 2,
                chunk_percent: 0.5,
            },
            true,
        );
        let p5 = overall_progress_fraction(
            &PipelineStage::Transcribing {
                chunk: 2,
                total: 2,
                chunk_percent: 0.9,
            },
            true,
        );
        let p6 = overall_progress_fraction(&PipelineStage::Diarizing, true);
        let p7 = overall_progress_fraction(&PipelineStage::Exporting, true);
        let p8 = overall_progress_fraction(&PipelineStage::Completed, true);

        assert!(p1 < p2 && p2 < p3 && p3 < p4 && p4 < p5 && p5 < p6 && p6 < p7 && p7 < p8);
        assert_eq!(p8, 1.0);
    }

    #[test]
    fn eta_estimator_converges_and_handles_early_phase() {
        let mut est = EtaEstimator::new();
        assert!(est.update(0.01, 1.0).is_none());
        let first = est.update(0.25, 10.0).expect("deve estimar em 25%");
        assert!((first - 30.0).abs() < 1.0);
        let done = est.update(1.0, 40.0).unwrap();
        assert_eq!(done, 0.0);
    }
}
