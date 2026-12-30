use crate::core::phases::{detect_legislative_phases, PhaseMarker};
use crate::core::report::TranscriptionReport;
use crate::core::types::{
    format_bytes, format_duration_hms, format_timestamp_ms, OutputConfig, OutputFormat,
    TranscriptSegment,
};
use docx_rs::{Docx, Paragraph, Run};
use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("Erro de E/S ao exportar transcrição: {0}")]
    Io(#[from] std::io::Error),
    #[error("Erro ao gerar arquivo DOCX: {0}")]
    Docx(String),
}

impl ExportError {
    /// Identifica erro de acesso negado (ex.: Proteção contra Ransomware / `os error 5` no Windows).
    pub fn is_permission_denied(&self) -> bool {
        matches!(self, ExportError::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied)
    }
}

struct GroupedParagraph {
    phase_heading: Option<(String, String)>, // (timestamp, label)
    speaker: Option<String>,
    text: String,
}

fn group_paragraphs(
    segments: &[TranscriptSegment],
    break_on_pause: bool,
    pause_threshold_secs: f64,
    phase_markers: &[PhaseMarker],
) -> Vec<GroupedParagraph> {
    let mut paragraphs: Vec<GroupedParagraph> = Vec::new();
    let threshold_ms = (pause_threshold_secs.max(0.5) * 1000.0) as u64;
    let mut last_end_ms: Option<u64> = None;
    let marker_by_idx: HashMap<usize, &PhaseMarker> = phase_markers
        .iter()
        .map(|m| (m.segment_index, m))
        .collect();

    for (idx, seg) in segments.iter().enumerate() {
        let text = seg.text.trim();
        if text.is_empty() {
            continue;
        }
        let heading = marker_by_idx.get(&idx).map(|m| {
            (
                format_duration_hms(m.start_ms as f64 / 1000.0),
                m.phase.label().to_string(),
            )
        });
        let speaker = seg.speaker.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let speaker_changed = match (&paragraphs.last().and_then(|p| p.speaker.as_deref()), speaker)
        {
            (Some(prev), Some(curr)) => *prev != curr,
            (None, Some(_)) => true,
            (Some(_), None) => true,
            (None, None) => false,
        };
        let long_pause = break_on_pause
            && last_end_ms
                .map(|prev| seg.start_ms.saturating_sub(prev) >= threshold_ms)
                .unwrap_or(false);

        let should_break = paragraphs.is_empty()
            || heading.is_some()
            || (break_on_pause && (long_pause || speaker_changed));

        if should_break {
            paragraphs.push(GroupedParagraph {
                phase_heading: heading,
                speaker: speaker.map(str::to_string),
                text: text.to_string(),
            });
        } else if let Some(last) = paragraphs.last_mut() {
            last.text.push(' ');
            last.text.push_str(text);
        }
        last_end_ms = Some(seg.end_ms.max(seg.start_ms));
    }

    paragraphs
}

pub fn render_plain_txt(
    segments: &[TranscriptSegment],
    break_on_pause: bool,
    pause_threshold_secs: f64,
) -> String {
    let paragraphs = group_paragraphs(segments, break_on_pause, pause_threshold_secs, &[]);
    let formatted: Vec<String> = paragraphs
        .into_iter()
        .map(|p| match p.speaker {
            Some(sp) => format!("{}: {}", sp, p.text),
            None => p.text,
        })
        .collect();
    if break_on_pause {
        formatted.join("\n\n")
    } else {
        formatted.join(" ")
    }
}

pub fn render_timestamped_txt(segments: &[TranscriptSegment]) -> String {
    render_timestamped_txt_with_options(segments, false)
}

pub fn render_timestamped_txt_with_options(
    segments: &[TranscriptSegment],
    mark_phases: bool,
) -> String {
    let markers = if mark_phases {
        detect_legislative_phases(segments)
    } else {
        Vec::new()
    };
    let marker_by_idx: HashMap<usize, &PhaseMarker> =
        markers.iter().map(|m| (m.segment_index, m)).collect();

    let mut lines = Vec::new();
    for (idx, seg) in segments.iter().enumerate() {
        let text = seg.text.trim();
        if text.is_empty() {
            continue;
        }
        if let Some(m) = marker_by_idx.get(&idx) {
            let ts = format_duration_hms(m.start_ms as f64 / 1000.0);
            if !lines.is_empty() {
                lines.push(String::new());
            }
            lines.push(format!("=== [{}] {} ===", ts, m.phase.label().to_uppercase()));
        }
        let ts = format_duration_hms(seg.start_ms as f64 / 1000.0);
        match seg.speaker.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(sp) => lines.push(format!("[{}] [{}] {}", ts, sp, text)),
            None => lines.push(format!("[{}] {}", ts, text)),
        }
    }
    lines.join("\n")
}

fn render_cues(segments: &[TranscriptSegment], separator: char, include_index: bool) -> String {
    let mut blocks = Vec::new();
    let mut idx = 1usize;
    for seg in segments {
        let text = seg.text.trim();
        if text.is_empty() {
            continue;
        }
        let start = format_timestamp_ms(seg.start_ms, separator);
        let end = format_timestamp_ms(seg.end_ms.max(seg.start_ms + 200), separator);
        let body = match seg.speaker.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(sp) => format!("{}: {}", sp, text),
            None => text.to_string(),
        };
        if include_index {
            blocks.push(format!("{}\n{} --> {}\n{}", idx, start, end, body));
            idx += 1;
        } else {
            blocks.push(format!("{} --> {}\n{}", start, end, body));
        }
    }
    blocks.join("\n\n")
}

pub fn render_srt(segments: &[TranscriptSegment]) -> String {
    render_cues(segments, ',', true)
}

pub fn render_vtt(segments: &[TranscriptSegment]) -> String {
    let body = render_cues(segments, '.', false);
    if body.is_empty() {
        "WEBVTT\n".to_string()
    } else {
        format!("WEBVTT\n\n{}\n", body)
    }
}

fn report_rows(report: &TranscriptionReport) -> Vec<(&'static str, String)> {
    let mut rows = vec![
        (
            "Arquivo de origem",
            format!(
                "{} ({})",
                report.source_file,
                format_bytes(report.source_size_bytes)
            ),
        ),
        (
            "Duração do áudio",
            format_duration_hms(report.audio_duration_secs),
        ),
        ("Tempo total", format_duration_hms(report.total_time_secs)),
        (
            "Velocidade",
            format!("{:.1}x tempo real", report.realtime_factor),
        ),
        ("Hardware", report.backend.label()),
        (
            "Perfil / Threads",
            format!(
                "{} ({} threads)",
                report.resource_profile.label(),
                report.threads_used
            ),
        ),
        (
            "Modelo / Idioma",
            format!(
                "{} ({})",
                report.model.filename(),
                report.language.label()
            ),
        ),
        (
            "Palavras / Segmentos",
            format!("{} / {}", report.word_count, report.segment_count),
        ),
    ];
    if report.diarization_enabled {
        rows.push(("Locutores detectados", report.speakers_detected.to_string()));
    }
    rows
}

pub fn render_markdown(
    title: &str,
    segments: &[TranscriptSegment],
    report: Option<&TranscriptionReport>,
    break_on_pause: bool,
    pause_threshold_secs: f64,
) -> String {
    render_markdown_with_options(
        title,
        segments,
        report,
        break_on_pause,
        pause_threshold_secs,
        false,
    )
}

pub fn render_markdown_with_options(
    title: &str,
    segments: &[TranscriptSegment],
    report: Option<&TranscriptionReport>,
    break_on_pause: bool,
    pause_threshold_secs: f64,
    mark_phases: bool,
) -> String {
    let markers = if mark_phases {
        detect_legislative_phases(segments)
    } else {
        Vec::new()
    };

    let mut out = format!("# {}\n\n", title);
    if let Some(rep) = report {
        out.push_str(&format!(
            "*Modelo:* `{}` | *Idioma:* {} | *Duração:* {} | *Gerado em:* {}\n\n---\n\n",
            rep.model.filename(),
            rep.language.label(),
            format_duration_hms(rep.audio_duration_secs),
            rep.generated_at_iso
        ));
    }
    if !markers.is_empty() {
        out.push_str("## Índice de Fases Detectadas\n\n");
        for m in &markers {
            out.push_str(&format!(
                "- `[{}]` {}\n",
                format_duration_hms(m.start_ms as f64 / 1000.0),
                m.phase.label()
            ));
        }
        out.push_str("\n---\n\n");
    }
    for p in group_paragraphs(segments, break_on_pause, pause_threshold_secs, &markers) {
        if let Some((ts, label)) = p.phase_heading {
            out.push_str(&format!("### [{}] {}\n\n", ts, label));
        }
        match p.speaker {
            Some(sp) => out.push_str(&format!("**{}:** {}\n\n", sp, p.text)),
            None => out.push_str(&format!("{}\n\n", p.text)),
        }
    }
    if let Some(rep) = report {
        out.push_str("---\n\n## Relatório Técnico\n\n| Métrica | Valor |\n| :--- | :--- |\n");
        for (k, v) in report_rows(rep) {
            out.push_str(&format!("| {} | {} |\n", k, v));
        }
    }
    out
}

pub fn write_docx(
    path: &Path,
    title: &str,
    segments: &[TranscriptSegment],
    report: Option<&TranscriptionReport>,
    break_on_pause: bool,
    pause_threshold_secs: f64,
) -> Result<(), ExportError> {
    write_docx_with_options(
        path,
        title,
        segments,
        report,
        break_on_pause,
        pause_threshold_secs,
        false,
    )
}

pub fn write_docx_with_options(
    path: &Path,
    title: &str,
    segments: &[TranscriptSegment],
    report: Option<&TranscriptionReport>,
    break_on_pause: bool,
    pause_threshold_secs: f64,
    mark_phases: bool,
) -> Result<(), ExportError> {
    let markers = if mark_phases {
        detect_legislative_phases(segments)
    } else {
        Vec::new()
    };

    let mut doc = Docx::new().add_paragraph(
        Paragraph::new().add_run(Run::new().add_text(title).bold().size(32)),
    );

    if let Some(rep) = report {
        let subtitle = format!(
            "Duração: {} | Modelo: {} | Idioma: {}",
            format_duration_hms(rep.audio_duration_secs),
            rep.model.filename(),
            rep.language.label()
        );
        doc = doc.add_paragraph(Paragraph::new().add_run(Run::new().add_text(subtitle).size(18)));
    }

    if !markers.is_empty() {
        doc = doc.add_paragraph(
            Paragraph::new()
                .add_run(Run::new().add_text("Índice de Fases Detectadas").bold().size(24)),
        );
        for m in &markers {
            let line = format!(
                "[{}] {}",
                format_duration_hms(m.start_ms as f64 / 1000.0),
                m.phase.label()
            );
            doc = doc.add_paragraph(Paragraph::new().add_run(Run::new().add_text(line)));
        }
    }

    for p in group_paragraphs(segments, break_on_pause, pause_threshold_secs, &markers) {
        if let Some((ts, label)) = p.phase_heading {
            doc = doc.add_paragraph(
                Paragraph::new().add_run(
                    Run::new()
                        .add_text(format!("[{}] {}", ts, label))
                        .bold()
                        .size(22),
                ),
            );
        }
        let mut para = Paragraph::new();
        if let Some(sp) = p.speaker {
            para = para.add_run(Run::new().add_text(format!("{}: ", sp)).bold());
        }
        para = para.add_run(Run::new().add_text(p.text));
        doc = doc.add_paragraph(para);
    }

    if let Some(rep) = report {
        doc = doc.add_paragraph(
            Paragraph::new().add_run(Run::new().add_text("Relatório Técnico").bold().size(26)),
        );
        for (k, v) in report_rows(rep) {
            doc = doc.add_paragraph(
                Paragraph::new()
                    .add_run(Run::new().add_text(format!("{}: ", k)).bold())
                    .add_run(Run::new().add_text(v)),
            );
        }
    }

    let file = File::create(path)?;
    doc.build()
        .pack(file)
        .map_err(|e| ExportError::Docx(e.to_string()))?;
    Ok(())
}

/// Exporta todos os formatos selecionados em `config` para o diretório alvo.
pub fn export_all(
    source_path: &Path,
    output_dir: &Path,
    segments: &[TranscriptSegment],
    config: &OutputConfig,
    report: Option<&TranscriptionReport>,
) -> Result<Vec<PathBuf>, ExportError> {
    fs::create_dir_all(output_dir)?;
    let cfg = config.normalized();
    let raw_stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("transcricao");
    let stem = crate::core::security::sanitize_file_stem(raw_stem);

    let mut written = Vec::new();
    for format in &cfg.formats {
        let target = output_dir.join(format!("{}{}", stem, format.suffix()));
        match format {
            OutputFormat::PlainTxt => {
                let text = render_plain_txt(
                    segments,
                    cfg.break_paragraphs_on_pause,
                    cfg.pause_threshold_secs,
                );
                fs::write(&target, text)?;
            }
            OutputFormat::TimestampedTxt => {
                fs::write(
                    &target,
                    render_timestamped_txt_with_options(segments, cfg.mark_legislative_phases),
                )?;
            }
            OutputFormat::Srt => {
                fs::write(&target, render_srt(segments))?;
            }
            OutputFormat::Vtt => {
                fs::write(&target, render_vtt(segments))?;
            }
            OutputFormat::Markdown => {
                let md = render_markdown_with_options(
                    &stem,
                    segments,
                    report,
                    cfg.break_paragraphs_on_pause,
                    cfg.pause_threshold_secs,
                    cfg.mark_legislative_phases,
                );
                fs::write(&target, md)?;
            }
            OutputFormat::Docx => {
                write_docx_with_options(
                    &target,
                    &stem,
                    segments,
                    report,
                    cfg.break_paragraphs_on_pause,
                    cfg.pause_threshold_secs,
                    cfg.mark_legislative_phases,
                )?;
            }
        }
        written.push(target);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::report::ReportInput;
    use crate::core::types::{ComputeBackend, Language, ResourceProfile, WhisperModel};
    use std::io::Read;

    fn sample_segments() -> Vec<TranscriptSegment> {
        vec![
            TranscriptSegment {
                start_ms: 1_000,
                end_ms: 3_500,
                text: "Declaro aberta a sessão.".to_string(),
                speaker: Some("Locutor 1".to_string()),
            },
            TranscriptSegment {
                start_ms: 4_000,
                end_ms: 6_000,
                text: "Verifiquemos o quórum.".to_string(),
                speaker: Some("Locutor 1".to_string()),
            },
            TranscriptSegment {
                start_ms: 10_000,
                end_ms: 13_250,
                text: "Há número regimental.".to_string(),
                speaker: Some("Locutor 2".to_string()),
            },
        ]
    }

    fn sample_report(segments: &[TranscriptSegment]) -> TranscriptionReport {
        TranscriptionReport::build(ReportInput {
            source_file: "sessao_12.mp4".to_string(),
            source_size_bytes: 5_000_000,
            audio_duration_secs: 60.0,
            extract_time_secs: 2.0,
            transcribe_time_secs: 8.0,
            diarize_time_secs: 2.0,
            backend: ComputeBackend::Cpu,
            resource_profile: ResourceProfile::Balanced,
            threads_used: 4,
            model: WhisperModel::LargeV3Turbo,
            language: Language::PtBr,
            diarization_enabled: true,
            resumed_from_checkpoint: false,
            segments,
            output_files: vec![],
        })
    }

    #[test]
    fn plain_txt_respects_pause_and_speaker_paragraph_breaks() {
        let segs = sample_segments();
        let broken = render_plain_txt(&segs, true, 2.5);
        assert!(broken.contains("Declaro aberta a sessão. Verifiquemos o quórum."));
        assert!(broken.contains("\n\n"));
        assert!(broken.contains("Locutor 2: Há número regimental."));

        let continuous = render_plain_txt(&segs, false, 2.5);
        assert!(!continuous.contains("\n\n"));
        assert!(continuous.contains("Declaro aberta a sessão."));
    }

    #[test]
    fn timestamped_srt_and_vtt_format_correctly() {
        let segs = sample_segments();

        let ts = render_timestamped_txt(&segs);
        assert!(ts.contains("[00:00:01] [Locutor 1] Declaro aberta a sessão."));
        assert!(ts.contains("[00:00:10] [Locutor 2] Há número regimental."));

        let srt = render_srt(&segs);
        assert!(srt.starts_with("1\n00:00:01,000 --> 00:00:03,500\n"));
        assert!(srt.contains("3\n00:00:10,000 --> 00:00:13,250\n"));

        let vtt = render_vtt(&segs);
        assert!(vtt.starts_with("WEBVTT\n\n"));
        assert!(vtt.contains("00:00:01.000 --> 00:00:03.500\n"));
        assert!(vtt.contains("00:00:10.000 --> 00:00:13.250\n"));
    }

    #[test]
    fn markdown_includes_header_body_and_report() {
        let segs = sample_segments();
        let rep = sample_report(&segs);
        let md = render_markdown("Sessão 12", &segs, Some(&rep), true, 2.5);
        assert!(md.starts_with("# Sessão 12"));
        assert!(md.contains("**Locutor 1:**"));
        assert!(md.contains("## Relatório Técnico"));
        assert!(md.contains("5.0x tempo real"));
    }

    #[test]
    fn docx_is_valid_zip_with_document_xml_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sessao_12.docx");
        let segs = sample_segments();
        let rep = sample_report(&segs);

        write_docx(&path, "Sessão 12", &segs, Some(&rep), true, 2.5).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let mut doc_xml = String::new();
        archive
            .by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut doc_xml)
            .unwrap();
        assert!(doc_xml.contains("Sessão 12"));
        assert!(doc_xml.contains("Declaro aberta a sessão."));
        assert!(doc_xml.contains("Relatório Técnico"));
    }

    #[test]
    fn export_all_generates_selected_formats_and_defaults_to_plain_txt() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("reuniao.mp4");
        let segs = sample_segments();
        let mut cfg = OutputConfig::default();
        cfg.formats.clear();
        let out = export_all(&source, dir.path(), &segs, &cfg, None).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0], dir.path().join("reuniao.txt"));
        assert!(out[0].exists());

        cfg.formats.insert(OutputFormat::Srt);
        cfg.formats.insert(OutputFormat::Markdown);
        let out2 = export_all(&source, dir.path(), &segs, &cfg, None).unwrap();
        assert_eq!(out2.len(), 2);
        assert!(out2.contains(&dir.path().join("reuniao.srt")));
        assert!(out2.contains(&dir.path().join("reuniao.md")));
    }

    #[test]
    fn phase_markers_render_only_when_enabled_and_leave_plain_txt_clean() {
        let segs = vec![
            TranscriptSegment {
                start_ms: 0,
                end_ms: 4_000,
                text: "Declaro aberta a sessão ordinária.".to_string(),
                speaker: Some("Locutor 1".to_string()),
            },
            TranscriptSegment {
                start_ms: 120_000,
                end_ms: 125_000,
                text: "Passamos à Ordem do Dia.".to_string(),
                speaker: Some("Locutor 1".to_string()),
            },
        ];

        let md_off = render_markdown_with_options("Sessão", &segs, None, true, 2.5, false);
        assert!(!md_off.contains("Índice de Fases Detectadas"));

        let md_on = render_markdown_with_options("Sessão", &segs, None, true, 2.5, true);
        assert!(md_on.starts_with("# Sessão\n\n"));
        assert!(md_on.contains("## Índice de Fases Detectadas"));
        assert!(md_on.contains("### [00:02:00] Ordem do Dia"));

        let ts_on = render_timestamped_txt_with_options(&segs, true);
        assert!(ts_on.contains("=== [00:02:00] ORDEM DO DIA ==="));

        let plain = render_plain_txt(&segs, true, 2.5);
        assert!(!plain.contains("==="));
        assert!(!plain.contains("Índice de Fases"));

        let dir = tempfile::tempdir().unwrap();
        let docx_path = dir.path().join("fases.docx");
        write_docx_with_options(&docx_path, "Sessão", &segs, None, true, 2.5, true).unwrap();
        let file = std::fs::File::open(&docx_path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let mut doc_xml = String::new();
        archive
            .by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut doc_xml)
            .unwrap();
        assert!(doc_xml.contains("Índice de Fases Detectadas"));
        assert!(doc_xml.contains("Ordem do Dia"));
    }

    #[test]
    fn export_error_identifies_permission_denied() {
        let perm = ExportError::Io(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        let not_found = ExportError::Io(std::io::Error::from(std::io::ErrorKind::NotFound));
        let docx = ExportError::Docx("falha docx".to_string());

        assert!(perm.is_permission_denied());
        assert!(!not_found.is_permission_denied());
        assert!(!docx.is_permission_denied());
    }
}
