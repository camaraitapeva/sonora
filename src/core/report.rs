use crate::core::types::{
    format_bytes, format_duration_hms, ComputeBackend, Language, ResourceProfile,
    TranscriptSegment, WhisperModel,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Relatório técnico final consolidado ao término da transcrição.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptionReport {
    #[serde(default = "default_app_version")]
    pub app_version: String,
    pub source_file: String,
    pub source_size_bytes: u64,
    pub audio_duration_secs: f64,
    pub extract_time_secs: f64,
    pub transcribe_time_secs: f64,
    pub diarize_time_secs: f64,
    pub total_time_secs: f64,
    pub realtime_factor: f64,
    pub backend: ComputeBackend,
    pub resource_profile: ResourceProfile,
    pub threads_used: usize,
    pub model: WhisperModel,
    pub language: Language,
    pub diarization_enabled: bool,
    pub speakers_detected: usize,
    pub segment_count: usize,
    pub word_count: usize,
    pub char_count: usize,
    pub resumed_from_checkpoint: bool,
    pub output_files: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_fallback_notice: Option<String>,
    pub generated_at_iso: String,
}

fn default_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

pub struct ReportInput<'a> {
    pub source_file: String,
    pub source_size_bytes: u64,
    pub audio_duration_secs: f64,
    pub extract_time_secs: f64,
    pub transcribe_time_secs: f64,
    pub diarize_time_secs: f64,
    pub backend: ComputeBackend,
    pub resource_profile: ResourceProfile,
    pub threads_used: usize,
    pub model: WhisperModel,
    pub language: Language,
    pub diarization_enabled: bool,
    pub resumed_from_checkpoint: bool,
    pub segments: &'a [TranscriptSegment],
    pub output_files: Vec<PathBuf>,
}

impl TranscriptionReport {
    pub fn build(input: ReportInput<'_>) -> Self {
        let total_time_secs =
            input.extract_time_secs + input.transcribe_time_secs + input.diarize_time_secs;
        let realtime_factor = if total_time_secs > 0.001 && input.audio_duration_secs > 0.0 {
            input.audio_duration_secs / total_time_secs
        } else {
            0.0
        };

        let mut speakers = BTreeSet::new();
        let mut word_count = 0usize;
        let mut char_count = 0usize;
        for seg in input.segments {
            if let Some(sp) = &seg.speaker {
                if !sp.trim().is_empty() {
                    speakers.insert(sp.trim().to_string());
                }
            }
            let text = seg.text.trim();
            word_count += text.split_whitespace().count();
            char_count += text.chars().count();
        }

        Self {
            app_version: default_app_version(),
            source_file: input.source_file,
            source_size_bytes: input.source_size_bytes,
            audio_duration_secs: input.audio_duration_secs,
            extract_time_secs: input.extract_time_secs,
            transcribe_time_secs: input.transcribe_time_secs,
            diarize_time_secs: input.diarize_time_secs,
            total_time_secs,
            realtime_factor,
            backend: input.backend,
            resource_profile: input.resource_profile,
            threads_used: input.threads_used,
            model: input.model,
            language: input.language,
            diarization_enabled: input.diarization_enabled,
            speakers_detected: speakers.len(),
            segment_count: input.segments.len(),
            word_count,
            char_count,
            resumed_from_checkpoint: input.resumed_from_checkpoint,
            output_files: input.output_files,
            export_fallback_notice: None,
            generated_at_iso: Utc::now().to_rfc3339(),
        }
    }

    pub fn to_plain_text(&self) -> String {
        let mut lines = vec![
            format!(
                "=== RELATÓRIO DE TRANSCRIÇÃO - SONORA v{} ===",
                self.app_version
            ),
            format!(
                "Arquivo de origem: {} ({})",
                self.source_file,
                format_bytes(self.source_size_bytes)
            ),
            format!(
                "Duração do áudio: {}",
                format_duration_hms(self.audio_duration_secs)
            ),
            format!(
                "Tempo total: {} (extração: {}, transcrição: {}, diarização: {})",
                format_duration_hms(self.total_time_secs),
                format_duration_hms(self.extract_time_secs),
                format_duration_hms(self.transcribe_time_secs),
                format_duration_hms(self.diarize_time_secs),
            ),
            format!("Velocidade média: {:.1}x tempo real", self.realtime_factor),
            format!("Hardware utilizado: {}", self.backend.label()),
            format!(
                "Perfil de recursos: {} ({} threads)",
                self.resource_profile.label(),
                self.threads_used
            ),
            format!(
                "Modelo: {} ({})",
                self.model.filename(),
                self.language.label()
            ),
            format!(
                "Estatísticas: {} palavras | {} caracteres | {} segmentos",
                self.word_count, self.char_count, self.segment_count
            ),
        ];

        if self.diarization_enabled {
            lines.push(format!("Locutores detectados: {}", self.speakers_detected));
        }
        if self.resumed_from_checkpoint {
            lines.push("Retomado de checkpoint anterior: Sim".to_string());
        }
        if let Some(notice) = &self.export_fallback_notice {
            lines.push(format!("Aviso de exportação: {}", notice));
        }
        if !self.output_files.is_empty() {
            lines.push("Arquivos gerados:".to_string());
            for f in &self.output_files {
                lines.push(format!("  - {}", f.display()));
            }
        }
        lines.push(format!("Gerado em: {}", self.generated_at_iso));
        lines.join("\n")
    }

    pub fn save_text(&self, path: &Path) -> std::io::Result<()> {
        fs::write(path, self.to_plain_text())
    }

    pub fn save_json(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(path, json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_computes_word_count_speakers_and_realtime_factor() {
        let segments = vec![
            TranscriptSegment {
                start_ms: 0,
                end_ms: 4000,
                text: "Declaro aberta a sessão ordinária.".to_string(),
                speaker: Some("Locutor 1".to_string()),
            },
            TranscriptSegment {
                start_ms: 5000,
                end_ms: 9000,
                text: "Peço a palavra senhor presidente.".to_string(),
                speaker: Some("Locutor 2".to_string()),
            },
            TranscriptSegment {
                start_ms: 10000,
                end_ms: 12000,
                text: "Concedida.".to_string(),
                speaker: Some("Locutor 1".to_string()),
            },
        ];

        let rep = TranscriptionReport::build(ReportInput {
            source_file: "sessao_01.mp4".to_string(),
            source_size_bytes: 10_485_760,
            audio_duration_secs: 600.0,
            extract_time_secs: 10.0,
            transcribe_time_secs: 80.0,
            diarize_time_secs: 10.0,
            backend: ComputeBackend::Vulkan {
                device_name: "RX 6600".to_string(),
            },
            resource_profile: ResourceProfile::Balanced,
            threads_used: 4,
            model: WhisperModel::LargeV3Turbo,
            language: Language::PtBr,
            diarization_enabled: true,
            resumed_from_checkpoint: false,
            segments: &segments,
            output_files: vec![PathBuf::from("/tmp/sessao_01.txt")],
        });

        assert_eq!(rep.total_time_secs, 100.0);
        assert!((rep.realtime_factor - 6.0).abs() < 0.01);
        assert_eq!(rep.speakers_detected, 2);
        assert_eq!(rep.segment_count, 3);
        assert_eq!(rep.word_count, 11);

        let txt = rep.to_plain_text();
        assert_eq!(rep.app_version, env!("CARGO_PKG_VERSION"));
        assert!(txt.contains(&format!("SONORA v{}", env!("CARGO_PKG_VERSION"))));
        assert!(txt.contains("sessao_01.mp4"));
        assert!(txt.contains("6.0x"));
        assert!(txt.contains("Locutores detectados: 2"));
    }
}
