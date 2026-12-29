use crate::core::dependencies::{AppPaths, DependencyStatusReport, DownloadProgress};
use crate::core::hardware::{recommended_threads, HardwareInfo};
use crate::core::presets::PresetStore;
use crate::core::report::TranscriptionReport;
use crate::core::types::{
    format_bytes, format_duration_hms, JobProgress, Language, OutputConfig, OutputFormat,
    ResourceProfile, WhisperModel,
};
use crate::ui::theme::{
    badge, banner_frame, card_frame, ACCENT_AMBER, ACCENT_BLUE, ACCENT_EMERALD, ACCENT_RED,
    TEXT_MUTED, TEXT_PRIMARY,
};
use egui::{Color32, ProgressBar, RichText, Ui};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub enum QueueItemState {
    Pending,
    Resumable { done: usize, total: usize },
    Processing,
    Completed(TranscriptionReport),
    Failed(String),
    Canceled,
}

#[derive(Debug, Clone)]
pub struct QueueEntry {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub state: QueueItemState,
}

pub enum HeaderAction {
    None,
    ProfileChanged(ResourceProfile),
    ToggleDepsWindow,
    StartDownload,
    CancelDownload,
    RefreshDeps,
}

pub fn render_header_and_banner(
    ui: &mut Ui,
    hardware: &HardwareInfo,
    profile: ResourceProfile,
    deps: &DependencyStatusReport,
    downloading: bool,
    download_progress: Option<&DownloadProgress>,
    last_download_error: Option<&str>,
) -> HeaderAction {
    let mut action = HeaderAction::None;
    let threads = recommended_threads(hardware.physical_cores, profile);

    card_frame().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("SONORA")
                        .size(21.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.label(
                    RichText::new("Transcrição local de reuniões de comissão e sessões ordinárias")
                        .size(11.5)
                        .color(TEXT_MUTED),
                );
            });

            ui.add_space(16.0);

            let gpu_color = if hardware.recommended_backend.uses_gpu() {
                ACCENT_EMERALD
            } else {
                ACCENT_BLUE
            };
            badge(ui, &hardware.recommended_backend.label(), gpu_color);
            badge(
                ui,
                &format!(
                    "RAM: {} / {}",
                    format_bytes(hardware.available_ram_mb * 1024 * 1024),
                    format_bytes(hardware.total_ram_mb * 1024 * 1024)
                ),
                TEXT_MUTED,
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Bibliotecas & Modelos").clicked() {
                    action = HeaderAction::ToggleDepsWindow;
                }
                let mut selected_profile = profile;
                egui::ComboBox::from_id_salt("resource_profile_combo")
                    .selected_text(format!("{} • {} thr", profile.label(), threads))
                    .show_ui(ui, |ui| {
                        for p in ResourceProfile::ALL {
                            if ui
                                .selectable_value(&mut selected_profile, *p, p.label())
                                .changed()
                            {
                                action = HeaderAction::ProfileChanged(*p);
                            }
                        }
                    });
                ui.label(RichText::new("Recursos:").size(12.0).color(TEXT_MUTED));
            });
        });
    });

    if !deps.all_ready() || downloading || last_download_error.is_some() {
        ui.add_space(4.0);
        let accent = if last_download_error.is_some() {
            ACCENT_RED
        } else {
            ACCENT_AMBER
        };
        banner_frame(accent).show(ui, |ui| {
            if downloading {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Baixando bibliotecas auxiliares automaticamente...")
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Cancelar download").clicked() {
                            action = HeaderAction::CancelDownload;
                        }
                    });
                });
                if let Some(dp) = download_progress {
                    let frac = dp
                        .total_bytes
                        .filter(|&t| t > 0)
                        .map(|t| (dp.downloaded_bytes as f32 / t as f32).clamp(0.0, 1.0))
                        .unwrap_or(0.0);
                    let speed = if dp.speed_bps > 1.0 {
                        format!("{}/s", format_bytes(dp.speed_bps as u64))
                    } else {
                        String::new()
                    };
                    let size_txt = match dp.total_bytes {
                        Some(total) => format!(
                            "{} / {}",
                            format_bytes(dp.downloaded_bytes),
                            format_bytes(total)
                        ),
                        None => dp.stage_note.clone(),
                    };
                    ui.label(
                        RichText::new(format!("{} — {} {}", dp.item_label, size_txt, speed))
                            .size(12.0)
                            .color(TEXT_MUTED),
                    );
                    ui.add(ProgressBar::new(frac).animate(true).show_percentage());
                }
            } else {
                let missing = deps.missing_items();
                let summary = missing
                    .iter()
                    .map(|m| format!("{} ({})", m.display_name(), m.approx_size_label()))
                    .collect::<Vec<_>>()
                    .join("  •  ");
                ui.horizontal_wrapped(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(
                                "Dependências auxiliares ausentes — download automático necessário:",
                            )
                            .strong()
                            .color(accent),
                        );
                        ui.label(RichText::new(summary).size(12.0).color(TEXT_PRIMARY));
                        if let Some(err) = last_download_error {
                            ui.label(
                                RichText::new(format!("Último erro: {}", err))
                                    .size(11.5)
                                    .color(ACCENT_RED),
                            );
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(RichText::new("Baixar automaticamente agora").strong())
                            .clicked()
                        {
                            action = HeaderAction::StartDownload;
                        }
                        if ui.button("Verificar novamente").clicked() {
                            action = HeaderAction::RefreshDeps;
                        }
                    });
                });
            }
        });
    }

    action
}

pub enum QueueAction {
    None,
    PickFiles,
    PickOutputDir,
    ClearOutputDir,
    ClearFinished,
    MoveUp(usize),
    MoveDown(usize),
    Remove(usize),
    SelectReport(usize),
}

pub fn render_queue_panel(
    ui: &mut Ui,
    queue: &[QueueEntry],
    output_dir: Option<&Path>,
    busy: bool,
) -> QueueAction {
    let mut action = QueueAction::None;

    card_frame().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Arquivos e Fila").size(15.0).strong());
            ui.add_space(6.0);
            if ui
                .add_enabled(!busy, egui::Button::new("Adicionar arquivos..."))
                .clicked()
            {
                action = QueueAction::PickFiles;
            }
            if ui
                .add_enabled(!busy, egui::Button::new("Pasta de saída..."))
                .clicked()
            {
                action = QueueAction::PickOutputDir;
            }
            if output_dir.is_some()
                && ui
                    .add_enabled(!busy, egui::Button::new("Usar pasta do arquivo"))
                    .clicked()
            {
                action = QueueAction::ClearOutputDir;
            }
            if !queue.is_empty()
                && !busy
                && ui.button("Limpar concluídos").clicked()
            {
                action = QueueAction::ClearFinished;
            }
        });

        let out_label = match output_dir {
            Some(dir) => format!("Saída: {}", dir.display()),
            None => "Saída: mesma pasta de cada arquivo selecionado".to_string(),
        };
        ui.label(RichText::new(out_label).size(11.5).color(TEXT_MUTED));
        ui.add_space(4.0);

        if queue.is_empty() {
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 96.0),
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| {
                    ui.label(
                        RichText::new(
                            "Arraste vídeos ou áudios aqui (MP4, MKV, MOV, WEBM, MP3, WAV, M4A, OGG, FLAC)\nou clique em \"Adicionar arquivos...\"",
                        )
                        .color(TEXT_MUTED),
                    );
                },
            );
        } else {
            egui::ScrollArea::vertical()
                .max_height(210.0)
                .id_salt("queue_scroll")
                .show(ui, |ui| {
                    for (idx, entry) in queue.iter().enumerate() {
                        let name = entry
                            .path
                            .file_name()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_else(|| entry.path.display().to_string());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{}.", idx + 1)).color(TEXT_MUTED));
                            ui.label(RichText::new(name).strong());
                            ui.label(
                                RichText::new(format!("({})", format_bytes(entry.size_bytes)))
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                            );

                            match &entry.state {
                                QueueItemState::Pending => badge(ui, "Aguardando", TEXT_MUTED),
                                QueueItemState::Resumable { done, total } => {
                                    badge(ui, &format!("Retomável {}/{}", done, total), ACCENT_AMBER)
                                }
                                QueueItemState::Processing => badge(ui, "Processando", ACCENT_BLUE),
                                QueueItemState::Completed(_) => {
                                    badge(ui, "Concluído", ACCENT_EMERALD);
                                    if ui.small_button("Ver relatório").clicked() {
                                        action = QueueAction::SelectReport(idx);
                                    }
                                }
                                QueueItemState::Failed(_) => badge(ui, "Erro", ACCENT_RED),
                                QueueItemState::Canceled => badge(ui, "Cancelado", ACCENT_AMBER),
                            }

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add_enabled(!busy, egui::Button::new("X").small()).clicked() {
                                    action = QueueAction::Remove(idx);
                                }
                                if idx + 1 < queue.len()
                                    && ui
                                        .add_enabled(!busy, egui::Button::new("↓").small())
                                        .clicked()
                                {
                                    action = QueueAction::MoveDown(idx);
                                }
                                if idx > 0
                                    && ui
                                        .add_enabled(!busy, egui::Button::new("↑").small())
                                        .clicked()
                                {
                                    action = QueueAction::MoveUp(idx);
                                }
                            });
                        });
                        if let QueueItemState::Failed(err) = &entry.state {
                            ui.label(RichText::new(err).size(11.0).color(ACCENT_RED));
                        }
                        ui.separator();
                    }
                });
        }
    });

    action
}

pub struct PresetEditorState {
    pub selected_preset_id: Option<String>,
    pub name: String,
    pub description: String,
    pub prompt_text: String,
    pub feedback: Option<(String, Color32)>,
}

pub enum ConfigAction {
    None,
    ModelChanged,
    DiarizationToggled,
    PresetSelected(String),
    SavePreset,
    NewPreset,
    DuplicatePreset,
    DeletePreset,
}

#[allow(clippy::too_many_arguments)]
pub fn render_config_panel(
    ui: &mut Ui,
    language: &mut Language,
    model: &mut WhisperModel,
    output_config: &mut OutputConfig,
    diarization_enabled: &mut bool,
    resume_checkpoints: &mut bool,
    preset_store: &PresetStore,
    editor: &mut PresetEditorState,
    busy: bool,
) -> ConfigAction {
    let mut action = ConfigAction::None;

    card_frame().show(ui, |ui| {
        ui.label(RichText::new("Configurações da Transcrição").size(15.0).strong());
        ui.add_space(4.0);

        ui.add_enabled_ui(!busy, |ui| {
            egui::Grid::new("cfg_grid")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Idioma:");
                    egui::ComboBox::from_id_salt("lang_combo")
                        .selected_text(language.label())
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            for l in Language::ALL {
                                ui.selectable_value(language, *l, l.label());
                            }
                        });
                    ui.end_row();

                    ui.label("Modelo Whisper (.bin):");
                    let before_model = *model;
                    egui::ComboBox::from_id_salt("model_combo")
                        .selected_text(model.label())
                        .width(290.0)
                        .show_ui(ui, |ui| {
                            for m in WhisperModel::ALL {
                                ui.selectable_value(model, *m, m.label());
                            }
                        });
                    if *model != before_model {
                        action = ConfigAction::ModelChanged;
                    }
                    ui.end_row();
                });

            ui.add_space(6.0);
            ui.label(RichText::new("Formatos de saída:").strong().size(12.5));
            ui.horizontal_wrapped(|ui| {
                for fmt in OutputFormat::ALL {
                    let mut checked = output_config.formats.contains(fmt);
                    if ui.checkbox(&mut checked, fmt.label()).changed() {
                        if checked {
                            output_config.formats.insert(*fmt);
                        } else {
                            output_config.formats.remove(fmt);
                            if output_config.formats.is_empty() {
                                output_config.formats.insert(OutputFormat::PlainTxt);
                            }
                        }
                    }
                }
            });

            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut output_config.break_paragraphs_on_pause,
                    "Quebrar parágrafos em pausas longas (>2.5s)",
                );
                let prev_diar = *diarization_enabled;
                ui.checkbox(
                    diarization_enabled,
                    "Identificar falantes (Locutor 1, Locutor 2... — ONNX)",
                );
                if *diarization_enabled != prev_diar {
                    action = ConfigAction::DiarizationToggled;
                }
                ui.checkbox(
                    resume_checkpoints,
                    "Retomar sessões interrompidas (checkpoint incremental)",
                );
            });

            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Preset de Glossário:").strong().size(12.5));
                let current_name = editor
                    .selected_preset_id
                    .as_deref()
                    .and_then(|id| preset_store.find(id))
                    .map(|p| p.name.as_str())
                    .unwrap_or("Personalizado / Novo");

                egui::ComboBox::from_id_salt("preset_combo")
                    .selected_text(current_name)
                    .width(240.0)
                    .show_ui(ui, |ui| {
                        for p in &preset_store.presets {
                            if ui
                                .selectable_label(
                                    editor.selected_preset_id.as_deref() == Some(p.id.as_str()),
                                    &p.name,
                                )
                                .clicked()
                            {
                                action = ConfigAction::PresetSelected(p.id.clone());
                            }
                        }
                    });
                if ui.small_button("Novo").clicked() {
                    action = ConfigAction::NewPreset;
                }
                if ui.small_button("Salvar").clicked() {
                    action = ConfigAction::SavePreset;
                }
                if editor.selected_preset_id.is_some() {
                    if ui.small_button("Duplicar").clicked() {
                        action = ConfigAction::DuplicatePreset;
                    }
                    if ui.small_button("Excluir").clicked() {
                        action = ConfigAction::DeletePreset;
                    }
                }
            });

            ui.collapsing("Editar termos e nomes do glossário (melhora precisão)", |ui| {
                ui.horizontal(|ui| {
                    ui.label("Nome:");
                    ui.add(
                        egui::TextEdit::singleline(&mut editor.name)
                            .desired_width(220.0)
                            .hint_text("Ex.: Sessão Ordinária 2026"),
                    );
                    ui.label("Descrição:");
                    ui.add(
                        egui::TextEdit::singleline(&mut editor.description)
                            .desired_width(260.0)
                            .hint_text("Opcional"),
                    );
                });
                ui.add(
                    egui::TextEdit::multiline(&mut editor.prompt_text)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text(
                            "Liste nomes de parlamentares, órgãos, siglas e termos regimentais separados por vírgula...",
                        ),
                );
            });

            if let Some((msg, color)) = &editor.feedback {
                ui.label(RichText::new(msg).size(11.5).color(*color));
            }
        });
    });

    action
}

pub enum ExecutionAction {
    None,
    StartBatch,
    CancelBatch,
    OpenFolder(PathBuf),
    CopyReport,
    SaveReportTxt,
    SaveReportJson,
}

pub fn render_execution_and_report(
    ui: &mut Ui,
    busy: bool,
    can_start: bool,
    progress: Option<&JobProgress>,
    report: Option<&TranscriptionReport>,
) -> ExecutionAction {
    let mut action = ExecutionAction::None;

    card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            let start_btn = egui::Button::new(
                RichText::new("Iniciar Transcrição")
                    .strong()
                    .color(Color32::WHITE),
            )
            .fill(ACCENT_BLUE);
            if ui.add_enabled(!busy && can_start, start_btn).clicked() {
                action = ExecutionAction::StartBatch;
            }
            if busy
                && ui
                    .add(
                        egui::Button::new(RichText::new("Cancelar").color(Color32::WHITE))
                            .fill(ACCENT_RED),
                    )
                    .clicked()
            {
                action = ExecutionAction::CancelBatch;
            }
            if !busy && !can_start {
                ui.label(
                    RichText::new("Adicione ao menos um arquivo e garanta as dependências prontas.")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
            }
        });

        if let Some(p) = progress {
            ui.add_space(6.0);
            let file_label = p
                .file_path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| p.file_path.display().to_string());
            ui.label(
                RichText::new(format!("{} — {}", file_label, p.stage.label()))
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.add(
                ProgressBar::new((p.overall_percent / 100.0).clamp(0.0, 1.0))
                    .show_percentage()
                    .animate(busy),
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Decorrido: {}",
                        format_duration_hms(p.elapsed_secs)
                    ))
                    .size(12.0)
                    .color(TEXT_MUTED),
                );
                let eta_text = p
                    .eta_secs
                    .map(format_duration_hms)
                    .unwrap_or_else(|| "calculando...".to_string());
                ui.label(
                    RichText::new(format!("Restante (ETA): {}", eta_text))
                        .size(12.0)
                        .color(ACCENT_BLUE),
                );
                if let Some(rt) = p.realtime_factor {
                    ui.label(
                        RichText::new(format!("Velocidade: {:.1}x tempo real", rt))
                            .size(12.0)
                            .color(ACCENT_EMERALD),
                    );
                }
            });
        }
    });

    if let Some(rep) = report {
        ui.add_space(6.0);
        banner_frame(ACCENT_EMERALD).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Relatório Final da Transcrição")
                        .size(15.0)
                        .strong()
                        .color(ACCENT_EMERALD),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Salvar .json").clicked() {
                        action = ExecutionAction::SaveReportJson;
                    }
                    if ui.button("Salvar .txt").clicked() {
                        action = ExecutionAction::SaveReportTxt;
                    }
                    if ui.button("Copiar relatório").clicked() {
                        action = ExecutionAction::CopyReport;
                    }
                    if let Some(dir) = rep.output_files.first().and_then(|f| f.parent()) {
                        if ui.button("Abrir pasta").clicked() {
                            action = ExecutionAction::OpenFolder(dir.to_path_buf());
                        }
                    }
                });
            });

            egui::Grid::new("report_grid")
                .num_columns(2)
                .spacing([18.0, 4.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Arquivo:").color(TEXT_MUTED));
                    ui.label(format!(
                        "{} ({})",
                        rep.source_file,
                        format_bytes(rep.source_size_bytes)
                    ));
                    ui.end_row();

                    ui.label(RichText::new("Duração / Tempo total:").color(TEXT_MUTED));
                    ui.label(format!(
                        "{} / {} ({:.1}x tempo real)",
                        format_duration_hms(rep.audio_duration_secs),
                        format_duration_hms(rep.total_time_secs),
                        rep.realtime_factor
                    ));
                    ui.end_row();

                    ui.label(RichText::new("Hardware / Threads:").color(TEXT_MUTED));
                    ui.label(format!(
                        "{} • {} ({} threads)",
                        rep.backend.label(),
                        rep.resource_profile.label(),
                        rep.threads_used
                    ));
                    ui.end_row();

                    ui.label(RichText::new("Modelo / Idioma:").color(TEXT_MUTED));
                    ui.label(format!(
                        "{} • {}",
                        rep.model.filename(),
                        rep.language.label()
                    ));
                    ui.end_row();

                    ui.label(RichText::new("Conteúdo:").color(TEXT_MUTED));
                    let sp_info = if rep.diarization_enabled {
                        format!(" • {} locutores", rep.speakers_detected)
                    } else {
                        String::new()
                    };
                    ui.label(format!(
                        "{} palavras • {} caracteres • {} segmentos{}",
                        rep.word_count, rep.char_count, rep.segment_count, sp_info
                    ));
                    ui.end_row();
                });

            if !rep.output_files.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new("Arquivos gerados:").strong().size(12.0));
                for f in &rep.output_files {
                    ui.label(RichText::new(format!("• {}", f.display())).size(11.5));
                }
            }
        });
    }

    action
}

pub fn render_dependencies_window(
    ctx: &egui::Context,
    open: &mut bool,
    paths: &AppPaths,
    deps: &DependencyStatusReport,
    downloading: bool,
) -> Option<HeaderAction> {
    let mut action = None;
    egui::Window::new("Bibliotecas Auxiliares e Modelos")
        .open(open)
        .resizable(true)
        .default_width(560.0)
        .show(ctx, |ui| {
            ui.label(
                RichText::new(format!("Pasta de dados: {}", paths.root_dir.display()))
                    .size(11.5)
                    .color(TEXT_MUTED),
            );
            ui.separator();
            for status in &deps.items {
                ui.horizontal(|ui| {
                    let color = if status.installed {
                        ACCENT_EMERALD
                    } else {
                        ACCENT_AMBER
                    };
                    let tag = if status.installed { "OK" } else { "AUSENTE" };
                    badge(ui, tag, color);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(status.item.display_name()).strong());
                        ui.label(RichText::new(&status.detail).size(11.5).color(TEXT_MUTED));
                    });
                });
                ui.add_space(4.0);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if !deps.all_ready()
                    && !downloading
                    && ui.button("Baixar itens ausentes").clicked()
                {
                    action = Some(HeaderAction::StartDownload);
                }
                if ui.button("Verificar novamente").clicked() {
                    action = Some(HeaderAction::RefreshDeps);
                }
            });
        });
    action
}
