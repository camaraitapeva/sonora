use crate::core::hardware::configure_low_priority;
use crate::core::security::safe_cli_path;
use crate::core::types::{AudioChunk, AudioMetadata};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use thiserror::Error;

pub const DEFAULT_TARGET_CHUNK_SECS: f64 = 300.0; // ~5 minutos

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("Processo cancelado pelo usuário.")]
    Canceled,
    #[error("Erro ao executar {tool}: {message}")]
    CommandFailed { tool: String, message: String },
    #[error("Erro de E/S no pipeline de áudio: {0}")]
    Io(#[from] std::io::Error),
    #[error("Metadados de mídia inválidos: {0}")]
    InvalidMetadata(String),
}

/// Faz parsing de `out_time_us=...` ou `out_time_ms=...` emitido por `ffmpeg -progress pipe:1`.
pub fn parse_ffmpeg_progress_us(line: &str) -> Option<u64> {
    let trimmed = line.trim();
    if let Some(val) = trimmed.strip_prefix("out_time_us=") {
        return val.trim().parse::<u64>().ok();
    }
    if let Some(val) = trimmed.strip_prefix("out_time_ms=") {
        return val.trim().parse::<u64>().ok();
    }
    None
}

/// Extrai pontos médios de silêncio (em segundos) a partir da saída stderr do filtro `silencedetect`.
pub fn parse_silencedetect_midpoints(stderr: &str) -> Vec<f64> {
    let mut midpoints = Vec::new();
    let mut current_start: Option<f64> = None;

    for line in stderr.lines() {
        if let Some(idx) = line.find("silence_start:") {
            let tail = line[idx + "silence_start:".len()..].trim();
            if let Some(num_str) = tail.split_whitespace().next() {
                current_start = num_str.parse::<f64>().ok();
            }
        } else if let Some(idx) = line.find("silence_end:") {
            let tail = line[idx + "silence_end:".len()..].trim();
            if let Some(num_str) = tail.split_whitespace().next() {
                if let (Some(start), Ok(end)) = (current_start.take(), num_str.parse::<f64>()) {
                    if end >= start {
                        midpoints.push((start + end) * 0.5);
                    }
                }
            }
        }
    }
    midpoints
}

/// Planeja intervalos `(start_ms, end_ms)` de ~`target_chunk_secs` segundos cortando em silêncios naturais.
pub fn plan_chunks(
    duration_secs: f64,
    silence_midpoints: &[f64],
    target_chunk_secs: f64,
) -> Vec<(u64, u64)> {
    if !duration_secs.is_finite() || duration_secs <= 0.0 {
        return Vec::new();
    }
    let total_ms = (duration_secs * 1000.0).round() as u64;
    let target = target_chunk_secs.max(30.0);
    if duration_secs <= target * 1.15 {
        return vec![(0, total_ms)];
    }

    let min_chunk = (target * 0.5).max(15.0);
    let max_chunk = target * 1.25;
    let mut boundaries_secs = vec![0.0];
    let mut cursor = 0.0;

    while duration_secs - cursor > max_chunk {
        let window_start = cursor + min_chunk;
        let window_end = cursor + max_chunk;
        let ideal = cursor + target;

        let chosen = silence_midpoints
            .iter()
            .copied()
            .filter(|&t| t >= window_start && t <= window_end && t < duration_secs - 5.0)
            .min_by(|a, b| (a - ideal).abs().total_cmp(&(b - ideal).abs()))
            .unwrap_or(ideal);

        boundaries_secs.push(chosen);
        cursor = chosen;
    }

    // Evita um último bloco minúsculo (< 15s) fundindo com o anterior.
    if duration_secs - cursor < 15.0 && boundaries_secs.len() > 1 {
        boundaries_secs.pop();
    }
    boundaries_secs.push(duration_secs);

    boundaries_secs
        .windows(2)
        .filter_map(|w| {
            let s = (w[0] * 1000.0).round() as u64;
            let e = (w[1] * 1000.0).round() as u64;
            (e > s).then_some((s, e.min(total_ms)))
        })
        .collect()
}

/// Lê metadados do arquivo de mídia usando `ffprobe`.
pub fn probe_media(ffprobe_path: &Path, input: &Path) -> Result<AudioMetadata, AudioError> {
    let mut cmd = Command::new(ffprobe_path);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration,size:stream=codec_name,sample_rate,channels",
        "-select_streams",
        "a:0",
        "-of",
        "json",
    ])
    .arg(safe_cli_path(input));
    configure_low_priority(&mut cmd);

    let out = cmd.output().map_err(|e| AudioError::CommandFailed {
        tool: "ffprobe".to_string(),
        message: e.to_string(),
    })?;
    if !out.status.success() {
        return Err(AudioError::CommandFailed {
            tool: "ffprobe".to_string(),
            message: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }

    let val: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| AudioError::InvalidMetadata(e.to_string()))?;

    let duration_secs = val["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0)
        .ok_or_else(|| {
            AudioError::InvalidMetadata("Não foi possível determinar a duração do áudio.".into())
        })?;

    let file_size_bytes = val["format"]["size"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| fs::metadata(input).ok().map(|m| m.len()))
        .unwrap_or(0);

    let stream = val["streams"].as_array().and_then(|a| a.first());
    let codec = stream
        .and_then(|s| s["codec_name"].as_str())
        .unwrap_or("desconhecido")
        .to_string();
    let sample_rate = stream
        .and_then(|s| s["sample_rate"].as_str())
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let channels = stream
        .and_then(|s| s["channels"].as_u64())
        .unwrap_or(0) as u16;

    Ok(AudioMetadata {
        duration_secs,
        codec,
        sample_rate,
        channels,
        file_size_bytes,
    })
}

/// Extrai e regula o áudio para WAV 16 kHz mono PCM 16-bit com filtro de voz e normalização EBU R128.
pub fn extract_and_normalize_wav<F>(
    ffmpeg_path: &Path,
    input: &Path,
    output_wav: &Path,
    duration_secs: f64,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<(), AudioError>
where
    F: FnMut(f32),
{
    if let Some(parent) = output_wav.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut cmd = Command::new(ffmpeg_path);
    cmd.args(["-y", "-i"])
        .arg(safe_cli_path(input))
        .args([
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-af",
            "highpass=f=80,lowpass=f=7500,loudnorm=I=-16:TP=-1.5:LRA=11",
            "-c:a",
            "pcm_s16le",
            "-progress",
            "pipe:1",
            "-nostats",
        ])
        .arg(safe_cli_path(output_wav))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_low_priority(&mut cmd);

    let mut child = cmd.spawn().map_err(|e| AudioError::CommandFailed {
        tool: "ffmpeg".to_string(),
        message: e.to_string(),
    })?;

    let stderr_handle = child.stderr.take().map(|mut err| {
        thread::spawn(move || {
            let mut buf = String::new();
            let _ = err.read_to_string(&mut buf);
            buf
        })
    });

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AudioError::Canceled);
            }
            if let Some(us) = parse_ffmpeg_progress_us(&line) {
                if duration_secs > 0.0 {
                    let frac = ((us as f64 / 1_000_000.0) / duration_secs).clamp(0.0, 1.0) as f32;
                    on_progress(frac);
                }
            }
        }
    }

    let status = child.wait()?;
    let stderr_text = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if cancel.load(Ordering::Relaxed) {
        return Err(AudioError::Canceled);
    }
    if !status.success() {
        return Err(AudioError::CommandFailed {
            tool: "ffmpeg".to_string(),
            message: stderr_text.lines().rev().take(5).collect::<Vec<_>>().join(" | "),
        });
    }
    on_progress(1.0);
    Ok(())
}

/// Detecta silêncios no WAV tratado e fatia em blocos prontos para transcrição incremental.
pub fn split_wav_into_chunks(
    ffmpeg_path: &Path,
    wav_path: &Path,
    chunks_dir: &Path,
    duration_secs: f64,
    cancel: &AtomicBool,
) -> Result<Vec<AudioChunk>, AudioError> {
    fs::create_dir_all(chunks_dir)?;

    let silences = if duration_secs > DEFAULT_TARGET_CHUNK_SECS * 1.15 {
        detect_silences(ffmpeg_path, wav_path, cancel)?
    } else {
        Vec::new()
    };

    let plan = plan_chunks(duration_secs, &silences, DEFAULT_TARGET_CHUNK_SECS);
    if plan.len() == 1 {
        let (start_ms, end_ms) = plan[0];
        return Ok(vec![AudioChunk {
            index: 0,
            start_ms,
            end_ms,
            path: wav_path.to_path_buf(),
        }]);
    }

    let mut chunks = Vec::with_capacity(plan.len());
    for (index, (start_ms, end_ms)) in plan.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(AudioError::Canceled);
        }
        let target: PathBuf = chunks_dir.join(format!("chunk_{:04}.wav", index));
        let start_arg = format!("{:.3}", start_ms as f64 / 1000.0);
        let dur_arg = format!("{:.3}", (end_ms - start_ms) as f64 / 1000.0);

        let mut cmd = Command::new(ffmpeg_path);
        cmd.args(["-y", "-ss", &start_arg, "-t", &dur_arg, "-i"])
            .arg(safe_cli_path(wav_path))
            .args(["-c", "copy"])
            .arg(safe_cli_path(&target))
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        configure_low_priority(&mut cmd);

        let out = cmd.output().map_err(|e| AudioError::CommandFailed {
            tool: "ffmpeg".to_string(),
            message: e.to_string(),
        })?;
        if !out.status.success() {
            return Err(AudioError::CommandFailed {
                tool: "ffmpeg (split)".to_string(),
                message: String::from_utf8_lossy(&out.stderr).trim().to_string(),
            });
        }
        chunks.push(AudioChunk {
            index,
            start_ms,
            end_ms,
            path: target,
        });
    }
    Ok(chunks)
}

fn detect_silences(
    ffmpeg_path: &Path,
    wav_path: &Path,
    cancel: &AtomicBool,
) -> Result<Vec<f64>, AudioError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(AudioError::Canceled);
    }
    let mut cmd = Command::new(ffmpeg_path);
    cmd.args(["-i"])
        .arg(safe_cli_path(wav_path))
        .args([
            "-af",
            "silencedetect=noise=-35dB:d=0.8",
            "-f",
            "null",
            "-",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    configure_low_priority(&mut cmd);

    let out = cmd.output().map_err(|e| AudioError::CommandFailed {
        tool: "ffmpeg (silencedetect)".to_string(),
        message: e.to_string(),
    })?;
    if !out.status.success() {
        return Ok(Vec::new());
    }
    Ok(parse_silencedetect_midpoints(&String::from_utf8_lossy(
        &out.stderr,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffmpeg_progress_microseconds() {
        assert_eq!(parse_ffmpeg_progress_us("out_time_us=12500000"), Some(12_500_000));
        assert_eq!(parse_ffmpeg_progress_us("out_time_ms=8500000"), Some(8_500_000));
        assert_eq!(parse_ffmpeg_progress_us("frame=123"), None);
    }

    #[test]
    fn parses_silencedetect_midpoints() {
        let log = r#"
[silencedetect @ 0x1] silence_start: 298.40
[silencedetect @ 0x1] silence_end: 300.00 | silence_duration: 1.60
[silencedetect @ 0x1] silence_start: 599.20
[silencedetect @ 0x1] silence_end: 601.20 | silence_duration: 2.00
"#;
        let mids = parse_silencedetect_midpoints(log);
        assert_eq!(mids.len(), 2);
        assert!((mids[0] - 299.2).abs() < 0.01);
        assert!((mids[1] - 600.2).abs() < 0.01);
    }

    #[test]
    fn plan_chunks_keeps_short_audio_single_and_splits_long_audio_at_silences() {
        let short = plan_chunks(180.0, &[90.0], 300.0);
        assert_eq!(short, vec![(0, 180_000)]);

        let long = plan_chunks(920.0, &[292.0, 608.0], 300.0);
        assert_eq!(long.len(), 3);
        assert_eq!(long[0], (0, 292_000));
        assert_eq!(long[1], (292_000, 608_000));
        assert_eq!(long[2], (608_000, 920_000));
    }

    #[test]
    fn plan_chunks_merges_tiny_trailing_tail() {
        let long = plan_chunks(380.0, &[370.0], 300.0);
        assert_eq!(long.len(), 1);
        assert_eq!(long[0], (0, 380_000));
    }
}
