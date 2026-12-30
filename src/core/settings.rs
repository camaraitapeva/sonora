use crate::core::security::{
    read_to_string_limited, restrict_file_permissions, MAX_SETTINGS_JSON_BYTES,
};
use crate::core::types::{Language, ResourceProfile, WhisperModel};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Idioma da interface gráfica (independente do idioma da transcrição).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UiLanguage {
    #[default]
    PtBr,
    EnUs,
}

impl UiLanguage {
    pub const ALL: &'static [UiLanguage] = &[UiLanguage::PtBr, UiLanguage::EnUs];

    pub fn code(self) -> &'static str {
        match self {
            UiLanguage::PtBr => "pt-BR",
            UiLanguage::EnUs => "en-US",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            UiLanguage::PtBr => "PT-BR",
            UiLanguage::EnUs => "EN-US",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            UiLanguage::PtBr => "Português (BR)",
            UiLanguage::EnUs => "English (US)",
        }
    }
}

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("Erro de E/S ao salvar configurações: {0}")]
    Io(#[from] std::io::Error),
    #[error("Erro ao serializar configurações JSON: {0}")]
    Json(#[from] serde_json::Error),
}

/// Preferências persistidas do Sonora em `config/settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub ui_language: UiLanguage,
    pub resource_profile: ResourceProfile,
    pub model: WhisperModel,
    pub transcription_language: Language,
    pub diarization_enabled: bool,
    pub resume_checkpoints: bool,
    pub confidential_mode: bool,
    pub mark_legislative_phases: bool,
    pub normalize_itapeva_toponyms: bool,
    pub selected_preset_id: Option<String>,
    pub output_dir: Option<PathBuf>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            ui_language: UiLanguage::PtBr,
            resource_profile: ResourceProfile::Balanced,
            model: WhisperModel::LargeV3Turbo,
            transcription_language: Language::PtBr,
            diarization_enabled: false,
            resume_checkpoints: true,
            confidential_mode: false,
            mark_legislative_phases: false,
            normalize_itapeva_toponyms: false,
            selected_preset_id: None,
            output_dir: None,
        }
    }
}

impl AppSettings {
    /// Carrega `settings.json` ou retorna padrões seguros se ausente/corrompido/acima do limite.
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = read_to_string_limited(path, MAX_SETTINGS_JSON_BYTES) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    /// Grava `settings.json` de forma atômica via arquivo temporário + rename com permissão 0600.
    pub fn save_atomic(&self, path: &Path) -> Result<(), SettingsError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        restrict_file_permissions(&tmp);
        fs::rename(tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_and_corrupt_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");

        assert_eq!(AppSettings::load_or_default(&file), AppSettings::default());

        let custom = AppSettings {
            ui_language: UiLanguage::EnUs,
            resource_profile: ResourceProfile::Maximum,
            model: WhisperModel::LargeV3,
            transcription_language: Language::Es,
            diarization_enabled: true,
            resume_checkpoints: false,
            confidential_mode: true,
            mark_legislative_phases: true,
            normalize_itapeva_toponyms: true,
            selected_preset_id: Some("itapeva-sessao-ordinaria".to_string()),
            output_dir: Some(dir.path().to_path_buf()),
        };
        custom.save_atomic(&file).unwrap();
        assert_eq!(AppSettings::load_or_default(&file), custom);

        fs::write(&file, "{json-invalido").unwrap();
        assert_eq!(AppSettings::load_or_default(&file), AppSettings::default());
    }

    #[test]
    fn partial_json_uses_defaults_for_missing_fields() {
        let parsed: AppSettings = serde_json::from_str(r#"{"ui_language":"EnUs"}"#).unwrap();
        assert_eq!(parsed.ui_language, UiLanguage::EnUs);
        assert_eq!(parsed.model, WhisperModel::LargeV3Turbo);
        assert!(parsed.resume_checkpoints);
        assert!(!parsed.mark_legislative_phases);
        assert!(parsed.output_dir.is_none());
    }
}
