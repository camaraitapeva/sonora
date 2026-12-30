use crate::core::hardware::configure_low_priority;
use crate::core::security::{read_to_string_limited, safe_cli_path, MAX_TRANSCRIPT_JSON_BYTES};
use crate::core::types::{Language, TranscriptSegment};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum WhisperError {
    #[error("Transcrição cancelada pelo usuário.")]
    Canceled,
    #[error("Falha ao executar whisper-cli: {0}")]
    ProcessFailed(String),
    #[error("Erro ao interpretar saída JSON do Whisper: {0}")]
    InvalidJson(String),
    #[error("Erro de E/S no motor Whisper: {0}")]
    Io(#[from] std::io::Error),
}

/// Monta os argumentos do `whisper-cli` garantindo idioma, glossário, threads e backend.
pub fn build_whisper_args(
    model_path: &Path,
    audio_path: &Path,
    output_prefix: &Path,
    language: Language,
    threads: usize,
    glossary_prompt: &str,
    use_gpu: bool,
) -> Vec<String> {
    let mut args = vec![
        "-m".to_string(),
        safe_cli_path(model_path).to_string_lossy().to_string(),
        "-f".to_string(),
        safe_cli_path(audio_path).to_string_lossy().to_string(),
        "-l".to_string(),
        language.whisper_code().to_string(),
        "-t".to_string(),
        threads.max(1).to_string(),
        "-oj".to_string(),
        "-of".to_string(),
        safe_cli_path(output_prefix).to_string_lossy().to_string(),
        "--print-progress".to_string(),
    ];
    let trimmed_prompt = glossary_prompt.trim();
    if !trimmed_prompt.is_empty() {
        args.push("--prompt".to_string());
        args.push(trimmed_prompt.to_string());
    }
    if !use_gpu {
        args.push("-ng".to_string());
    }
    args
}

/// Faz parsing de `whisper_print_progress_callback: progress =  42%`.
pub fn parse_whisper_progress_line(line: &str) -> Option<f32> {
    let marker = "progress =";
    let idx = line.find(marker)?;
    let rest = line[idx + marker.len()..].trim();
    let num = rest.split('%').next()?.trim().parse::<f32>().ok()?;
    Some((num / 100.0).clamp(0.0, 1.0))
}

/// Converte o JSON gerado pelo `whisper-cli -oj` em segmentos com timestamps absolutos.
pub fn parse_whisper_json_segments(
    json: &str,
    chunk_offset_ms: u64,
) -> Result<Vec<TranscriptSegment>, WhisperError> {
    let val: serde_json::Value =
        serde_json::from_str(json).map_err(|e| WhisperError::InvalidJson(e.to_string()))?;
    let items = val["transcription"]
        .as_array()
        .ok_or_else(|| WhisperError::InvalidJson("Campo 'transcription' ausente.".to_string()))?;

    let mut segments = Vec::with_capacity(items.len());
    for item in items {
        let text = item["text"].as_str().unwrap_or("").trim();
        if text.is_empty() || is_non_speech_marker(text) {
            continue;
        }
        let from_ms = item["offsets"]["from"].as_u64().unwrap_or(0);
        let to_ms = item["offsets"]["to"].as_u64().unwrap_or(from_ms);
        segments.push(TranscriptSegment {
            start_ms: chunk_offset_ms + from_ms,
            end_ms: chunk_offset_ms + to_ms.max(from_ms),
            text: text.to_string(),
            speaker: None,
        });
    }
    Ok(segments)
}

fn is_non_speech_marker(text: &str) -> bool {
    matches!(
        text,
        "[BLANK_AUDIO]" | "(música)" | "[música]" | "[MÚSICA]" | "[MUSIC]" | "(silêncio)"
    )
}

/// Detecta falhas de runtime de GPU/CUDA/Vulkan para permitir fallback automático para CPU (`-ng`).
pub fn is_gpu_runtime_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    [
        "cuda error",
        "unsupported toolchain",
        "ggml_cuda",
        "no cuda-capable",
        "out of memory",
        "vulkan",
        "vk::",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

pub struct TranscribeChunkRequest<'a> {
    pub whisper_cli: &'a Path,
    pub model_path: &'a Path,
    pub chunk_wav: &'a Path,
    pub work_dir: &'a Path,
    pub chunk_index: usize,
    pub chunk_offset_ms: u64,
    pub language: Language,
    pub threads: usize,
    pub glossary_prompt: &'a str,
    pub use_gpu: bool,
}

/// Transcreve um único bloco WAV com cancelamento instantâneo e progresso em tempo real.
pub fn transcribe_chunk<F>(
    req: TranscribeChunkRequest<'_>,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<Vec<TranscriptSegment>, WhisperError>
where
    F: FnMut(f32),
{
    fs::create_dir_all(req.work_dir)?;
    let prefix = req
        .work_dir
        .join(format!("whisper_chunk_{:04}", req.chunk_index));
    let json_path = prefix.with_extension("json");
    if json_path.exists() {
        let _ = fs::remove_file(&json_path);
    }

    let args = build_whisper_args(
        req.model_path,
        req.chunk_wav,
        &prefix,
        req.language,
        req.threads,
        req.glossary_prompt,
        req.use_gpu,
    );

    let mut cmd = Command::new(req.whisper_cli);
    cmd.args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_low_priority(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| WhisperError::ProcessFailed(e.to_string()))?;

    let stdout_handle = child.stdout.take().map(|mut out| {
        thread::spawn(move || {
            let mut buf = String::new();
            let _ = out.read_to_string(&mut buf);
            buf
        })
    });

    let mut last_err_lines: Vec<String> = Vec::new();
    if let Some(stderr) = child.stderr.take() {
        let reader = BufReader::new(stderr);
        for line in reader.lines().map_while(Result::ok) {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(WhisperError::Canceled);
            }
            if let Some(p) = parse_whisper_progress_line(&line) {
                on_progress(p);
            }
            if last_err_lines.len() >= 10 {
                last_err_lines.remove(0);
            }
            last_err_lines.push(line);
        }
    }

    let status = child.wait()?;
    let _ = stdout_handle.and_then(|h| h.join().ok());

    if cancel.load(Ordering::Relaxed) {
        return Err(WhisperError::Canceled);
    }
    if !status.success() {
        return Err(WhisperError::ProcessFailed(last_err_lines.join(" | ")));
    }

    let raw_json = read_to_string_limited(&json_path, MAX_TRANSCRIPT_JSON_BYTES)?;
    let _ = fs::remove_file(&json_path);
    let segments = parse_whisper_json_segments(&raw_json, req.chunk_offset_ms)?;
    on_progress(1.0);
    Ok(segments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_args_includes_prompt_and_cpu_flag_when_needed() {
        let args = build_whisper_args(
            Path::new("/models/ggml-large-v3-turbo.bin"),
            Path::new("/tmp/c0.wav"),
            Path::new("/tmp/out0"),
            Language::PtBr,
            4,
            "quórum, parecer",
            false,
        );
        assert!(args.windows(2).any(|w| w == ["-l", "pt"]));
        assert!(args.windows(2).any(|w| w == ["-t", "4"]));
        assert!(args.windows(2).any(|w| w == ["--prompt", "quórum, parecer"]));
        assert!(args.contains(&"-ng".to_string()));
    }

    #[test]
    fn parse_progress_extracts_fraction() {
        assert_eq!(
            parse_whisper_progress_line("whisper_print_progress_callback: progress =  42%"),
            Some(0.42)
        );
        assert_eq!(
            parse_whisper_progress_line("progress = 100%"),
            Some(1.0)
        );
        assert_eq!(parse_whisper_progress_line("carregando modelo..."), None);
    }

    #[test]
    fn parse_json_applies_offset_and_skips_blank_audio() {
        let raw = r#"{
            "transcription": [
                { "offsets": { "from": 0, "to": 1200 }, "text": " [BLANK_AUDIO] " },
                { "offsets": { "from": 1500, "to": 4800 }, "text": " Boa tarde a todos. " }
            ]
        }"#;
        let segs = parse_whisper_json_segments(raw, 300_000).unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].start_ms, 301_500);
        assert_eq!(segs[0].end_ms, 304_800);
        assert_eq!(segs[0].text, "Boa tarde a todos.");
    }

    #[test]
    fn is_gpu_runtime_error_matches_cuda_and_ignores_io() {
        assert!(is_gpu_runtime_error(
            "ggml_cuda_compute_forward: IM2COL failed | CUDA error: the provided PTX was compiled with an unsupported toolchain."
        ));
        assert!(is_gpu_runtime_error("out of memory"));
        assert!(is_gpu_runtime_error("Vulkan device lost"));
        assert!(!is_gpu_runtime_error("No such file or directory"));
        assert!(!is_gpu_runtime_error("Permission denied"));
    }
}
