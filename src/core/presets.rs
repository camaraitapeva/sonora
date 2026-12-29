use crate::core::types::Language;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PresetError {
    #[error("Nome do preset não pode ser vazio.")]
    EmptyName,
    #[error("Preset não encontrado: {0}")]
    NotFound(String),
    #[error("Erro de E/S ao manipular presets: {0}")]
    Io(#[from] std::io::Error),
    #[error("Erro ao serializar presets JSON: {0}")]
    Json(#[from] serde_json::Error),
}

/// Preset salvo de glossário/prompt inicial para aumentar precisão do Whisper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlossaryPreset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub prompt_text: String,
    pub default_language: Language,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetStore {
    pub presets: Vec<GlossaryPreset>,
}

impl Default for PresetStore {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl PresetStore {
    pub fn with_defaults() -> Self {
        Self {
            presets: vec![
                GlossaryPreset {
                    id: "sessao-ordinaria".to_string(),
                    name: "Sessão Ordinária (Padrão)".to_string(),
                    description: "Termos regimentais comuns em sessões plenárias.".to_string(),
                    prompt_text: "Sessão ordinária, expediente, ordem do dia, quórum, \
                        requerimento, indicação, projeto de lei, emenda substitutiva, \
                        vista regimental, votação nominal, pela ordem, questão de ordem, \
                        senhor presidente, nobres parlamentares, apartes."
                        .to_string(),
                    default_language: Language::PtBr,
                },
                GlossaryPreset {
                    id: "reuniao-comissao".to_string(),
                    name: "Reunião de Comissão".to_string(),
                    description: "Vocabulário típico de comissões permanentes e audiências."
                        .to_string(),
                    prompt_text: "Reunião de comissão, parecer, relator, relatoria, \
                        voto em separado, pauta, audiência pública, admissibilidade, \
                        constitucionalidade, diligência, encaminhamento, presidente da comissão."
                        .to_string(),
                    default_language: Language::PtBr,
                },
            ],
        }
    }

    pub fn load_or_create(path: &Path) -> Result<Self, PresetError> {
        if path.exists() {
            let content = fs::read_to_string(path)?;
            let store: PresetStore = serde_json::from_str(&content)?;
            return Ok(store);
        }
        let store = Self::with_defaults();
        store.save(path)?;
        Ok(store)
    }

    pub fn save(&self, path: &Path) -> Result<(), PresetError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn upsert(
        &mut self,
        id: Option<String>,
        name: String,
        description: String,
        prompt_text: String,
        default_language: Language,
    ) -> Result<GlossaryPreset, PresetError> {
        let trimmed_name = name.trim();
        if trimmed_name.is_empty() {
            return Err(PresetError::EmptyName);
        }
        if let Some(existing_id) = id {
            if let Some(item) = self.presets.iter_mut().find(|p| p.id == existing_id) {
                item.name = trimmed_name.to_string();
                item.description = description.trim().to_string();
                item.prompt_text = prompt_text.trim().to_string();
                item.default_language = default_language;
                return Ok(item.clone());
            }
        }
        let preset = GlossaryPreset {
            id: generate_preset_id(trimmed_name, &self.presets),
            name: trimmed_name.to_string(),
            description: description.trim().to_string(),
            prompt_text: prompt_text.trim().to_string(),
            default_language,
        };
        self.presets.push(preset.clone());
        Ok(preset)
    }

    pub fn duplicate(&mut self, id: &str) -> Result<GlossaryPreset, PresetError> {
        let source = self
            .presets
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .ok_or_else(|| PresetError::NotFound(id.to_string()))?;
        let copy_name = format!("{} (cópia)", source.name);
        self.upsert(
            None,
            copy_name,
            source.description,
            source.prompt_text,
            source.default_language,
        )
    }

    pub fn remove(&mut self, id: &str) -> Result<(), PresetError> {
        let before = self.presets.len();
        self.presets.retain(|p| p.id != id);
        if self.presets.len() == before {
            return Err(PresetError::NotFound(id.to_string()));
        }
        Ok(())
    }

    pub fn find(&self, id: &str) -> Option<&GlossaryPreset> {
        self.presets.iter().find(|p| p.id == id)
    }
}

fn generate_preset_id(name: &str, existing: &[GlossaryPreset]) -> String {
    let base: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let slug = if base.is_empty() {
        format!("preset-{}", Utc::now().timestamp_millis())
    } else {
        base
    };
    if !existing.iter().any(|p| p.id == slug) {
        return slug;
    }
    let mut counter = 2usize;
    loop {
        let candidate = format!("{}-{}", slug, counter);
        if !existing.iter().any(|p| p.id == candidate) {
            return candidate;
        }
        counter += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_presets_include_legislative_templates() {
        let store = PresetStore::with_defaults();
        assert!(store.presets.len() >= 2);
        assert!(store
            .presets
            .iter()
            .any(|p| p.name.contains("Sessão Ordinária")));
        assert!(store
            .presets
            .iter()
            .any(|p| p.name.contains("Comissão")));
    }

    #[test]
    fn upsert_save_load_duplicate_and_remove_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("presets.json");

        let mut store = PresetStore::load_or_create(&file).unwrap();
        let initial_len = store.presets.len();
        assert!(file.exists());

        let created = store
            .upsert(
                None,
                "CCJ 2026".to_string(),
                "Comissão de Constituição e Justiça".to_string(),
                "Vereador Silva, Dra. Ana, constitucionalidade, parecer.".to_string(),
                Language::PtBr,
            )
            .unwrap();
        assert_eq!(store.presets.len(), initial_len + 1);

        let updated = store
            .upsert(
                Some(created.id.clone()),
                "CCJ 2026 Revisado".to_string(),
                "Atualizado".to_string(),
                "Vereador Silva, relatoria.".to_string(),
                Language::PtBr,
            )
            .unwrap();
        assert_eq!(updated.id, created.id);
        assert_eq!(store.presets.len(), initial_len + 1);

        let dup = store.duplicate(&created.id).unwrap();
        assert_ne!(dup.id, created.id);
        assert!(dup.name.contains("(cópia)"));

        store.save(&file).unwrap();
        let mut reloaded = PresetStore::load_or_create(&file).unwrap();
        assert_eq!(reloaded.presets.len(), initial_len + 2);

        reloaded.remove(&dup.id).unwrap();
        assert_eq!(reloaded.presets.len(), initial_len + 1);
    }

    #[test]
    fn empty_name_is_rejected() {
        let mut store = PresetStore::with_defaults();
        let err = store
            .upsert(
                None,
                "   ".to_string(),
                "".to_string(),
                "termo".to_string(),
                Language::PtBr,
            )
            .unwrap_err();
        assert!(matches!(err, PresetError::EmptyName));
    }
}
