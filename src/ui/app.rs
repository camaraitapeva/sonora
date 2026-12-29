use crate::core::dependencies::{
    check_dependencies, download_missing_dependencies, AppPaths, DependencyStatusReport,
    DownloadProgress,
};
use crate::core::hardware::HardwareInfo;
use crate::core::pipeline::{inspect_resumable_checkpoint, run_batch, BatchConfig, PipelineEvent};
use crate::core::presets::PresetStore;
use crate::core::report::TranscriptionReport;
use crate::core::types::{JobProgress, Language, OutputConfig, ResourceProfile, WhisperModel};
use crate::ui::panels::{
    render_config_panel, render_dependencies_window, render_execution_and_report,
    render_header_and_banner, render_queue_panel, ConfigAction, ExecutionAction, HeaderAction,
    PresetEditorState, QueueAction, QueueEntry, QueueItemState,
};
use crate::ui::theme::{apply_sonora_theme, ACCENT_EMERALD, ACCENT_RED};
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

pub struct SonoraApp {
    paths: AppPaths,
    hardware: HardwareInfo,
    resource_profile: ResourceProfile,
    model: WhisperModel,
    language: Language,
    output_config: OutputConfig,
    diarization_enabled: bool,
    resume_checkpoints: bool,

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
}

impl SonoraApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_sonora_theme(&cc.egui_ctx);

        let paths = AppPaths::discover();
        let _ = paths.ensure_dirs();
        let model = WhisperModel::default();
        let language = Language::default();
        let hardware = HardwareInfo::detect(model);
        let preset_store =
            PresetStore::load_or_create(&paths.presets_file()).unwrap_or_else(|_| PresetStore::with_defaults());

        let first_preset = preset_store.presets.first().cloned();
        let preset_editor = PresetEditorState {
            selected_preset_id: first_preset.as_ref().map(|p| p.id.clone()),
            name: first_preset
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_default(),
            description: first_preset
                .as_ref()
                .map(|p| p.description.clone())
                .unwrap_or_default(),
            prompt_text: first_preset
                .as_ref()
                .map(|p| p.prompt_text.clone())
                .unwrap_or_default(),
            feedback: None,
        };

        let deps_report = check_dependencies(&paths, &hardware.recommended_backend, model, false);

        Self {
            paths,
            hardware,
            resource_profile: ResourceProfile::default(),
            model,
            language,
            output_config: OutputConfig::default(),
            diarization_enabled: false,
            resume_checkpoints: true,
            preset_store,
            preset_editor,
            deps_report,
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
        }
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
            if matches!(entry.state, QueueItemState::Pending | QueueItemState::Resumable { .. }) {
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
            output_config: self.output_config.normalized(),
        };

        self.running_batch = true;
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
                        if let Some(entry) = self.queue.iter_mut().find(|e| e.path == file_path) {
                            entry.state = QueueItemState::Completed(report.clone());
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

    fn handle_header_action(&mut self, action: HeaderAction) {
        match action {
            HeaderAction::None => {}
            HeaderAction::ProfileChanged(p) => self.resource_profile = p,
            HeaderAction::ToggleDepsWindow => self.show_deps_window = !self.show_deps_window,
            HeaderAction::StartDownload => self.start_download(),
            HeaderAction::CancelDownload => {
                if let Some(cancel) = &self.download_cancel {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            HeaderAction::RefreshDeps => self.refresh_dependencies(),
        }
    }

    fn handle_queue_action(&mut self, action: QueueAction) {
        match action {
            QueueAction::None => {}
            QueueAction::PickFiles => {
                if let Some(files) = rfd::FileDialog::new()
                    .add_filter("Vídeo e Áudio", SUPPORTED_EXTS)
                    .pick_files()
                {
                    self.add_files(files);
                }
            }
            QueueAction::PickOutputDir => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.output_config.output_dir = Some(dir);
                }
            }
            QueueAction::ClearOutputDir => self.output_config.output_dir = None,
            QueueAction::ClearFinished => {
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
                    self.selected_report = Some(rep.clone());
                }
            }
            _ => {}
        }
    }

    fn handle_config_action(&mut self, action: ConfigAction) {
        match action {
            ConfigAction::None => {}
            ConfigAction::ModelChanged | ConfigAction::DiarizationToggled => {
                self.refresh_dependencies();
                self.refresh_resumable_badges();
            }
            ConfigAction::PresetSelected(id) => {
                if let Some(p) = self.preset_store.find(&id).cloned() {
                    self.preset_editor.selected_preset_id = Some(p.id);
                    self.preset_editor.name = p.name;
                    self.preset_editor.description = p.description;
                    self.preset_editor.prompt_text = p.prompt_text;
                    self.language = p.default_language;
                    self.preset_editor.feedback = None;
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
                        self.preset_editor.feedback =
                            Some(("Preset salvo com sucesso.".to_string(), ACCENT_EMERALD));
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
                        self.preset_editor.feedback =
                            Some(("Preset duplicado.".to_string(), ACCENT_EMERALD));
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
                    self.preset_editor.feedback =
                        Some(("Preset removido.".to_string(), ACCENT_EMERALD));
                }
            }
        }
    }

    fn handle_execution_action(&mut self, ctx: &egui::Context, action: ExecutionAction) {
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
                if let Some(rep) = &self.selected_report {
                    ctx.copy_text(rep.to_plain_text());
                }
            }
            ExecutionAction::SaveReportTxt => {
                if let Some(rep) = &self.selected_report {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("relatorio_transcricao.txt")
                        .add_filter("Texto", &["txt"])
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
        self.poll_download_events();
        self.poll_pipeline_events();

        if self.running_batch || self.downloading {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }

        // Suporte nativo a Drag-and-Drop de vídeos e áudios.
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

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let header_action = render_header_and_banner(
                    ui,
                    &self.hardware,
                    self.resource_profile,
                    &self.deps_report,
                    self.downloading,
                    self.download_progress.as_ref(),
                    self.last_download_error.as_deref(),
                );
                self.handle_header_action(header_action);
                ui.add_space(8.0);

                let queue_action = render_queue_panel(
                    ui,
                    &self.queue,
                    self.output_config.output_dir.as_deref(),
                    self.running_batch,
                );
                self.handle_queue_action(queue_action);
                ui.add_space(8.0);

                let config_action = render_config_panel(
                    ui,
                    &mut self.language,
                    &mut self.model,
                    &mut self.output_config,
                    &mut self.diarization_enabled,
                    &mut self.resume_checkpoints,
                    &self.preset_store,
                    &mut self.preset_editor,
                    self.running_batch,
                );
                self.handle_config_action(config_action);
                ui.add_space(8.0);

                let can_start = self.deps_report.all_ready()
                    && self
                        .queue
                        .iter()
                        .any(|e| !matches!(e.state, QueueItemState::Completed(_)));
                let exec_action = render_execution_and_report(
                    ui,
                    self.running_batch,
                    can_start,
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
                &mut open,
                &self.paths,
                &self.deps_report,
                self.downloading,
            );
            self.show_deps_window = open;
            if let Some(a) = action {
                self.handle_header_action(a);
            }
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
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer").arg(dir).spawn();
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(dir).spawn();
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(dir).spawn();
}

pub fn run() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Sonora — Transcrição de Reuniões e Sessões")
            .with_inner_size([1060.0, 780.0])
            .with_min_inner_size([780.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Sonora",
        options,
        Box::new(|cc| Ok(Box::new(SonoraApp::new(cc)))),
    )
}
