use crate::core::settings::UiLanguage;
use crate::core::types::{
    ComputeBackend, Language, OutputFormat, PipelineStage, ResourceProfile, WhisperModel,
};

/// Textos traduzidos da interface gráfica do Sonora (PT-BR e EN-US).
pub struct UiText {
    pub lang: UiLanguage,
}

impl UiText {
    pub const fn new(lang: UiLanguage) -> Self {
        Self { lang }
    }

    pub const fn pick(&self, pt: &'static str, en: &'static str) -> &'static str {
        match self.lang {
            UiLanguage::PtBr => pt,
            UiLanguage::EnUs => en,
        }
    }

    // Header
    pub fn window_title(&self) -> &'static str {
        self.pick(
            concat!(
                "Sonora v",
                env!("CARGO_PKG_VERSION"),
                " - Transcrição de Reuniões e Sessões"
            ),
            concat!(
                "Sonora v",
                env!("CARGO_PKG_VERSION"),
                " - Meeting & Session Transcription"
            ),
        )
    }

    pub fn app_subtitle(&self) -> &'static str {
        self.pick(
            "Transcrição local de reuniões de comissão e sessões ordinárias",
            "Local transcription for committee meetings and ordinary sessions",
        )
    }

    pub fn resources_label(&self) -> &'static str {
        self.pick("Recursos:", "Resources:")
    }

    pub fn ui_lang_label(&self) -> &'static str {
        self.pick("Idioma:", "UI:")
    }

    pub fn libs_and_models_btn(&self) -> &'static str {
        self.pick("Bibliotecas & Modelos", "Libraries & Models")
    }

    pub fn cpu_backend_label(&self) -> &'static str {
        self.pick(
            "CPU (sem GPU aceleradora ativa)",
            "CPU (no active accelerator GPU)",
        )
    }

    pub fn backend_label(&self, backend: &ComputeBackend) -> String {
        match backend {
            ComputeBackend::Cuda {
                device_name,
                vram_mb,
                cuda_version,
            } => match cuda_version {
                Some((maj, min)) => {
                    format!("GPU CUDA {}.{}: {} ({} MB VRAM)", maj, min, device_name, vram_mb)
                }
                None => format!("GPU CUDA: {} ({} MB VRAM)", device_name, vram_mb),
            },
            ComputeBackend::Vulkan { device_name } => format!("GPU Vulkan: {}", device_name),
            ComputeBackend::Cpu => self.cpu_backend_label().to_string(),
        }
    }

    pub fn resource_profile_label(&self, profile: ResourceProfile) -> &'static str {
        match profile {
            ResourceProfile::Light => self.pick("Leve (~35%)", "Light (~35%)"),
            ResourceProfile::Balanced => self.pick("Equilibrado (~60%)", "Balanced (~60%)"),
            ResourceProfile::Maximum => self.pick("Máximo (~85%)", "Maximum (~85%)"),
        }
    }

    // Download banner
    pub fn downloading_title(&self) -> &'static str {
        self.pick(
            "Baixando bibliotecas auxiliares automaticamente...",
            "Downloading helper libraries automatically...",
        )
    }

    pub fn cancel_download_btn(&self) -> &'static str {
        self.pick("Cancelar download", "Cancel download")
    }

    pub fn missing_deps_title(&self) -> &'static str {
        self.pick(
            "Dependências auxiliares ausentes - download automático necessário:",
            "Missing helper dependencies - automatic download required:",
        )
    }

    pub fn last_error_prefix(&self) -> &'static str {
        self.pick("Último erro:", "Last error:")
    }

    pub fn download_now_btn(&self) -> &'static str {
        self.pick("Baixar automaticamente agora", "Download automatically now")
    }

    pub fn recheck_btn(&self) -> &'static str {
        self.pick("Verificar novamente", "Check again")
    }

    // Dependencies window
    pub fn deps_window_title(&self) -> &'static str {
        self.pick(
            "Bibliotecas Auxiliares e Modelos",
            "Helper Libraries & Models",
        )
    }

    pub fn data_folder_label(&self) -> &'static str {
        self.pick("Pasta de dados:", "Data folder:")
    }

    pub fn status_ok(&self) -> &'static str {
        "OK"
    }

    pub fn status_missing(&self) -> &'static str {
        self.pick("AUSENTE", "MISSING")
    }

    pub fn download_missing_btn(&self) -> &'static str {
        self.pick("Baixar itens ausentes", "Download missing items")
    }

    // Queue panel
    pub fn queue_title(&self) -> &'static str {
        self.pick("Arquivos e Fila", "Files & Queue")
    }

    pub fn add_files_btn(&self) -> &'static str {
        self.pick("Adicionar arquivos...", "Add files...")
    }

    pub fn output_dir_btn(&self) -> &'static str {
        self.pick("Pasta de saída...", "Output folder...")
    }

    pub fn use_source_dir_btn(&self) -> &'static str {
        self.pick("Usar pasta do arquivo", "Use source file folder")
    }

    pub fn clear_finished_btn(&self) -> &'static str {
        self.pick("Limpar concluídos", "Clear completed")
    }

    pub fn output_same_folder(&self) -> &'static str {
        self.pick(
            "Saída: mesma pasta de cada arquivo selecionado",
            "Output: same folder as each selected file",
        )
    }

    pub fn output_custom_prefix(&self) -> &'static str {
        self.pick("Saída:", "Output:")
    }

    pub fn drop_hint(&self) -> &'static str {
        self.pick(
            "Arraste vídeos ou áudios aqui (MP4, MKV, MOV, WEBM, MP3, WAV, M4A, OGG, FLAC)\nou clique em \"Adicionar arquivos...\"",
            "Drag and drop video or audio files here (MP4, MKV, MOV, WEBM, MP3, WAV, M4A, OGG, FLAC)\nor click \"Add files...\"",
        )
    }

    pub fn state_pending(&self) -> &'static str {
        self.pick("Aguardando", "Pending")
    }

    pub fn state_resumable(&self, done: usize, total: usize) -> String {
        match self.lang {
            UiLanguage::PtBr => format!("Retomável {}/{}", done, total),
            UiLanguage::EnUs => format!("Resumable {}/{}", done, total),
        }
    }

    pub fn state_processing(&self) -> &'static str {
        self.pick("Processando", "Processing")
    }

    pub fn state_completed(&self) -> &'static str {
        self.pick("Concluído", "Completed")
    }

    pub fn state_failed(&self) -> &'static str {
        self.pick("Erro", "Error")
    }

    pub fn state_canceled(&self) -> &'static str {
        self.pick("Cancelado", "Canceled")
    }

    pub fn view_report_btn(&self) -> &'static str {
        self.pick("Ver relatório", "View report")
    }

    // Config panel
    pub fn config_title(&self) -> &'static str {
        self.pick("Configurações da Transcrição", "Transcription Settings")
    }

    pub fn transcription_language_label(&self) -> &'static str {
        self.pick("Idioma do áudio:", "Audio language:")
    }

    pub fn language_label(&self, language: Language) -> &'static str {
        match language {
            Language::PtBr => self.pick("Português (pt-BR)", "Portuguese (pt-BR)"),
            Language::Auto => self.pick("Detectar automaticamente", "Auto-detect"),
            Language::En => self.pick("Inglês (en)", "English (en)"),
            Language::Es => self.pick("Espanhol (es)", "Spanish (es)"),
            Language::Fr => self.pick("Francês (fr)", "French (fr)"),
            Language::De => self.pick("Alemão (de)", "German (de)"),
            Language::It => self.pick("Italiano (it)", "Italian (it)"),
        }
    }

    pub fn model_label(&self) -> &'static str {
        self.pick("Modelo Whisper (.bin):", "Whisper model (.bin):")
    }

    pub fn whisper_model_label(&self, model: WhisperModel) -> &'static str {
        match model {
            WhisperModel::LargeV3Turbo => self.pick(
                "Large v3 Turbo (~1.6 GB - Recomendado)",
                "Large v3 Turbo (~1.6 GB - Recommended)",
            ),
            WhisperModel::LargeV3 => self.pick(
                "Large v3 (~3.1 GB - Precisão máxima)",
                "Large v3 (~3.1 GB - Maximum accuracy)",
            ),
            WhisperModel::Medium => {
                self.pick("Medium (~1.5 GB - Equilíbrio)", "Medium (~1.5 GB - Balanced)")
            }
            WhisperModel::Small => self.pick(
                "Small (~466 MB - Leve / CPU modesta)",
                "Small (~466 MB - Light / modest CPU)",
            ),
        }
    }

    pub fn output_formats_label(&self) -> &'static str {
        self.pick("Formatos de saída:", "Output formats:")
    }

    pub fn format_label(&self, fmt: OutputFormat) -> &'static str {
        match fmt {
            OutputFormat::PlainTxt => self.pick("TXT corrido (padrão)", "Plain TXT (default)"),
            OutputFormat::TimestampedTxt => {
                self.pick("TXT com timestamps", "Timestamped TXT")
            }
            OutputFormat::Srt => self.pick("SRT (legendas)", "SRT (subtitles)"),
            OutputFormat::Vtt => self.pick("VTT (legendas web)", "VTT (web subtitles)"),
            OutputFormat::Markdown => "Markdown (.md)",
            OutputFormat::Docx => "Word (.docx)",
        }
    }

    pub fn opt_break_paragraphs(&self) -> &'static str {
        self.pick(
            "Quebrar parágrafos em pausas longas (>2.5s)",
            "Break paragraphs on long pauses (>2.5s)",
        )
    }

    pub fn opt_diarization(&self) -> &'static str {
        self.pick(
            "Identificar falantes (Locutor 1, Locutor 2... - ONNX)",
            "Identify speakers (Speaker 1, Speaker 2... - ONNX)",
        )
    }

    pub fn opt_resume_checkpoints(&self) -> &'static str {
        self.pick(
            "Retomar sessões interrompidas (checkpoint incremental)",
            "Resume interrupted sessions (incremental checkpoint)",
        )
    }

    pub fn opt_confidential_mode(&self) -> &'static str {
        self.pick(
            "Modo Sigiloso (sem checkpoint em disco - ideal para Sessões Secretas)",
            "Confidential Mode (no disk checkpoint - ideal for Closed Sessions)",
        )
    }

    pub fn opt_mark_phases(&self) -> &'static str {
        self.pick(
            "Marcar fases regimentais (Expediente, Tribuna do Povo, Ordem do Dia...)",
            "Mark legislative phases (Expediente, Tribuna do Povo, Ordem do Dia...)",
        )
    }

    pub fn opt_normalize_itapeva(&self) -> &'static str {
        self.pick(
            "Normalizar bairros e distritos de Itapeva (Vila Ophélia, Guarizinho, Ouroville...)",
            "Normalize Itapeva neighborhoods & districts (Vila Ophélia, Guarizinho, Ouroville...)",
        )
    }

    pub fn preset_label(&self) -> &'static str {
        self.pick("Preset de Glossário:", "Glossary Preset:")
    }

    pub fn preset_custom(&self) -> &'static str {
        self.pick("Personalizado / Novo", "Custom / New")
    }

    pub fn btn_new(&self) -> &'static str {
        self.pick("Novo", "New")
    }

    pub fn btn_save(&self) -> &'static str {
        self.pick("Salvar", "Save")
    }

    pub fn btn_duplicate(&self) -> &'static str {
        self.pick("Duplicar", "Duplicate")
    }

    pub fn btn_delete(&self) -> &'static str {
        self.pick("Excluir", "Delete")
    }

    pub fn btn_restore_defaults(&self) -> &'static str {
        self.pick("Restaurar padrões", "Restore defaults")
    }

    pub fn edit_glossary_header(&self) -> &'static str {
        self.pick(
            "Editar termos e nomes do glossário (melhora precisão)",
            "Edit glossary terms and names (improves accuracy)",
        )
    }

    pub fn field_name(&self) -> &'static str {
        self.pick("Nome:", "Name:")
    }

    pub fn field_description(&self) -> &'static str {
        self.pick("Descrição:", "Description:")
    }

    pub fn hint_preset_name(&self) -> &'static str {
        self.pick("Ex.: Sessão Ordinária 2026", "E.g.: Ordinary Session 2026")
    }

    pub fn hint_optional(&self) -> &'static str {
        self.pick("Opcional", "Optional")
    }

    pub fn hint_prompt(&self) -> &'static str {
        self.pick(
            "Liste nomes de parlamentares, órgãos, siglas e termos regimentais separados por vírgula...",
            "List councilor names, agencies, acronyms, and procedural terms separated by commas...",
        )
    }

    pub fn feedback_preset_saved(&self) -> &'static str {
        self.pick("Preset salvo com sucesso.", "Preset saved successfully.")
    }

    pub fn feedback_preset_duplicated(&self) -> &'static str {
        self.pick("Preset duplicado.", "Preset duplicated.")
    }

    pub fn feedback_preset_removed(&self) -> &'static str {
        self.pick("Preset removido.", "Preset removed.")
    }

    pub fn feedback_defaults_restored(&self, added: usize) -> String {
        match self.lang {
            UiLanguage::PtBr => {
                if added == 0 {
                    "Todos os presets padrão já estão presentes.".to_string()
                } else {
                    format!("{} preset(s) padrão restaurado(s).", added)
                }
            }
            UiLanguage::EnUs => {
                if added == 0 {
                    "All default presets are already present.".to_string()
                } else {
                    format!("{} default preset(s) restored.", added)
                }
            }
        }
    }

    // Execution & progress
    pub fn start_btn(&self) -> &'static str {
        self.pick("Iniciar Transcrição", "Start Transcription")
    }

    pub fn cancel_btn(&self) -> &'static str {
        self.pick("Cancelar", "Cancel")
    }

    pub fn start_disabled_hint(&self) -> &'static str {
        self.pick(
            "Adicione ao menos um arquivo e garanta as dependências prontas.",
            "Add at least one file and make sure dependencies are ready.",
        )
    }

    pub fn stage_label(&self, stage: &PipelineStage) -> String {
        match stage {
            PipelineStage::Inspecting => self
                .pick("Analisando arquivo de mídia...", "Inspecting media file...")
                .to_string(),
            PipelineStage::ExtractingAudio { percent } => match self.lang {
                UiLanguage::PtBr => format!(
                    "Extraindo e regulando áudio 16 kHz mono ({:.0}%)",
                    percent * 100.0
                ),
                UiLanguage::EnUs => format!(
                    "Extracting & normalizing 16 kHz mono audio ({:.0}%)",
                    percent * 100.0
                ),
            },
            PipelineStage::SplittingAudio => self
                .pick(
                    "Detectando silêncios e dividindo em blocos...",
                    "Detecting silences and splitting into chunks...",
                )
                .to_string(),
            PipelineStage::Transcribing {
                chunk,
                total,
                chunk_percent,
            } => match self.lang {
                UiLanguage::PtBr => format!(
                    "Transcrevendo bloco {}/{} ({:.0}%)",
                    chunk,
                    total,
                    chunk_percent * 100.0
                ),
                UiLanguage::EnUs => format!(
                    "Transcribing chunk {}/{} ({:.0}%)",
                    chunk,
                    total,
                    chunk_percent * 100.0
                ),
            },
            PipelineStage::Diarizing => self
                .pick(
                    "Identificando falantes (diarização ONNX)...",
                    "Identifying speakers (ONNX diarization)...",
                )
                .to_string(),
            PipelineStage::Exporting => self
                .pick(
                    "Exportando arquivos e gerando relatório...",
                    "Exporting files and building report...",
                )
                .to_string(),
            PipelineStage::Completed => self.pick("Concluído", "Completed").to_string(),
        }
    }

    pub fn elapsed_label(&self) -> &'static str {
        self.pick("Decorrido:", "Elapsed:")
    }

    pub fn eta_label(&self) -> &'static str {
        self.pick("Restante (ETA):", "Remaining (ETA):")
    }

    pub fn calculating(&self) -> &'static str {
        self.pick("calculando...", "calculating...")
    }

    pub fn speed_label(&self, rt: f64) -> String {
        match self.lang {
            UiLanguage::PtBr => format!("Velocidade: {:.1}x tempo real", rt),
            UiLanguage::EnUs => format!("Speed: {:.1}x real-time", rt),
        }
    }

    // Report card
    pub fn report_title(&self) -> &'static str {
        self.pick(
            "Relatório Final da Transcrição",
            "Final Transcription Report",
        )
    }

    pub fn open_folder_btn(&self) -> &'static str {
        self.pick("Abrir pasta", "Open folder")
    }

    pub fn copy_report_btn(&self) -> &'static str {
        self.pick("Copiar relatório", "Copy report")
    }

    pub fn copy_report_blocked_confidential_hint(&self) -> &'static str {
        self.pick(
            "Cópia para a área de transferência desativada no Modo Sigiloso (evita retenção no histórico do SO).",
            "Clipboard copy disabled in Confidential Mode (prevents retention in OS clipboard history).",
        )
    }

    pub fn save_txt_btn(&self) -> &'static str {
        self.pick("Salvar .txt", "Save .txt")
    }

    pub fn save_json_btn(&self) -> &'static str {
        self.pick("Salvar .json", "Save .json")
    }

    pub fn rep_file(&self) -> &'static str {
        self.pick("Arquivo:", "File:")
    }

    pub fn rep_duration_total(&self) -> &'static str {
        self.pick("Duração / Tempo total:", "Duration / Total time:")
    }

    pub fn rep_hardware_threads(&self) -> &'static str {
        self.pick("Hardware / Threads:", "Hardware / Threads:")
    }

    pub fn rep_model_lang(&self) -> &'static str {
        self.pick("Modelo / Idioma:", "Model / Language:")
    }

    pub fn rep_content(&self) -> &'static str {
        self.pick("Conteúdo:", "Content:")
    }

    pub fn rep_realtime_suffix(&self) -> &'static str {
        self.pick("tempo real", "real-time")
    }

    pub fn rep_content_summary(
        &self,
        words: usize,
        chars: usize,
        segs: usize,
        diarization: bool,
        speakers: usize,
    ) -> String {
        match self.lang {
            UiLanguage::PtBr => {
                let sp = if diarization {
                    format!(" • {} locutores", speakers)
                } else {
                    String::new()
                };
                format!(
                    "{} palavras • {} caracteres • {} segmentos{}",
                    words, chars, segs, sp
                )
            }
            UiLanguage::EnUs => {
                let sp = if diarization {
                    format!(" • {} speakers", speakers)
                } else {
                    String::new()
                };
                format!(
                    "{} words • {} characters • {} segments{}",
                    words, chars, segs, sp
                )
            }
        }
    }

    pub fn rep_files_generated(&self) -> &'static str {
        self.pick("Arquivos gerados:", "Generated files:")
    }

    pub fn file_dialog_media_filter(&self) -> &'static str {
        self.pick("Vídeo e Áudio", "Video & Audio")
    }

    pub fn file_dialog_text_filter(&self) -> &'static str {
        self.pick("Texto", "Text")
    }

    pub fn startup_loading_message(&self) -> &'static str {
        self.pick(
            "Analisando hardware e verificando dependências...",
            "Inspecting hardware and checking dependencies...",
        )
    }

    pub fn footer_institution_label(&self) -> &'static str {
        self.pick("Câmara Municipal de Itapeva", "Itapeva City Council")
    }

    pub fn reinstall_engine_btn(&self) -> &'static str {
        self.pick("Reinstalar motor", "Reinstall engine")
    }

    pub fn check_updates_btn(&self) -> &'static str {
        self.pick("Verificar atualizações", "Check for updates")
    }

    pub fn checking_updates_label(&self) -> &'static str {
        self.pick("Verificando...", "Checking...")
    }

    pub fn up_to_date_label(&self, version: &str) -> String {
        match self.lang {
            UiLanguage::PtBr => format!("Atualizado ({})", version),
            UiLanguage::EnUs => format!("Up to date ({})", version),
        }
    }

    pub fn update_check_error_label(&self) -> &'static str {
        self.pick("Erro ao verificar", "Check failed")
    }

    pub fn update_available_title(&self, version: &str) -> String {
        match self.lang {
            UiLanguage::PtBr => format!("Nova versão disponível: {}", version),
            UiLanguage::EnUs => format!("New version available: {}", version),
        }
    }

    pub fn open_download_btn(&self) -> &'static str {
        self.pick("Abrir download no GitHub", "Open download on GitHub")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translations_are_non_empty_and_differ_between_pt_and_en() {
        let pt = UiText::new(UiLanguage::PtBr);
        let en = UiText::new(UiLanguage::EnUs);

        assert!(!pt.start_btn().is_empty());
        assert!(!en.start_btn().is_empty());
        assert_ne!(pt.start_btn(), en.start_btn());
        assert_ne!(pt.report_title(), en.report_title());
        assert_ne!(pt.opt_mark_phases(), en.opt_mark_phases());
        assert_ne!(pt.opt_normalize_itapeva(), en.opt_normalize_itapeva());
        assert_ne!(
            pt.copy_report_blocked_confidential_hint(),
            en.copy_report_blocked_confidential_hint()
        );
        assert_ne!(pt.startup_loading_message(), en.startup_loading_message());
        assert_ne!(pt.footer_institution_label(), en.footer_institution_label());
        assert_ne!(pt.reinstall_engine_btn(), en.reinstall_engine_btn());
        assert_ne!(pt.check_updates_btn(), en.check_updates_btn());
        assert_ne!(pt.open_download_btn(), en.open_download_btn());
        assert_ne!(pt.up_to_date_label("v0.1.8"), en.up_to_date_label("v0.1.8"));
        assert!(pt.state_resumable(2, 5).contains("Retomável"));
        assert!(en.state_resumable(2, 5).contains("Resumable"));
        assert!(pt
            .rep_content_summary(10, 50, 2, true, 3)
            .contains("locutores"));
        assert!(en
            .rep_content_summary(10, 50, 2, true, 3)
            .contains("speakers"));
    }
}
