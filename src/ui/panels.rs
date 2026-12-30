use crate::core::dependencies::{AppPaths, DependencyStatusReport, DownloadProgress};
use crate::core::hardware::{recommended_threads, HardwareInfo};
use crate::core::presets::PresetStore;
use crate::core::report::TranscriptionReport;
use crate::core::settings::UiLanguage;
use crate::core::types::{
    format_bytes, format_duration_hms, JobProgress, Language, OutputConfig, OutputFormat,
    ResourceProfile, WhisperModel,
};
use crate::ui::i18n::UiText;
use crate::ui::theme::{
    badge, badge_text, banner_frame, section_frame, well_frame, ACCENT_AMBER, ACCENT_BLUE,
    ACCENT_EMERALD, ACCENT_RED, BG_EXTREME, BORDER_SUBTLE, TEXT_MUTED, TEXT_PRIMARY,
};
use egui::{Color32, CornerRadius, Margin, ProgressBar, RichText, Stroke, Ui};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub enum QueueItemState {
    Pending,
    Resumable { done: usize, total: usize },
    Processing,
    Completed(Box<TranscriptionReport>),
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
    UiLanguageChanged(UiLanguage),
    ProfileChanged(ResourceProfile),
    ToggleDepsWindow,
    StartDownload,
    CancelDownload,
    RefreshDeps,
    ReinstallWhisperEngine,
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

pub struct PresetEditorState {
    pub selected_preset_id: Option<String>,
    pub name: String,
    pub description: String,
    pub prompt_text: String,
    pub feedback: Option<(String, Color32)>,
}

pub enum ConfigAction {
    None,
    SettingChanged,
    ModelChanged,
    DiarizationToggled,
    PresetSelected(String),
    SavePreset,
    NewPreset,
    DuplicatePreset,
    DeletePreset,
    RestoreDefaults,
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

pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate(String),
    Available { version: String, url: String },
    Error(String),
}

pub enum FooterAction {
    None,
    CheckUpdates,
    OpenUpdateUrl(String),
    DismissUpdate,
}

const WIDE_LAYOUT_BREAKPOINT: f32 = 1120.0;
const CONTROL_HEIGHT: f32 = 24.0;
const EXEC_BUTTON_HEIGHT: f32 = 28.0;
const QUEUE_ROW_HEIGHT: f32 = 26.0;
const STATUS_BAR_HEIGHT: f32 = 26.0;

fn centered_rich_label(ui: &mut Ui, rich: RichText, height: f32) {
    let galley = egui::WidgetText::from(rich).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    let size = egui::vec2(galley.size().x, height);
    let (rect, _resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let text_pos = egui::pos2(rect.left(), rect.center().y - galley.size().y * 0.5);
    ui.painter().galley(text_pos, galley, TEXT_PRIMARY);
}

fn centered_label(ui: &mut Ui, text: &str, height: f32) {
    centered_rich_label(ui, RichText::new(text).size(11.5).color(TEXT_MUTED), height);
}

fn action_button<'a>(text: impl Into<egui::WidgetText>, height: f32) -> egui::Button<'a> {
    egui::Button::new(text)
        .min_size(egui::vec2(0.0, height))
        .corner_radius(CornerRadius::same(3))
}

fn primary_button<'a>(text: impl Into<egui::WidgetText>, height: f32) -> egui::Button<'a> {
    egui::Button::new(text)
        .fill(ACCENT_BLUE)
        .stroke(Stroke::new(1.0_f32, ACCENT_BLUE))
        .min_size(egui::vec2(0.0, height))
        .corner_radius(CornerRadius::same(3))
}

fn danger_button<'a>(text: impl Into<egui::WidgetText>, height: f32) -> egui::Button<'a> {
    egui::Button::new(text)
        .fill(ACCENT_RED)
        .stroke(Stroke::new(1.0_f32, ACCENT_RED))
        .min_size(egui::vec2(0.0, height))
        .corner_radius(CornerRadius::same(3))
}

fn styled_progress_bar(frac: f32, animate: bool) -> ProgressBar {
    let clamped = frac.clamp(0.0, 1.0);
    ProgressBar::new(clamped)
        .fill(ACCENT_BLUE)
        .corner_radius(CornerRadius::same(3))
        .desired_height(18.0)
        .animate(animate)
        .text(
            RichText::new(format!("{:.0}%", clamped * 100.0))
                .monospace()
                .strong()
                .size(11.0)
                .color(Color32::WHITE),
        )
}

fn render_header_title(ui: &mut Ui) {
    centered_rich_label(
        ui,
        RichText::new("SONORA")
            .size(15.0)
            .strong()
            .color(TEXT_PRIMARY),
        CONTROL_HEIGHT,
    );
    badge_text(
        ui,
        RichText::new(concat!("v", env!("CARGO_PKG_VERSION"))).monospace(),
        TEXT_MUTED,
    );
}

fn render_header_badges(ui: &mut Ui, t: &UiText, hardware: &HardwareInfo) {
    let gpu_color = if hardware.recommended_backend.uses_gpu() {
        ACCENT_EMERALD
    } else {
        ACCENT_BLUE
    };
    badge_text(
        ui,
        RichText::new(t.backend_label(&hardware.recommended_backend)).monospace(),
        gpu_color,
    );
    badge_text(
        ui,
        RichText::new(format!(
            "RAM {} / {}",
            format_bytes(hardware.available_ram_mb * 1024 * 1024),
            format_bytes(hardware.total_ram_mb * 1024 * 1024)
        ))
        .monospace(),
        TEXT_MUTED,
    );
}

fn render_header_controls_inner(
    ui: &mut Ui,
    t: &UiText,
    profile: ResourceProfile,
    threads: usize,
) -> HeaderAction {
    let mut action = HeaderAction::None;
    let spacing = ui.spacing_mut();
    spacing.interact_size.y = CONTROL_HEIGHT;
    spacing.button_padding = egui::vec2(8.0, 3.0);
    spacing.item_spacing = egui::vec2(6.0, 4.0);

    centered_label(ui, t.resources_label(), CONTROL_HEIGHT);
    let mut selected_profile = profile;
    egui::ComboBox::from_id_salt("resource_profile_combo")
        .selected_text(
            RichText::new(format!("{} ({} thr)", t.resource_profile_label(profile), threads))
                .monospace()
                .size(11.5),
        )
        .show_ui(ui, |ui| {
            for p in ResourceProfile::ALL {
                if ui
                    .selectable_value(&mut selected_profile, *p, t.resource_profile_label(*p))
                    .changed()
                {
                    action = HeaderAction::ProfileChanged(*p);
                }
            }
        });

    if ui
        .add(action_button(
            RichText::new(t.libs_and_models_btn()).size(11.5),
            CONTROL_HEIGHT,
        ))
        .clicked()
    {
        action = HeaderAction::ToggleDepsWindow;
    }

    centered_label(ui, t.ui_lang_label(), CONTROL_HEIGHT);
    let mut selected_ui_lang = t.lang;
    egui::ComboBox::from_id_salt("ui_lang_combo")
        .selected_text(
            RichText::new(selected_ui_lang.short_label())
                .monospace()
                .size(11.5),
        )
        .width(68.0)
        .show_ui(ui, |ui| {
            for l in UiLanguage::ALL {
                if ui
                    .selectable_value(&mut selected_ui_lang, *l, l.label())
                    .changed()
                {
                    action = HeaderAction::UiLanguageChanged(*l);
                }
            }
        });
    action
}

/// Barra superior acoplada compacta (`TopBottomPanel::top`).
pub fn render_top_bar(
    ui: &mut Ui,
    t: &UiText,
    hardware: &HardwareInfo,
    profile: ResourceProfile,
) -> HeaderAction {
    let mut action = HeaderAction::None;
    let threads = recommended_threads(hardware.physical_cores, profile);
    let avail = ui.available_width();

    if avail >= WIDE_LAYOUT_BREAKPOINT {
        let right_w = 480.0_f32;
        let left_w = (avail - right_w - 8.0).max(280.0);
        ui.allocate_ui_with_layout(
            egui::vec2(avail, CONTROL_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(left_w, CONTROL_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        render_header_title(ui);
                        ui.add_space(6.0);
                        render_header_badges(ui, t, hardware);
                    },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_height(CONTROL_HEIGHT);
                        action = render_header_controls_inner(ui, t, profile, threads);
                    });
                });
            },
        );
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            render_header_title(ui);
            action = render_header_controls_inner(ui, t, profile, threads);
        });
        ui.add_space(3.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            render_header_badges(ui, t, hardware);
        });
    }
    action
}

fn render_banner_buttons(ui: &mut Ui, t: &UiText) -> HeaderAction {
    let mut action = HeaderAction::None;
    let spacing = ui.spacing_mut();
    spacing.interact_size.y = CONTROL_HEIGHT;
    spacing.button_padding = egui::vec2(8.0, 3.0);
    spacing.item_spacing = egui::vec2(6.0, 4.0);

    if ui
        .add(action_button(
            RichText::new(t.recheck_btn()).size(11.5),
            CONTROL_HEIGHT,
        ))
        .clicked()
    {
        action = HeaderAction::RefreshDeps;
    }
    if ui
        .add(primary_button(
            RichText::new(t.download_now_btn())
                .size(11.5)
                .strong()
                .color(Color32::WHITE),
            CONTROL_HEIGHT,
        ))
        .clicked()
    {
        action = HeaderAction::StartDownload;
    }
    action
}

/// Banner contextual de dependências ausentes ou download em andamento.
pub fn render_dependency_banner(
    ui: &mut Ui,
    t: &UiText,
    deps: &DependencyStatusReport,
    downloading: bool,
    download_progress: Option<&DownloadProgress>,
    last_download_error: Option<&str>,
) -> HeaderAction {
    if deps.all_ready() && !downloading && last_download_error.is_none() {
        return HeaderAction::None;
    }

    let mut action = HeaderAction::None;
    let accent = if last_download_error.is_some() {
        ACCENT_RED
    } else {
        ACCENT_AMBER
    };

    banner_frame(accent).show(ui, |ui| {
        if downloading {
            ui.horizontal(|ui| {
                centered_rich_label(
                    ui,
                    RichText::new(t.downloading_title())
                        .size(12.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                    CONTROL_HEIGHT,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(action_button(
                            RichText::new(t.cancel_download_btn()).size(11.5),
                            CONTROL_HEIGHT,
                        ))
                        .clicked()
                    {
                        action = HeaderAction::CancelDownload;
                    }
                });
            });
            if let Some(dp) = download_progress {
                let frac = dp
                    .total_bytes
                    .filter(|&tot| tot > 0)
                    .map(|tot| (dp.downloaded_bytes as f32 / tot as f32).clamp(0.0, 1.0))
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
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{} - {} {}", dp.item_label, size_txt, speed))
                            .monospace()
                            .size(11.0)
                            .color(TEXT_MUTED),
                    )
                    .truncate(),
                );
                ui.add_space(2.0);
                ui.add(styled_progress_bar(frac, true));
            }
        } else {
            let missing = deps.missing_items();
            let summary = missing
                .iter()
                .map(|m| format!("{} ({})", m.display_name(), m.approx_size_label()))
                .collect::<Vec<_>>()
                .join("  |  ");
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(t.missing_deps_title())
                            .size(12.0)
                            .strong()
                            .color(accent),
                    );
                    ui.add(
                        egui::Label::new(RichText::new(&summary).size(11.5).color(TEXT_PRIMARY))
                            .wrap(),
                    );
                    if let Some(err) = last_download_error {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("{} {}", t.last_error_prefix(), err))
                                    .monospace()
                                    .size(11.0)
                                    .color(ACCENT_RED),
                            )
                            .wrap(),
                        );
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let btn_action = render_banner_buttons(ui, t);
                if !matches!(btn_action, HeaderAction::None) {
                    action = btn_action;
                }
            });
        }
    });
    action
}

/// Banner informativo discreto exibido apenas quando houver versão mais recente.
pub fn render_update_banner(ui: &mut Ui, t: &UiText, status: &UpdateStatus) -> FooterAction {
    let mut action = FooterAction::None;
    if let UpdateStatus::Available { version, url } = status {
        banner_frame(ACCENT_BLUE).show(ui, |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), CONTROL_HEIGHT),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    centered_rich_label(
                        ui,
                        RichText::new(t.update_available_title(version))
                            .monospace()
                            .size(11.5)
                            .strong()
                            .color(Color32::from_rgb(147, 197, 253)),
                        CONTROL_HEIGHT,
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(action_button(RichText::new("X").size(11.0), CONTROL_HEIGHT))
                            .clicked()
                        {
                            action = FooterAction::DismissUpdate;
                        }
                        if ui
                            .add(action_button(
                                RichText::new(t.open_download_btn()).size(11.5).strong(),
                                CONTROL_HEIGHT,
                            ))
                            .clicked()
                        {
                            action = FooterAction::OpenUpdateUrl(url.clone());
                        }
                    });
                },
            );
        });
    }
    action
}

/// Painel lateral de configurações, formatos, opções e glossário (`SidePanel::left`).
#[allow(clippy::too_many_arguments)]
pub fn render_config_panel(
    ui: &mut Ui,
    t: &UiText,
    language: &mut Language,
    model: &mut WhisperModel,
    output_config: &mut OutputConfig,
    diarization_enabled: &mut bool,
    resume_checkpoints: &mut bool,
    confidential_mode: &mut bool,
    preset_store: &PresetStore,
    editor: &mut PresetEditorState,
    busy: bool,
) -> ConfigAction {
    let mut action = ConfigAction::None;

    ui.label(
        RichText::new(t.config_title())
            .size(12.5)
            .strong()
            .color(TEXT_PRIMARY),
    );
    ui.add_space(2.0);
    ui.separator();
    ui.add_space(4.0);

    egui::ScrollArea::vertical()
        .id_salt("config_sidebar_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                let combo_w = (ui.available_width() - 96.0).max(140.0);
                egui::Grid::new("cfg_grid")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(t.transcription_language_label())
                                .size(11.5)
                                .color(TEXT_MUTED),
                        );
                        let prev_lang = *language;
                        egui::ComboBox::from_id_salt("lang_combo")
                            .selected_text(t.language_label(*language))
                            .width(combo_w)
                            .show_ui(ui, |ui| {
                                for l in Language::ALL {
                                    ui.selectable_value(language, *l, t.language_label(*l));
                                }
                            });
                        if *language != prev_lang {
                            action = ConfigAction::SettingChanged;
                        }
                        ui.end_row();

                        ui.label(
                            RichText::new(t.model_label())
                                .size(11.5)
                                .color(TEXT_MUTED),
                        );
                        let before_model = *model;
                        egui::ComboBox::from_id_salt("model_combo")
                            .selected_text(t.whisper_model_label(*model))
                            .width(combo_w)
                            .show_ui(ui, |ui| {
                                for m in WhisperModel::ALL {
                                    ui.selectable_value(model, *m, t.whisper_model_label(*m));
                                }
                            });
                        if *model != before_model {
                            action = ConfigAction::ModelChanged;
                        }
                        ui.end_row();
                    });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                ui.label(
                    RichText::new(t.output_formats_label())
                        .size(11.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(4.0);
                egui::Grid::new("formats_grid")
                    .num_columns(2)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        for (i, fmt) in OutputFormat::ALL.iter().enumerate() {
                            let mut checked = output_config.formats.contains(fmt);
                            if ui.checkbox(&mut checked, t.format_label(*fmt)).changed() {
                                if checked {
                                    output_config.formats.insert(*fmt);
                                } else {
                                    output_config.formats.remove(fmt);
                                    if output_config.formats.is_empty() {
                                        output_config.formats.insert(OutputFormat::PlainTxt);
                                    }
                                }
                            }
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                ui.checkbox(
                    &mut output_config.break_paragraphs_on_pause,
                    t.opt_break_paragraphs(),
                );
                let prev_diar = *diarization_enabled;
                ui.checkbox(diarization_enabled, t.opt_diarization());
                if *diarization_enabled != prev_diar {
                    action = ConfigAction::DiarizationToggled;
                }
                if ui
                    .add_enabled(
                        !*confidential_mode,
                        egui::Checkbox::new(resume_checkpoints, t.opt_resume_checkpoints()),
                    )
                    .changed()
                {
                    action = ConfigAction::SettingChanged;
                }
                if ui
                    .checkbox(confidential_mode, t.opt_confidential_mode())
                    .changed()
                {
                    action = ConfigAction::SettingChanged;
                }
                if ui
                    .checkbox(
                        &mut output_config.mark_legislative_phases,
                        t.opt_mark_phases(),
                    )
                    .changed()
                {
                    action = ConfigAction::SettingChanged;
                }
                if ui
                    .checkbox(
                        &mut output_config.normalize_itapeva_toponyms,
                        t.opt_normalize_itapeva(),
                    )
                    .changed()
                {
                    action = ConfigAction::SettingChanged;
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                ui.label(
                    RichText::new(t.preset_label())
                        .strong()
                        .size(11.5)
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(4.0);
                let current_name = editor
                    .selected_preset_id
                    .as_deref()
                    .and_then(|id| preset_store.find(id))
                    .map(|p| p.name.as_str())
                    .unwrap_or_else(|| t.preset_custom());

                let preset_w = ui.available_width().max(180.0);
                egui::ComboBox::from_id_salt("preset_combo")
                    .selected_text(current_name)
                    .width(preset_w)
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

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let spacing = ui.spacing_mut();
                    spacing.interact_size.y = CONTROL_HEIGHT;
                    spacing.button_padding = egui::vec2(7.0, 3.0);
                    spacing.item_spacing = egui::vec2(4.0, 4.0);

                    if ui
                        .add(action_button(RichText::new(t.btn_new()).size(11.0), CONTROL_HEIGHT))
                        .clicked()
                    {
                        action = ConfigAction::NewPreset;
                    }
                    if ui
                        .add(action_button(RichText::new(t.btn_save()).size(11.0), CONTROL_HEIGHT))
                        .clicked()
                    {
                        action = ConfigAction::SavePreset;
                    }
                    if editor.selected_preset_id.is_some() {
                        if ui
                            .add(action_button(
                                RichText::new(t.btn_duplicate()).size(11.0),
                                CONTROL_HEIGHT,
                            ))
                            .clicked()
                        {
                            action = ConfigAction::DuplicatePreset;
                        }
                        if ui
                            .add(action_button(
                                RichText::new(t.btn_delete()).size(11.0),
                                CONTROL_HEIGHT,
                            ))
                            .clicked()
                        {
                            action = ConfigAction::DeletePreset;
                        }
                    }
                    if ui
                        .add(action_button(
                            RichText::new(t.btn_restore_defaults()).size(11.0),
                            CONTROL_HEIGHT,
                        ))
                        .clicked()
                    {
                        action = ConfigAction::RestoreDefaults;
                    }
                });

                ui.add_space(6.0);
                ui.collapsing(
                    RichText::new(t.edit_glossary_header())
                        .size(11.5)
                        .color(TEXT_PRIMARY),
                    |ui| {
                        ui.add_space(4.0);
                        let field_w = (ui.available_width() - 80.0).max(120.0);
                        egui::Grid::new("preset_fields_grid")
                            .num_columns(2)
                            .spacing([8.0, 6.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new(t.field_name()).size(11.5).color(TEXT_MUTED));
                                ui.add(
                                    egui::TextEdit::singleline(&mut editor.name)
                                        .desired_width(field_w)
                                        .margin(Margin::symmetric(6, 4))
                                        .vertical_align(egui::Align::Center)
                                        .hint_text(t.hint_preset_name()),
                                );
                                ui.end_row();

                                ui.label(
                                    RichText::new(t.field_description())
                                        .size(11.5)
                                        .color(TEXT_MUTED),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut editor.description)
                                        .desired_width(field_w)
                                        .margin(Margin::symmetric(6, 4))
                                        .vertical_align(egui::Align::Center)
                                        .hint_text(t.hint_optional()),
                                );
                                ui.end_row();
                            });
                        ui.add_space(6.0);
                        ui.add(
                            egui::TextEdit::multiline(&mut editor.prompt_text)
                                .desired_rows(5)
                                .desired_width(f32::INFINITY)
                                .margin(Margin::symmetric(6, 4))
                                .hint_text(t.hint_prompt()),
                        );
                    },
                );

                if let Some((msg, color)) = &editor.feedback {
                    ui.add_space(4.0);
                    ui.label(RichText::new(msg).size(11.0).color(*color));
                }
            });
        });

    action
}

/// Barra de toolbar e lista da fila de arquivos no `CentralPanel`.
pub fn render_queue_panel(
    ui: &mut Ui,
    t: &UiText,
    queue: &[QueueEntry],
    output_dir: Option<&Path>,
    busy: bool,
    max_list_height: f32,
) -> QueueAction {
    let mut action = QueueAction::None;

    ui.horizontal_wrapped(|ui| {
        let spacing = ui.spacing_mut();
        spacing.interact_size.y = CONTROL_HEIGHT;
        spacing.button_padding = egui::vec2(8.0, 3.0);
        spacing.item_spacing = egui::vec2(6.0, 4.0);

        centered_rich_label(
            ui,
            RichText::new(t.queue_title())
                .size(13.0)
                .strong()
                .color(TEXT_PRIMARY),
            CONTROL_HEIGHT,
        );
        ui.add_space(4.0);
        if ui
            .add_enabled(
                !busy,
                action_button(RichText::new(t.add_files_btn()).size(11.5), CONTROL_HEIGHT),
            )
            .clicked()
        {
            action = QueueAction::PickFiles;
        }
        if ui
            .add_enabled(
                !busy,
                action_button(RichText::new(t.output_dir_btn()).size(11.5), CONTROL_HEIGHT),
            )
            .clicked()
        {
            action = QueueAction::PickOutputDir;
        }
        if output_dir.is_some()
            && ui
                .add_enabled(
                    !busy,
                    action_button(
                        RichText::new(t.use_source_dir_btn()).size(11.5),
                        CONTROL_HEIGHT,
                    ),
                )
                .clicked()
        {
            action = QueueAction::ClearOutputDir;
        }
        if !queue.is_empty()
            && !busy
            && ui
                .add(action_button(
                    RichText::new(t.clear_finished_btn()).size(11.5),
                    CONTROL_HEIGHT,
                ))
                .clicked()
        {
            action = QueueAction::ClearFinished;
        }
    });

    ui.add_space(4.0);
    let out_label = match output_dir {
        Some(dir) => format!("{} {}", t.output_custom_prefix(), dir.display()),
        None => t.output_same_folder().to_string(),
    };
    ui.add(
        egui::Label::new(
            RichText::new(out_label)
                .monospace()
                .size(11.0)
                .color(TEXT_MUTED),
        )
        .truncate(),
    );
    ui.add_space(6.0);

    if queue.is_empty() {
        well_frame().show(ui, |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), (max_list_height - 20.0).clamp(80.0, 180.0)),
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| {
                    ui.label(RichText::new(t.drop_hint()).size(12.0).color(TEXT_MUTED));
                },
            );
        });
    } else {
        egui::Frame::new()
            .fill(BG_EXTREME)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::symmetric(6, 4))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("queue_scroll")
                    .max_height(max_list_height.max(96.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (idx, entry) in queue.iter().enumerate() {
                            let name = entry
                                .path
                                .file_name()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_else(|| entry.path.display().to_string());

                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), QUEUE_ROW_HEIGHT),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let spacing = ui.spacing_mut();
                                    spacing.interact_size.y = 22.0;
                                    spacing.button_padding = egui::vec2(6.0, 2.0);
                                    spacing.item_spacing = egui::vec2(6.0, 4.0);

                                    centered_rich_label(
                                        ui,
                                        RichText::new(format!("{:02}.", idx + 1))
                                            .monospace()
                                            .size(11.0)
                                            .color(TEXT_MUTED),
                                        QUEUE_ROW_HEIGHT,
                                    );

                                    // Renderiza controles e metadados à direita primeiro para que o nome trunque no espaço restante.
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add_enabled(
                                                    !busy,
                                                    action_button(
                                                        RichText::new("X").monospace().size(11.0),
                                                        22.0,
                                                    ),
                                                )
                                                .clicked()
                                            {
                                                action = QueueAction::Remove(idx);
                                            }
                                            if idx + 1 < queue.len()
                                                && ui
                                                    .add_enabled(
                                                        !busy,
                                                        action_button(
                                                            RichText::new("↓").size(11.0),
                                                            22.0,
                                                        ),
                                                    )
                                                    .clicked()
                                            {
                                                action = QueueAction::MoveDown(idx);
                                            }
                                            if idx > 0
                                                && ui
                                                    .add_enabled(
                                                        !busy,
                                                        action_button(
                                                            RichText::new("↑").size(11.0),
                                                            22.0,
                                                        ),
                                                    )
                                                    .clicked()
                                            {
                                                action = QueueAction::MoveUp(idx);
                                            }

                                            match &entry.state {
                                                QueueItemState::Pending => {
                                                    badge(ui, t.state_pending(), TEXT_MUTED)
                                                }
                                                QueueItemState::Resumable { done, total } => badge(
                                                    ui,
                                                    &t.state_resumable(*done, *total),
                                                    ACCENT_AMBER,
                                                ),
                                                QueueItemState::Processing => {
                                                    badge(ui, t.state_processing(), ACCENT_BLUE)
                                                }
                                                QueueItemState::Completed(_) => {
                                                    if ui
                                                        .add(action_button(
                                                            RichText::new(t.view_report_btn())
                                                                .size(11.0),
                                                            22.0,
                                                        ))
                                                        .clicked()
                                                    {
                                                        action = QueueAction::SelectReport(idx);
                                                    }
                                                    badge(ui, t.state_completed(), ACCENT_EMERALD);
                                                }
                                                QueueItemState::Failed(_) => {
                                                    badge(ui, t.state_failed(), ACCENT_RED)
                                                }
                                                QueueItemState::Canceled => {
                                                    badge(ui, t.state_canceled(), ACCENT_AMBER)
                                                }
                                            }

                                            centered_rich_label(
                                                ui,
                                                RichText::new(format!(
                                                    "({})",
                                                    format_bytes(entry.size_bytes)
                                                ))
                                                .monospace()
                                                .size(11.0)
                                                .color(TEXT_MUTED),
                                                QUEUE_ROW_HEIGHT,
                                            );

                                            ui.with_layout(
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(name)
                                                                .size(12.0)
                                                                .color(TEXT_PRIMARY),
                                                        )
                                                        .truncate(),
                                                    );
                                                },
                                            );
                                        },
                                    );
                                },
                            );

                            if let QueueItemState::Failed(err) = &entry.state {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(err)
                                            .monospace()
                                            .size(11.0)
                                            .color(ACCENT_RED),
                                    )
                                    .wrap(),
                                );
                            }
                            if idx + 1 < queue.len() {
                                ui.separator();
                            }
                        }
                    });
            });
    }

    action
}

/// Barra de execução, progresso em tempo real e relatório técnico final no `CentralPanel`.
pub fn render_execution_and_report(
    ui: &mut Ui,
    t: &UiText,
    busy: bool,
    can_start: bool,
    confidential_mode: bool,
    progress: Option<&JobProgress>,
    report: Option<&TranscriptionReport>,
) -> ExecutionAction {
    let mut action = ExecutionAction::None;

    ui.horizontal(|ui| {
        let spacing = ui.spacing_mut();
        spacing.interact_size.y = EXEC_BUTTON_HEIGHT;
        spacing.button_padding = egui::vec2(12.0, 5.0);
        spacing.item_spacing = egui::vec2(6.0, 4.0);

        if ui
            .add_enabled(
                !busy && can_start,
                primary_button(
                    RichText::new(t.start_btn())
                        .size(12.0)
                        .strong()
                        .color(Color32::WHITE),
                    EXEC_BUTTON_HEIGHT,
                ),
            )
            .clicked()
        {
            action = ExecutionAction::StartBatch;
        }
        if busy
            && ui
                .add(danger_button(
                    RichText::new(t.cancel_btn())
                        .size(12.0)
                        .strong()
                        .color(Color32::WHITE),
                    EXEC_BUTTON_HEIGHT,
                ))
                .clicked()
        {
            action = ExecutionAction::CancelBatch;
        }
        if !busy && !can_start {
            centered_label(ui, t.start_disabled_hint(), EXEC_BUTTON_HEIGHT);
        }
    });

    if let Some(p) = progress {
        ui.add_space(6.0);
        let file_label = p
            .file_path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| p.file_path.display().to_string());
        ui.add(
            egui::Label::new(
                RichText::new(format!("{} - {}", file_label, t.stage_label(&p.stage)))
                    .size(12.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            )
            .truncate(),
        );
        ui.add_space(2.0);
        ui.add(styled_progress_bar(p.overall_percent / 100.0, busy));
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(12.0, 4.0);
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    t.elapsed_label(),
                    format_duration_hms(p.elapsed_secs)
                ))
                .monospace()
                .size(11.5)
                .color(TEXT_MUTED),
            );
            let eta_text = p
                .eta_secs
                .map(format_duration_hms)
                .unwrap_or_else(|| t.calculating().to_string());
            ui.label(
                RichText::new(format!("{} {}", t.eta_label(), eta_text))
                    .monospace()
                    .size(11.5)
                    .color(Color32::from_rgb(147, 197, 253)),
            );
            if let Some(rt) = p.realtime_factor {
                ui.label(
                    RichText::new(t.speed_label(rt))
                        .monospace()
                        .size(11.5)
                        .color(ACCENT_EMERALD),
                );
            }
        });
    }

    if let Some(rep) = report {
        ui.add_space(8.0);
        section_frame().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let spacing = ui.spacing_mut();
                spacing.interact_size.y = CONTROL_HEIGHT;
                spacing.button_padding = egui::vec2(8.0, 3.0);
                spacing.item_spacing = egui::vec2(6.0, 4.0);

                centered_rich_label(
                    ui,
                    RichText::new(t.report_title())
                        .size(13.0)
                        .strong()
                        .color(ACCENT_EMERALD),
                    CONTROL_HEIGHT,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(action_button(
                            RichText::new(t.save_json_btn()).size(11.0),
                            CONTROL_HEIGHT,
                        ))
                        .clicked()
                    {
                        action = ExecutionAction::SaveReportJson;
                    }
                    if ui
                        .add(action_button(
                            RichText::new(t.save_txt_btn()).size(11.0),
                            CONTROL_HEIGHT,
                        ))
                        .clicked()
                    {
                        action = ExecutionAction::SaveReportTxt;
                    }
                    let copy_resp = ui
                        .add_enabled(
                            !confidential_mode,
                            action_button(
                                RichText::new(t.copy_report_btn()).size(11.0),
                                CONTROL_HEIGHT,
                            ),
                        )
                        .on_disabled_hover_text(t.copy_report_blocked_confidential_hint());
                    if copy_resp.clicked() {
                        action = ExecutionAction::CopyReport;
                    }
                    if let Some(dir) = rep.output_files.first().and_then(|f| f.parent()) {
                        if ui
                            .add(action_button(
                                RichText::new(t.open_folder_btn()).size(11.0),
                                CONTROL_HEIGHT,
                            ))
                            .clicked()
                        {
                            action = ExecutionAction::OpenFolder(dir.to_path_buf());
                        }
                    }
                });
            });

            if let Some(notice) = &rep.export_fallback_notice {
                ui.add_space(4.0);
                banner_frame(ACCENT_AMBER).show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(notice)
                                .monospace()
                                .size(11.0)
                                .color(ACCENT_AMBER),
                        )
                        .wrap(),
                    );
                });
            }

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            egui::Grid::new("report_grid")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.label(RichText::new(t.rep_file()).size(11.5).color(TEXT_MUTED));
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "{} ({})",
                                rep.source_file,
                                format_bytes(rep.source_size_bytes)
                            ))
                            .monospace()
                            .size(11.5),
                        )
                        .truncate(),
                    );
                    ui.end_row();

                    ui.label(
                        RichText::new(t.rep_duration_total())
                            .size(11.5)
                            .color(TEXT_MUTED),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} / {} ({:.1}x {})",
                            format_duration_hms(rep.audio_duration_secs),
                            format_duration_hms(rep.total_time_secs),
                            rep.realtime_factor,
                            t.rep_realtime_suffix()
                        ))
                        .monospace()
                        .size(11.5),
                    );
                    ui.end_row();

                    ui.label(
                        RichText::new(t.rep_hardware_threads())
                            .size(11.5)
                            .color(TEXT_MUTED),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} | {} ({} threads)",
                            t.backend_label(&rep.backend),
                            t.resource_profile_label(rep.resource_profile),
                            rep.threads_used
                        ))
                        .monospace()
                        .size(11.5),
                    );
                    ui.end_row();

                    ui.label(
                        RichText::new(t.rep_model_lang())
                            .size(11.5)
                            .color(TEXT_MUTED),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} | {}",
                            rep.model.filename(),
                            t.language_label(rep.language)
                        ))
                        .monospace()
                        .size(11.5),
                    );
                    ui.end_row();

                    ui.label(RichText::new(t.rep_content()).size(11.5).color(TEXT_MUTED));
                    ui.label(
                        RichText::new(t.rep_content_summary(
                            rep.word_count,
                            rep.char_count,
                            rep.segment_count,
                            rep.diarization_enabled,
                            rep.speakers_detected,
                        ))
                        .monospace()
                        .size(11.5),
                    );
                    ui.end_row();
                });

            if !rep.output_files.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(t.rep_files_generated())
                        .strong()
                        .size(11.5)
                        .color(TEXT_PRIMARY),
                );
                for f in &rep.output_files {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("- {}", f.display()))
                                .monospace()
                                .size(11.0)
                                .color(TEXT_MUTED),
                        )
                        .truncate(),
                    );
                }
            }
        });
    }

    action
}

/// Janela modal curta reservada para gerenciamento técnico de dependências.
#[allow(clippy::too_many_arguments)]
pub fn render_dependencies_window(
    ctx: &egui::Context,
    t: &UiText,
    open: &mut bool,
    paths: &AppPaths,
    deps: &DependencyStatusReport,
    downloading: bool,
    busy: bool,
) -> Option<HeaderAction> {
    let mut action = None;
    egui::Window::new(t.deps_window_title())
        .open(open)
        .resizable(true)
        .default_width(560.0)
        .show(ctx, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("{} {}", t.data_folder_label(), paths.root_dir.display()))
                        .monospace()
                        .size(11.0)
                        .color(TEXT_MUTED),
                )
                .truncate(),
            );
            ui.separator();
            for status in &deps.items {
                ui.horizontal(|ui| {
                    let color = if status.installed {
                        ACCENT_EMERALD
                    } else {
                        ACCENT_AMBER
                    };
                    let tag = if status.installed {
                        t.status_ok()
                    } else {
                        t.status_missing()
                    };
                    badge(ui, tag, color);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(status.item.display_name()).size(12.0).strong());
                        ui.label(RichText::new(&status.detail).size(11.0).color(TEXT_MUTED));
                    });
                });
                ui.add_space(4.0);
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                let spacing = ui.spacing_mut();
                spacing.interact_size.y = CONTROL_HEIGHT;
                spacing.button_padding = egui::vec2(8.0, 3.0);
                spacing.item_spacing = egui::vec2(6.0, 4.0);

                if !deps.all_ready()
                    && !downloading
                    && ui
                        .add(primary_button(
                            RichText::new(t.download_missing_btn())
                                .size(11.5)
                                .strong()
                                .color(Color32::WHITE),
                            CONTROL_HEIGHT,
                        ))
                        .clicked()
                {
                    action = Some(HeaderAction::StartDownload);
                }
                if ui
                    .add_enabled(
                        !downloading && !busy,
                        action_button(
                            RichText::new(t.reinstall_engine_btn()).size(11.5),
                            CONTROL_HEIGHT,
                        ),
                    )
                    .clicked()
                {
                    action = Some(HeaderAction::ReinstallWhisperEngine);
                }
                if ui
                    .add(action_button(
                        RichText::new(t.recheck_btn()).size(11.5),
                        CONTROL_HEIGHT,
                    ))
                    .clicked()
                {
                    action = Some(HeaderAction::RefreshDeps);
                }
            });
        });
    action
}

fn render_camara_logo(ui: &mut Ui, logo: &egui::TextureHandle, max_height: f32) {
    let size = logo.size_vec2();
    let scale = (max_height / size.y.max(1.0)).min(1.0);
    let draw_size = size * scale;
    ui.add(egui::Image::new((logo.id(), draw_size)));
}

/// Barra de status compacta (`TopBottomPanel::bottom`) com versão, atualizações e logo da Câmara.
pub fn render_branding_footer(
    ui: &mut Ui,
    t: &UiText,
    camara_logo: Option<&egui::TextureHandle>,
    update_status: &UpdateStatus,
) -> FooterAction {
    let mut action = FooterAction::None;
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), STATUS_BAR_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            centered_rich_label(
                ui,
                RichText::new(format!(
                    "Sonora v{} - {}",
                    env!("CARGO_PKG_VERSION"),
                    t.app_subtitle()
                ))
                .monospace()
                .size(11.0)
                .color(TEXT_MUTED),
                STATUS_BAR_HEIGHT,
            );
            ui.add_space(8.0);
            {
                let spacing = ui.spacing_mut();
                spacing.interact_size.y = 20.0;
                spacing.button_padding = egui::vec2(7.0, 1.0);
                let checking = matches!(update_status, UpdateStatus::Checking);
                if ui
                    .add_enabled(
                        !checking,
                        action_button(RichText::new(t.check_updates_btn()).size(10.5), 20.0),
                    )
                    .clicked()
                {
                    action = FooterAction::CheckUpdates;
                }
            }
            match update_status {
                UpdateStatus::Idle | UpdateStatus::Available { .. } => {}
                UpdateStatus::Checking => {
                    ui.add_space(4.0);
                    centered_rich_label(
                        ui,
                        RichText::new(t.checking_updates_label())
                            .monospace()
                            .size(10.5)
                            .color(TEXT_MUTED),
                        STATUS_BAR_HEIGHT,
                    );
                }
                UpdateStatus::UpToDate(ver) => {
                    ui.add_space(4.0);
                    centered_rich_label(
                        ui,
                        RichText::new(t.up_to_date_label(ver))
                            .monospace()
                            .size(10.5)
                            .color(ACCENT_EMERALD),
                        STATUS_BAR_HEIGHT,
                    );
                }
                UpdateStatus::Error(err) => {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(t.update_check_error_label())
                            .monospace()
                            .size(10.5)
                            .color(ACCENT_AMBER),
                    )
                    .on_hover_text(err);
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(logo) = camara_logo {
                    render_camara_logo(ui, logo, 22.0);
                    ui.add_space(6.0);
                }
                centered_rich_label(
                    ui,
                    RichText::new(t.footer_institution_label())
                        .size(10.5)
                        .color(TEXT_MUTED),
                    STATUS_BAR_HEIGHT,
                );
            });
        },
    );
    action
}

/// Tela de carregamento exibida imediatamente enquanto hardware e dependências são verificados.
pub fn render_startup_loader(
    ui: &mut Ui,
    t: &UiText,
    app_icon: Option<&egui::TextureHandle>,
    camara_logo: Option<&egui::TextureHandle>,
) {
    ui.vertical_centered(|ui| {
        let avail_h = ui.available_height();
        ui.add_space((avail_h * 0.24).max(40.0));

        if let Some(icon) = app_icon {
            ui.add(egui::Image::new((icon.id(), egui::vec2(72.0, 72.0))));
            ui.add_space(10.0);
        }

        ui.horizontal(|ui| {
            let group_w = 180.0;
            ui.add_space(((ui.available_width() - group_w) * 0.5).max(0.0));
            ui.label(
                RichText::new("SONORA")
                    .size(26.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            badge_text(
                ui,
                RichText::new(concat!("v", env!("CARGO_PKG_VERSION"))).monospace(),
                TEXT_MUTED,
            );
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new(t.app_subtitle())
                .size(12.5)
                .color(TEXT_MUTED),
        );

        ui.add_space(20.0);
        ui.add(egui::Spinner::new().size(26.0).color(ACCENT_BLUE));
        ui.add_space(10.0);
        ui.label(
            RichText::new(t.startup_loading_message())
                .monospace()
                .size(12.0)
                .color(TEXT_PRIMARY),
        );

        if let Some(logo) = camara_logo {
            ui.add_space(34.0);
            render_camara_logo(ui, logo, 47.0);
            ui.add_space(6.0);
            ui.label(
                RichText::new(t.footer_institution_label())
                    .size(11.0)
                    .color(TEXT_MUTED),
            );
        }
    });
}
