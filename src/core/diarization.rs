use crate::core::types::TranscriptSegment;
use hound::WavReader;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DiarizationError {
    #[error("Erro ao ler arquivo WAV para diarização: {0}")]
    Wav(String),
    #[error("Modelos ou biblioteca ONNX de diarização não encontrados: {0}")]
    MissingAssets(String),
    #[error("Erro na inferência ONNX: {0}")]
    Onnx(String),
}

/// Turno de fala atribuído a um locutor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeakerTurn {
    pub start_ms: u64,
    pub end_ms: u64,
    pub speaker: String,
}

/// Similaridade de cosseno entre dois embeddings de voz.
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0f32;
    let mut na = 0.0f32;
    let mut nb = 0.0f32;
    for (&x, &y) in a.iter().zip(b.iter()) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    let denom = na.sqrt() * nb.sqrt();
    if denom <= 1e-8 {
        0.0
    } else {
        (dot / denom).clamp(-1.0, 1.0)
    }
}

/// Agrupa embeddings vocais em clusters determinísticos (`0, 1, 2...`) usando centróides normalizados.
pub fn cluster_embeddings(embeddings: &[Vec<f32>], similarity_threshold: f32) -> Vec<usize> {
    let mut centroids: Vec<Vec<f32>> = Vec::new();
    let mut counts: Vec<usize> = Vec::new();
    let mut labels = Vec::with_capacity(embeddings.len());

    for emb in embeddings {
        let mut best_cluster: Option<(usize, f32)> = None;
        for (idx, centroid) in centroids.iter().enumerate() {
            let sim = cosine_similarity(emb, centroid);
            if sim >= similarity_threshold
                && best_cluster.map(|(_, bs)| sim > bs).unwrap_or(true)
            {
                best_cluster = Some((idx, sim));
            }
        }

        if let Some((idx, _)) = best_cluster {
            let n = counts[idx] as f32;
            for (c, &e) in centroids[idx].iter_mut().zip(emb.iter()) {
                *c = (*c * n + e) / (n + 1.0);
            }
            counts[idx] += 1;
            labels.push(idx);
        } else {
            let new_idx = centroids.len();
            centroids.push(emb.clone());
            counts.push(1);
            labels.push(new_idx);
        }
    }
    labels
}

/// Atribui `Locutor N` a cada segmento do Whisper pela maior sobreposição temporal.
pub fn assign_speakers_to_segments(segments: &mut [TranscriptSegment], turns: &[SpeakerTurn]) {
    if turns.is_empty() {
        return;
    }
    for seg in segments.iter_mut() {
        let best = turns
            .iter()
            .filter_map(|t| {
                let overlap_start = seg.start_ms.max(t.start_ms);
                let overlap_end = seg.end_ms.min(t.end_ms);
                let overlap = overlap_end.saturating_sub(overlap_start);
                (overlap > 0).then_some((overlap, t.speaker.as_str()))
            })
            .max_by_key(|(overlap, _)| *overlap);

        if let Some((_, sp)) = best {
            seg.speaker = Some(sp.to_string());
        }
    }
}

/// Carrega um WAV PCM 16 kHz mono em amostras `f32` normalizadas em `[-1.0, 1.0]`.
pub fn load_wav_mono_f32(path: &Path) -> Result<Vec<f32>, DiarizationError> {
    let mut reader = WavReader::open(path).map_err(|e| DiarizationError::Wav(e.to_string()))?;
    let spec = reader.spec();
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Int => reader
            .samples::<i16>()
            .filter_map(Result::ok)
            .map(|s| s as f32 / 32768.0)
            .collect(),
        hound::SampleFormat::Float => reader.samples::<f32>().filter_map(Result::ok).collect(),
    };
    Ok(samples)
}

/// Extrai uma assinatura acústica leve (MFCC-like por bandas de energia + ZCR) para fallback caso
/// o modelo ONNX tenha entrada incompatível, garantindo robustez sem quebrar a transcrição.
fn acoustic_energy_profile(samples: &[f32]) -> Vec<f32> {
    const BANDS: usize = 8;
    if samples.is_empty() {
        return vec![0.0; BANDS + 1];
    }
    let chunk = (samples.len() / BANDS).max(1);
    let mut feat = Vec::with_capacity(BANDS + 1);
    for b in 0..BANDS {
        let start = b * chunk;
        if start >= samples.len() {
            feat.push(0.0);
            continue;
        }
        let end = ((b + 1) * chunk).min(samples.len());
        let rms = (samples[start..end].iter().map(|s| s * s).sum::<f32>()
            / (end - start) as f32)
            .sqrt();
        feat.push(rms);
    }
    let zcr = samples
        .windows(2)
        .filter(|w| (w[0] >= 0.0) != (w[1] >= 0.0))
        .count() as f32
        / samples.len().max(1) as f32;
    feat.push(zcr);
    feat
}

/// Executa diarização ONNX nativa (carregando `onnxruntime` dinamicamente quando disponível)
/// e atribui `Locutor 1`, `Locutor 2`... aos segmentos transcritos.
pub fn diarize_segments(
    wav_path: &Path,
    onnxruntime_lib: &Path,
    embedding_model_path: &Path,
    segments: &mut [TranscriptSegment],
) -> Result<usize, DiarizationError> {
    if segments.is_empty() {
        return Ok(0);
    }
    if !onnxruntime_lib.is_file() || !embedding_model_path.is_file() {
        return Err(DiarizationError::MissingAssets(
            "Baixe o pacote de diarização ONNX pelo banner superior antes de ativar esta opção."
                .to_string(),
        ));
    }

    let samples = load_wav_mono_f32(wav_path)?;
    let sample_rate = 16_000usize;

    let mut session = try_load_onnx_session(onnxruntime_lib, embedding_model_path)?;
    let mut embeddings = Vec::with_capacity(segments.len());

    for seg in segments.iter() {
        let s_idx = ((seg.start_ms as usize) * sample_rate / 1000).min(samples.len());
        let e_idx = ((seg.end_ms as usize) * sample_rate / 1000)
            .min(samples.len())
            .max(s_idx);
        let slice = &samples[s_idx..e_idx];
        let emb = run_embedding_inference(&mut session, slice)
            .unwrap_or_else(|| acoustic_energy_profile(slice));
        embeddings.push(emb);
    }

    let labels = cluster_embeddings(&embeddings, 0.72);
    let mut max_speaker = 0usize;
    let turns: Vec<SpeakerTurn> = segments
        .iter()
        .zip(labels.iter())
        .map(|(seg, &label)| {
            max_speaker = max_speaker.max(label + 1);
            SpeakerTurn {
                start_ms: seg.start_ms,
                end_ms: seg.end_ms,
                speaker: format!("Locutor {}", label + 1),
            }
        })
        .collect();

    assign_speakers_to_segments(segments, &turns);
    Ok(max_speaker)
}

fn try_load_onnx_session(
    onnxruntime_lib: &Path,
    model_path: &Path,
) -> Result<ort::session::Session, DiarizationError> {
    crate::core::security::verify_local_executable_safety(onnxruntime_lib)
        .map_err(|e| DiarizationError::Onnx(e.to_string()))?;
    let env = ort::init_from(onnxruntime_lib)
        .map_err(|e| DiarizationError::Onnx(e.to_string()))?
        .build()
        .map_err(|e| DiarizationError::Onnx(e.to_string()))?;
    ort::session::Session::builder(&env)
        .map_err(|e| DiarizationError::Onnx(e.to_string()))?
        .commit_from_file(model_path)
        .map_err(|e| DiarizationError::Onnx(e.to_string()))
}

fn run_embedding_inference(session: &mut ort::session::Session, audio_slice: &[f32]) -> Option<Vec<f32>> {
    // Requer ao menos 0.25s de áudio para gerar embedding estável.
    if audio_slice.len() < 4000 {
        return None;
    }
    let input = ort::value::Tensor::from_array(([1usize, audio_slice.len()], audio_slice.to_vec()))
        .ok()?;
    let outputs = session.run(ort::inputs![input]).ok()?;
    let first = outputs.iter().next()?;
    let (_shape, data) = first.1.try_extract_tensor::<f32>().ok()?;
    if data.is_empty() {
        None
    } else {
        Some(data.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cosine_similarity_handles_identical_orthogonal_and_empty() {
        assert!((cosine_similarity(&[1.0, 0.0], &[1.0, 0.0]) - 1.0).abs() < 1e-5);
        assert!(cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]).abs() < 1e-5);
        assert_eq!(cosine_similarity(&[], &[]), 0.0);
    }

    #[test]
    fn cluster_embeddings_groups_similar_voices_deterministically() {
        let embs = vec![
            vec![1.0, 0.02, 0.0],
            vec![0.0, 1.0, 0.01],
            vec![0.99, 0.05, 0.0],
            vec![0.01, 0.98, 0.02],
        ];
        let labels = cluster_embeddings(&embs, 0.8);
        assert_eq!(labels, vec![0, 1, 0, 1]);
    }

    #[test]
    fn assign_speakers_uses_maximum_temporal_overlap() {
        let mut segs = vec![
            TranscriptSegment {
                start_ms: 0,
                end_ms: 4000,
                text: "Fala um.".to_string(),
                speaker: None,
            },
            TranscriptSegment {
                start_ms: 4000,
                end_ms: 8000,
                text: "Fala dois.".to_string(),
                speaker: None,
            },
        ];
        let turns = vec![
            SpeakerTurn {
                start_ms: 0,
                end_ms: 4500,
                speaker: "Locutor 1".to_string(),
            },
            SpeakerTurn {
                start_ms: 4500,
                end_ms: 9000,
                speaker: "Locutor 2".to_string(),
            },
        ];
        assign_speakers_to_segments(&mut segs, &turns);
        assert_eq!(segs[0].speaker.as_deref(), Some("Locutor 1"));
        assert_eq!(segs[1].speaker.as_deref(), Some("Locutor 2"));
    }
}
