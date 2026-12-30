use crate::core::dependencies::{
    check_dependencies, check_sonora_update, download_missing_dependencies,
    remove_whisper_engine_files, AppPaths, DependencyStatusReport, DownloadProgress,
    UpdateCheckResult,
};
use crate::core::hardware::HardwareInfo;
use crate::core::pipeline::{inspect_resumable_checkpoint, run_batch, BatchConfig, PipelineEvent};
use crate::core::presets::PresetStore;
use crate::core::report::TranscriptionReport;
use crate::core::security::{set_confidential_logging, zeroize_report};
use crate::core::settings::{AppSettings, UiLanguage};
use crate::core::types::{JobProgress, Language, OutputConfig, ResourceProfile, WhisperModel};
use crate::ui::i18n::UiText;
use crate::ui::panels::{
    render_branding_footer, render_config_panel, render_dependencies_window,
    render_dependency_banner, render_execution_and_report, render_queue_panel,
    render_startup_loader, render_top_bar, render_update_banner, ConfigAction, ExecutionAction,
    FooterAction, HeaderAction, PresetEditorState, QueueAction, QueueEntry, QueueItemState,
    UpdateStatus,
};
use crate::ui::theme::{
    apply_sonora_theme, docked_panel_frame, ACCENT_EMERALD, ACCENT_RED, BG_ROOT,
};
use crossbeam_channel::{unbounded, Receiver};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

const SUPPORTED_EXTS: &[&str] = &[
    "mp4", "mkv", "mov", "webm", "avi", "m4v", "mp3", "wav", "m4a", "ogg", "flac", "aac", "wma",
];

enum DownloadEvent {
    Progress(DownloadProgress),
    Finished(Result<(), String>),
}

struct StartupResult {
    hardware: HardwareInfo,
    deps_report: DependencyStatusReport,
}

pub struct SonoraApp {
    paths: AppPaths,
    hardware: HardwareInfo,
    ui_language: UiLanguage,
    resource_profile: ResourceProfile,
    model: WhisperModel,
    language: Language,
    output_config: OutputConfig,
    diarization_enabled: bool,
    resume_checkpoints: bool,
    confidential_mode: bool,

    preset_store: PresetStore,
    preset_editor: PresetEditorState,

    deps_report: DependencyStatusReport,
    show_deps_window: bool,
    downloading: bool,
    download_progress: Option<DownloadProgress>,
    last_download_error: Option<String>,
    download_rx: Option<Receiver<DownloadEvent>>,
    download_cancel: Option<Arc<AtomicBool>>,

    queue: Vec<QueueEntry>,
    running_batch: bool,
    current_progress: Option<JobProgress>,
    selected_report: Option<TranscriptionReport>,
    pipeline_rx: Option<Receiver<PipelineEvent>>,
    pipeline_cancel: Option<Arc<AtomicBool>>,

    startup_rx: Option<Receiver<StartupResult>>,
    did_initial_maximize: bool,
    update_status: UpdateStatus,
    update_rx: Option<Receiver<Result<UpdateCheckResult, String>>>,
    app_icon_tex: Option<egui::TextureHandle>,
    camara_logo_tex: Option<egui::TextureHandle>,
}

impl SonoraApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_sonora_theme(&cc.egui_ctx);

        let paths = AppPaths::discover();
        let _ = paths.ensure_dirs();
        let settings = AppSettings::load_or_default(&paths.settings_file());
        set_confidential_logging(settings.confidential_mode);
        let model = settings.model;
        let language = settings.transcription_language;
        let preset_store = PresetStore::load_or_create(&paths.presets_file())
            .unwrap_or_else(|_| PresetStore::with_defaults());

        let initial_preset = settings
            .selected_preset_id
            .as_deref()
            .and_then(|id| preset_store.find(id))
            .or_else(|| preset_store.presets.first())
            .cloned();

        let preset_editor = PresetEditorState {
            selected_preset_id: initial_preset.as_ref().map(|p| p.id.clone()),
            name: initial_preset
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_default(),
            description: initial_preset
                .as_ref()
                .map(|p| p.description.clone())
                .unwrap_or_default(),
            prompt_text: initial_preset
                .as_ref()
                .map(|p| p.prompt_text.clone())
                .unwrap_or_default(),
            feedback: None,
        };

        let output_config = OutputConfig {
            output_dir: settings.output_dir.filter(|p| p.is_dir()),
            mark_legislative_phases: settings.mark_legislative_phases,
            normalize_itapeva_toponyms: settings.normalize_itapeva_toponyms,
            ..OutputConfig::default()
        };

        let placeholder_hardware = HardwareInfo {
            cpu_brand: String::new(),
            physical_cores: 2,
            logical_cores: 2,
            total_ram_mb: 0,
            available_ram_mb: 0,
            detected_backends: Vec::new(),
            recommended_backend: crate::core::types::ComputeBackend::Cpu,
        };
        let placeholder_deps = DependencyStatusReport { items: Vec::new() };

        // Carrega detecção de hardware e dependências em background para abrir a janela imediatamente.
        let (startup_tx, startup_rx) = unbounded();
        let bg_paths = paths.clone();
        let bg_diarization = settings.diarization_enabled;
        thread::spawn(move || {
            let hardware = HardwareInfo::detect(model);
            let deps_report = check_dependencies(
                &bg_paths,
                &hardware.recommended_backend,
                model,
                bg_diarization,
            );
            let _ = startup_tx.send(StartupResult {
                hardware,
                deps_report,
            });
        });

        let app_icon_tex = load_texture(&cc.egui_ctx, "sonora_app_icon", APP_ICON_PNG);
        let camara_logo_tex = load_texture(&cc.egui_ctx, "camara_itapeva_logo", CAMARA_LOGO_PNG);

        let t = UiText::new(settings.ui_language);
        cc.egui_ctx
            .send_viewport_cmd(egui::ViewportCommand::Title(t.window_title().to_string()));

        Self {
            paths,
            hardware: placeholder_hardware,
            ui_language: settings.ui_language,
            resource_profile: settings.resource_profile,
            model,
            language,
            output_config,
            diarization_enabled: settings.diarization_enabled,
            resume_checkpoints: settings.resume_checkpoints,
            confidential_mode: settings.confidential_mode,
            preset_store,
            preset_editor,
            deps_report: placeholder_deps,
            show_deps_window: false,
            downloading: false,
            download_progress: None,
            last_download_error: None,
            download_rx: None,
            download_cancel: None,
            queue: Vec::new(),
            running_batch: false,
            current_progress: None,
            selected_report: None,
            pipeline_rx: None,
            pipeline_cancel: None,
            startup_rx: Some(startup_rx),
            did_initial_maximize: false,
            update_status: UpdateStatus::Idle,
            update_rx: None,
            app_icon_tex,
            camara_logo_tex,
        }
    }

    fn save_settings(&self) {
        set_confidential_logging(self.confidential_mode);
        let settings = AppSettings {
            ui_language: self.ui_language,
            resource_profile: self.resource_profile,
            model: self.model,
            transcription_language: self.language,
            diarization_enabled: self.diarization_enabled,
            resume_checkpoints: self.resume_checkpoints,
            confidential_mode: self.confidential_mode,
            mark_legislative_phases: self.output_config.mark_legislative_phases,
            normalize_itapeva_toponyms: self.output_config.normalize_itapeva_toponyms,
            selected_preset_id: self.preset_editor.selected_preset_id.clone(),
            output_dir: self.output_config.output_dir.clone(),
        };
        let _ = settings.save_atomic(&self.paths.settings_file());
    }

    fn zeroize_cached_reports(&mut self) {
        for entry in &mut self.queue {
            if let QueueItemState::Completed(rep) = &mut entry.state {
                zeroize_report(rep);
            }
        }
        if let Some(rep) = self.selected_report.as_mut() {
            zeroize_report(rep);
        }
        self.selected_report = None;
    }

    fn refresh_dependencies(&mut self) {
        self.hardware.recompute_backend(self.model);
        self.deps_report = check_dependencies(
            &self.paths,
            &self.hardware.recommended_backend,
            self.model,
            self.diarization_enabled,
        );
    }

    fn refresh_resumable_badges(&mut self) {
        for entry in &mut self.queue {
            if matches!(
                entry.state,
                QueueItemState::Pending | QueueItemState::Resumable { .. }
            ) {
                entry.state = match inspect_resumable_checkpoint(
                    &self.paths,
                    &entry.path,
                    self.model,
                    self.language,
                ) {
                    Some((done, total)) => QueueItemState::Resumable { done, total },
                    None => QueueItemState::Pending,
                };
            }
        }
    }

    fn add_files(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            if !is_supported_media(&path) || self.queue.iter().any(|e| e.path == path) {
                continue;
            }
            let size_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let state = match inspect_resumable_checkpoint(
                &self.paths,
                &path,
                self.model,
                self.language,
            ) {
                Some((done, total)) => QueueItemState::Resumable { done, total },
                None => QueueItemState::Pending,
            };
            self.queue.push(QueueEntry {
                path,
                size_bytes,
                state,
            });
        }
    }

    fn start_download(&mut self) {
        if self.downloading {
            return;
        }
        let missing = self.deps_report.missing_items();
        if missing.is_empty() {
            return;
        }
        let (tx, rx) = unbounded();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);
        let paths = self.paths.clone();

        self.downloading = true;
        self.last_download_error = None;
        self.download_progress = None;
        self.download_rx = Some(rx);
        self.download_cancel = Some(cancel);

        thread::spawn(move || {
            let res = download_missing_dependencies(&paths, &missing, &cancel_worker, |p| {
                let _ = tx.send(DownloadEvent::Progress(p));
            })
            .map_err(|e| e.to_string());
            let _ = tx.send(DownloadEvent::Finished(res));
        });
    }

    fn poll_download_events(&mut self) {
        let mut finished = false;
        if let Some(rx) = &self.download_rx {
            while let Ok(evt) = rx.try_recv() {
                match evt {
                    DownloadEvent::Progress(p) => self.download_progress = Some(p),
                    DownloadEvent::Finished(res) => {
                        finished = true;
                        if let Err(err) = res {
                            self.last_download_error = Some(err);
                        }
                    }
                }
            }
        }
        if finished {
            self.downloading = false;
            self.download_rx = None;
            self.download_cancel = None;
            self.download_progress = None;
            self.refresh_dependencies();
        }
    }

    fn start_batch(&mut self) {
        if self.running_batch || !self.deps_report.all_ready() {
            return;
        }
        let files: Vec<PathBuf> = self
            .queue
            .iter()
            .filter(|e| !matches!(e.state, QueueItemState::Completed(_)))
            .map(|e| e.path.clone())
            .collect();
        if files.is_empty() {
            return;
        }

        let (tx, rx) = unbounded();
        let cancel = Arc::new(AtomicBool::new(false));
        let config = BatchConfig {
            paths: self.paths.clone(),
            files,
            backend: self.hardware.recommended_backend.clone(),
            resource_profile: self.resource_profile,
            physical_cores: self.hardware.physical_cores,
            model: self.model,
            language: self.language,
            glossary_prompt: self.preset_editor.prompt_text.clone(),
            diarization_enabled: self.diarization_enabled,
            resume_checkpoints: self.resume_checkpoints,
            confidential_mode: self.confidential_mode,
            output_config: self.output_config.normalized(),
        };

        self.running_batch = true;
        if self.confidential_mode {
            if let Some(rep) = self.selected_report.as_mut() {
                zeroize_report(rep);
            }
        }
        self.selected_report = None;
        self.current_progress = None;
        self.pipeline_rx = Some(rx);
        self.pipeline_cancel = Some(Arc::clone(&cancel));

        thread::spawn(move || run_batch(config, cancel, tx));
    }

    fn poll_pipeline_events(&mut self) {
        let mut finished = false;
        if let Some(rx) = &self.pipeline_rx {
            while let Ok(evt) = rx.try_recv() {
                match evt {
                    PipelineEvent::JobStarted { file_path } => {
                        if let Some(entry) = self.queue.iter_mut().find(|e| e.path == file_path) {
                            entry.state = QueueItemState::Processing;
                        }
                    }
                    PipelineEvent::Progress(p) => self.current_progress = Some(p),
                    PipelineEvent::JobCompleted { file_path, report } => {
                        if report.export_fallback_notice.is_some() {
                            self.output_config.output_dir = Some(self.paths.fallback_exports_dir());
                            self.save_settings();
                        }
                        if let Some(entry) = self.queue.iter_mut().find(|e| e.path == file_path) {
                            entry.state = QueueItemState::Completed(Box::new(report.clone()));
                        }
                        self.selected_report = Some(report);
                    }
                    PipelineEvent::JobFailed { file_path, error } => {
                        if let Some(entry) = self.queue.iter_mut().find(|e| e.path == file_path) {
                            entry.state = QueueItemState::Failed(error);
                        }
                    }
                    PipelineEvent::JobCanceled { file_path } => {
                        if let Some(entry) = self.queue.iter_mut().find(|e| e.path == file_path) {
                            entry.state = QueueItemState::Canceled;
                        }
                    }
                    PipelineEvent::BatchFinished => finished = true,
                }
            }
        }
        if finished {
            self.running_batch = false;
            self.pipeline_rx = None;
            self.pipeline_cancel = None;
            self.refresh_resumable_badges();
        }
    }

    fn handle_header_action(&mut self, ctx: &egui::Context, action: HeaderAction) {
        match action {
            HeaderAction::None => {}
            HeaderAction::UiLanguageChanged(lang) => {
                self.ui_language = lang;
                let t = UiText::new(lang);
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(t.window_title().to_string()));
                self.save_settings();
            }
            HeaderAction::ProfileChanged(p) => {
                self.resource_profile = p;
                self.save_settings();
            }
            HeaderAction::ToggleDepsWindow => self.show_deps_window = !self.show_deps_window,
            HeaderAction::StartDownload => self.start_download(),
            HeaderAction::CancelDownload => {
                if let Some(cancel) = &self.download_cancel {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            HeaderAction::RefreshDeps => self.refresh_dependencies(),
            HeaderAction::ReinstallWhisperEngine => {
                if !self.downloading && !self.running_batch {
                    let _ = remove_whisper_engine_files(&self.paths);
                    self.refresh_dependencies();
                    self.start_download();
                }
            }
        }
    }

    fn start_update_check(&mut self) {
        if matches!(self.update_status, UpdateStatus::Checking) {
            return;
        }
        let (tx, rx) = unbounded();
        let log_root = self.paths.root_dir.clone();
        self.update_status = UpdateStatus::Checking;
        self.update_rx = Some(rx);
        thread::spawn(move || {
            let res = check_sonora_update(&log_root, env!("CARGO_PKG_VERSION"));
            let _ = tx.send(res);
        });
    }

    fn poll_update_events(&mut self) {
        let Some(rx) = &self.update_rx else {
            return;
        };
        if let Ok(res) = rx.try_recv() {
            self.update_status = match res {
                Ok(UpdateCheckResult::UpToDate { latest_version }) => {
                    UpdateStatus::UpToDate(latest_version)
                }
                Ok(UpdateCheckResult::UpdateAvailable {
                    latest_version,
                    release_url,
                }) => UpdateStatus::Available {
                    version: latest_version,
                    url: release_url,
                },
                Err(err) => UpdateStatus::Error(err),
            };
            self.update_rx = None;
        }
    }

    fn handle_footer_action(&mut self, ctx: &egui::Context, action: FooterAction) {
        match action {
            FooterAction::None => {}
            FooterAction::CheckUpdates => self.start_update_check(),
            FooterAction::OpenUpdateUrl(url) => {
                ctx.open_url(egui::OpenUrl::new_tab(url));
            }
            FooterAction::DismissUpdate => self.update_status = UpdateStatus::Idle,
        }
    }

    fn handle_queue_action(&mut self, action: QueueAction) {
        let t = UiText::new(self.ui_language);
        match action {
            QueueAction::None => {}
            QueueAction::PickFiles => {
                if let Some(files) = rfd::FileDialog::new()
                    .add_filter(t.file_dialog_media_filter(), SUPPORTED_EXTS)
                    .pick_files()
                {
                    self.add_files(files);
                }
            }
            QueueAction::PickOutputDir => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.output_config.output_dir = Some(dir);
                    self.save_settings();
                }
            }
            QueueAction::ClearOutputDir => {
                self.output_config.output_dir = None;
                self.save_settings();
            }
            QueueAction::ClearFinished => {
                if self.confidential_mode {
                    self.zeroize_cached_reports();
                }
                self.queue
                    .retain(|e| !matches!(e.state, QueueItemState::Completed(_)));
            }
            QueueAction::MoveUp(i) if i > 0 => self.queue.swap(i, i - 1),
            QueueAction::MoveDown(i) if i + 1 < self.queue.len() => self.queue.swap(i, i + 1),
            QueueAction::Remove(i) if i < self.queue.len() => {
                self.queue.remove(i);
            }
            QueueAction::SelectReport(i) => {
                if let Some(QueueItemState::Completed(rep)) = self.queue.get(i).map(|e| &e.state) {
                    self.selected_report = Some(rep.as_ref().clone());
                }
            }
            _ => {}
        }
    }

    fn handle_config_action(&mut self, action: ConfigAction) {
        let t = UiText::new(self.ui_language);
        match action {
            ConfigAction::None => {}
            ConfigAction::SettingChanged => self.save_settings(),
            ConfigAction::ModelChanged | ConfigAction::DiarizationToggled => {
                self.refresh_dependencies();
                self.refresh_resumable_badges();
                self.save_settings();
            }
            ConfigAction::PresetSelected(id) => {
                if let Some(p) = self.preset_store.find(&id).cloned() {
                    self.preset_editor.selected_preset_id = Some(p.id);
                    self.preset_editor.name = p.name;
                    self.preset_editor.description = p.description;
                    self.preset_editor.prompt_text = p.prompt_text;
                    self.language = p.default_language;
                    self.preset_editor.feedback = None;
                    self.save_settings();
                }
            }
            ConfigAction::NewPreset => {
                self.preset_editor.selected_preset_id = None;
                self.preset_editor.name.clear();
                self.preset_editor.description.clear();
                self.preset_editor.prompt_text.clear();
                self.preset_editor.feedback = None;
            }
            ConfigAction::SavePreset => {
                let res = self.preset_store.upsert(
                    self.preset_editor.selected_preset_id.clone(),
                    self.preset_editor.name.clone(),
                    self.preset_editor.description.clone(),
                    self.preset_editor.prompt_text.clone(),
                    self.language,
                );
                match res {
                    Ok(saved) => {
                        self.preset_editor.selected_preset_id = Some(saved.id);
                        let _ = self.preset_store.save(&self.paths.presets_file());
                        self.save_settings();
                        self.preset_editor.feedback =
                            Some((t.feedback_preset_saved().to_string(), ACCENT_EMERALD));
                    }
                    Err(e) => {
                        self.preset_editor.feedback = Some((e.to_string(), ACCENT_RED));
                    }
                }
            }
            ConfigAction::DuplicatePreset => {
                if let Some(id) = self.preset_editor.selected_preset_id.clone() {
                    if let Ok(copy) = self.preset_store.duplicate(&id) {
                        self.preset_editor.selected_preset_id = Some(copy.id);
                        self.preset_editor.name = copy.name;
                        let _ = self.preset_store.save(&self.paths.presets_file());
                        self.save_settings();
                        self.preset_editor.feedback =
                            Some((t.feedback_preset_duplicated().to_string(), ACCENT_EMERALD));
                    }
                }
            }
            ConfigAction::DeletePreset => {
                if let Some(id) = self.preset_editor.selected_preset_id.take() {
                    let _ = self.preset_store.remove(&id);
                    let _ = self.preset_store.save(&self.paths.presets_file());
                    self.preset_editor.name.clear();
                    self.preset_editor.description.clear();
                    self.preset_editor.prompt_text.clear();
                    self.save_settings();
                    self.preset_editor.feedback =
                        Some((t.feedback_preset_removed().to_string(), ACCENT_EMERALD));
                }
            }
            ConfigAction::RestoreDefaults => {
                let added = self.preset_store.merge_missing_defaults();
                if added > 0 {
                    let _ = self.preset_store.save(&self.paths.presets_file());
                }
                self.preset_editor.feedback =
                    Some((t.feedback_defaults_restored(added), ACCENT_EMERALD));
            }
        }
    }

    fn handle_execution_action(&mut self, ctx: &egui::Context, action: ExecutionAction) {
        let t = UiText::new(self.ui_language);
        match action {
            ExecutionAction::None => {}
            ExecutionAction::StartBatch => self.start_batch(),
            ExecutionAction::CancelBatch => {
                if let Some(cancel) = &self.pipeline_cancel {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            ExecutionAction::OpenFolder(dir) => open_in_file_manager(&dir),
            ExecutionAction::CopyReport => {
                if !self.confidential_mode {
                    if let Some(rep) = &self.selected_report {
                        ctx.copy_text(rep.to_plain_text());
                    }
                }
            }
            ExecutionAction::SaveReportTxt => {
                if let Some(rep) = &self.selected_report {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("relatorio_transcricao.txt")
                        .add_filter(t.file_dialog_text_filter(), &["txt"])
                        .save_file()
                    {
                        let _ = rep.save_text(&path);
                    }
                }
            }
            ExecutionAction::SaveReportJson => {
                if let Some(rep) = &self.selected_report {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("relatorio_transcricao.json")
                        .add_filter("JSON", &["json"])
                        .save_file()
                    {
                        let _ = rep.save_json(&path);
                    }
                }
            }
        }
    }
}

impl eframe::App for SonoraApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.did_initial_maximize {
            self.did_initial_maximize = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        let t = UiText::new(self.ui_language);

        if let Some(rx) = &self.startup_rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.hardware = res.hardware;
                    self.deps_report = res.deps_report;
                    self.startup_rx = None;
                }
                Err(crossbeam_channel::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(60));
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new().fill(BG_ROOT).inner_margin(egui::Margin::same(16)))
                        .show(ctx, |ui| {
                            render_startup_loader(
                                ui,
                                &t,
                                self.app_icon_tex.as_ref(),
                                self.camara_logo_tex.as_ref(),
                            );
                        });
                    return;
                }
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    self.startup_rx = None;
                    self.refresh_dependencies();
                }
            }
        }

        self.poll_download_events();
        self.poll_pipeline_events();
        self.poll_update_events();

        if self.running_batch
            || self.downloading
            || matches!(self.update_status, UpdateStatus::Checking)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() && !self.running_batch {
            self.add_files(dropped);
        }

        // 1. Barra superior acoplada (ações globais e telemetria de hardware).
        let top_action = egui::TopBottomPanel::top("top_bar")
            .frame(docked_panel_frame(egui::Margin::symmetric(10, 5)))
            .show(ctx, |ui| {
                render_top_bar(ui, &t, &self.hardware, self.resource_profile)
            })
            .inner;
        self.handle_header_action(ctx, top_action);

        // 2. Barra de status compacta.
        let footer_action = egui::TopBottomPanel::bottom("status_bar")
            .frame(docked_panel_frame(egui::Margin::symmetric(10, 3)))
            .show(ctx, |ui| {
                render_branding_footer(
                    ui,
                    &t,
                    self.camara_logo_tex.as_ref(),
                    &self.update_status,
                )
            })
            .inner;
        self.handle_footer_action(ctx, footer_action);

        // 3. Barra lateral esquerda redimensionável (configuração, formatos, opções e glossário).
        egui::SidePanel::left("config_sidebar")
            .resizable(true)
            .default_width(360.0)
            .width_range(300.0..=520.0)
            .frame(docked_panel_frame(egui::Margin::same(10)))
            .show(ctx, |ui| {
                let config_action = render_config_panel(
                    ui,
                    &t,
                    &mut self.language,
                    &mut self.model,
                    &mut self.output_config,
                    &mut self.diarization_enabled,
                    &mut self.resume_checkpoints,
                    &mut self.confidential_mode,
                    &self.preset_store,
                    &mut self.preset_editor,
                    self.running_batch,
                );
                self.handle_config_action(config_action);
            });

        // 4. Área principal de trabalho (banners contextuais + fila + execução/progresso + relatório).
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG_ROOT)
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("work_area_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let dep_action = render_dependency_banner(
                            ui,
                            &t,
                            &self.deps_report,
                            self.downloading,
                            self.download_progress.as_ref(),
                            self.last_download_error.as_deref(),
                        );
                        if !matches!(dep_action, HeaderAction::None) {
                            self.handle_header_action(ctx, dep_action);
                            ui.add_space(6.0);
                        } else if !self.deps_report.all_ready()
                            || self.downloading
                            || self.last_download_error.is_some()
                        {
                            ui.add_space(6.0);
                        }

                        if matches!(self.update_status, UpdateStatus::Available { .. }) {
                            let update_action = render_update_banner(ui, &t, &self.update_status);
                            self.handle_footer_action(ctx, update_action);
                            ui.add_space(6.0);
                        }

                        let avail_h = ui.available_height();
                        let reserved_below = if self.selected_report.is_some() {
                            330.0
                        } else if self.current_progress.is_some() {
                            165.0
                        } else {
                            90.0
                        };
                        let max_queue_h = (avail_h - reserved_below).clamp(110.0, 380.0);

                        let queue_action = render_queue_panel(
                            ui,
                            &t,
                            &self.queue,
                            self.output_config.output_dir.as_deref(),
                            self.running_batch,
                            max_queue_h,
                        );
                        self.handle_queue_action(queue_action);

                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(8.0);

                        let can_start = self.deps_report.all_ready()
                            && self
                                .queue
                                .iter()
                                .any(|e| !matches!(e.state, QueueItemState::Completed(_)));
                        let exec_action = render_execution_and_report(
                            ui,
                            &t,
                            self.running_batch,
                            can_start,
                            self.confidential_mode,
                            self.current_progress.as_ref(),
                            self.selected_report.as_ref(),
                        );
                        self.handle_execution_action(ctx, exec_action);
                    });
            });

        if self.show_deps_window {
            let mut open = self.show_deps_window;
            let action = render_dependencies_window(
                ctx,
                &t,
                &mut open,
                &self.paths,
                &self.deps_report,
                self.downloading,
                self.running_batch,
            );
            self.show_deps_window = open;
            if let Some(a) = action {
                self.handle_header_action(ctx, a);
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.confidential_mode {
            self.zeroize_cached_reports();
        }
    }
}

fn is_supported_media(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .map(|ext| SUPPORTED_EXTS.iter().any(|s| s.eq_ignore_ascii_case(ext)))
        .unwrap_or(false)
}

fn open_in_file_manager(dir: &Path) {
    if !dir.is_dir() {
        return;
    }
    let safe_dir = crate::core::security::safe_cli_path(dir);
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer").arg(&safe_dir).spawn();
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(&safe_dir).spawn();
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(&safe_dir).spawn();
}

const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/sonora.png");
const CAMARA_LOGO_PNG: &[u8] = include_bytes!("../../assets/logo_camara.png");

fn decode_png_rgba(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba {
        return None;
    }
    Some((buf[..info.buffer_size()].to_vec(), info.width, info.height))
}

fn load_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Option<egui::TextureHandle> {
    let (rgba, width, height) = decode_png_rgba(bytes)?;
    let image = egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
    Some(ctx.load_texture(name, image, egui::TextureOptions::LINEAR))
}

/// Decodifica o ícone oficial embutido (`assets/sonora.png`) em RGBA para a janela do SO.
pub fn load_app_icon() -> Option<egui::IconData> {
    let (rgba, width, height) = decode_png_rgba(APP_ICON_PNG)?;
    Some(egui::IconData {
        rgba,
        width,
        height,
    })
}

pub fn run() -> eframe::Result<()> {
    let paths = AppPaths::discover();
    let settings = AppSettings::load_or_default(&paths.settings_file());
    let t = UiText::new(settings.ui_language);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(t.window_title())
        .with_inner_size([1100.0, 660.0])
        .with_min_inner_size([760.0, 580.0]);
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Sonora",
        options,
        Box::new(|cc| Ok(Box::new(SonoraApp::new(cc)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_icon_loads_valid_rgba_dimensions() {
        let icon = load_app_icon().expect("ícone oficial assets/sonora.png deve decodificar");
        assert_eq!(icon.width, 256);
        assert_eq!(icon.height, 256);
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }

    #[test]
    fn camara_logo_loads_valid_rgba_dimensions() {
        let (rgba, width, height) =
            decode_png_rgba(CAMARA_LOGO_PNG).expect("logo assets/logo_camara.png deve decodificar");
        assert_eq!(width, 532);
        assert_eq!(height, 200);
        assert_eq!(rgba.len(), 532 * 200 * 4);
    }
}
