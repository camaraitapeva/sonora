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

fn default_preset(id: &str, name: &str, description: &str, prompt_text: &str) -> GlossaryPreset {
    GlossaryPreset {
        id: id.to_string(),
        name: name.to_string(),
        description: description.to_string(),
        prompt_text: prompt_text.to_string(),
        default_language: Language::PtBr,
    }
}

impl PresetStore {
    /// 10 presets oficiais da Câmara Municipal de Itapeva (RI Art. 35, Arts. 78–99, Arts. 215–234 e LOM).
    /// Cada prompt é mantido enxuto (< 224 tokens) para evitar truncamento pelo Whisper.
    pub fn with_defaults() -> Self {
        Self {
            presets: vec![
                default_preset(
                    "itapeva-sessao-ordinaria",
                    "Sessão Ordinária — Itapeva",
                    "Fases e termos regimentais de sessões ordinárias (RI Arts. 78–94).",
                    "Câmara Municipal de Itapeva, Palácio Vereador Euclides Modenezi, sessão ordinária, \
                     Expediente, Tribuna do Povo, Tema Livre, Ordem do Dia, Explicação Pessoal, \
                     quórum, questão de ordem, pela ordem, aparte, votação simbólica, nominal, eletrônica, \
                     sobrestamento, autógrafo, LOM, Guarizinho, Vila Ophélia.",
                ),
                default_preset(
                    "itapeva-sessao-especial",
                    "Sessão Extraordinária / Solene / Participação Popular",
                    "Sessões extraordinárias, solenes, itinerantes e Parlamento Jovem (RI Arts. 95–99, 215–234).",
                    "Câmara Municipal de Itapeva, sessão extraordinária, sessão solene, participação popular, \
                     sessão itinerante, Parlamento Jovem, Comenda Antônio Furquim Pedroso da Ordem e do Mérito \
                     de Itapeva, Título de Cidadão Honorário, Decreto Legislativo, Voto de Louvor, Voto de Pesar.",
                ),
                default_preset(
                    "itapeva-cei-processante",
                    "CEI / Comissão Processante",
                    "Comissões Especiais de Inquérito e processos político-administrativos (RI Arts. 57, 67–68).",
                    "Itapeva, Comissão Especial de Inquérito, CEI, Comissão Processante, oitiva, depoimento, \
                     diligência, intimação, defesa prévia, parecer circunstanciado, decoro parlamentar, \
                     relator, infração político-administrativa, Ministério Público.",
                ),
                default_preset(
                    "itapeva-comissao-1-ljr",
                    "Comissão I — Legislação, Justiça, Redação e Leg. Participativa",
                    "Comissão Permanente I (RI Art. 35, I e Art. 54, I).",
                    "Comissão de Legislação, Justiça, Redação e Legislação Participativa, Itapeva, LOM, \
                     constitucionalidade, técnica legislativa, parecer, relator, emenda substitutiva, \
                     subemenda, redação final, veto, Urgência Especial, Regime Extraordinário, iniciativa popular.",
                ),
                default_preset(
                    "itapeva-comissao-2-efeo",
                    "Comissão II — Economia, Fiscalização e Execução Orçamentária",
                    "Comissão Permanente II (RI Art. 35, II e Art. 54, II).",
                    "Comissão de Economia, Fiscalização e Execução Orçamentária, Itapeva, PPA, LDO, LOA, \
                     Lei de Responsabilidade Fiscal, LRF, audiência bimestral, quadrimestral, Tribunal de Contas \
                     do Estado, TCE, emendas impositivas, duodécimo, receita corrente líquida, créditos suplementares.",
                ),
                default_preset(
                    "itapeva-comissao-3-obras",
                    "Comissão III — Obras, Serviços Públicos e Desenv. Urbano",
                    "Comissão Permanente III (RI Art. 35, III; Res. 06/2025) + topônimos urbanos raros.",
                    "Comissão de Obras, Serviços Públicos, Atividades Privadas e Desenvolvimento Urbano, \
                     Itapeva, Plano Diretor, zoneamento, habitação, regularização fundiária, terras devolutas, \
                     Vila Ophélia, Ouroville, Cimentolândia, Danilo Lucano Gimenez, Emílio de La Rua, Pilão d'Água.",
                ),
                default_preset(
                    "itapeva-comissao-4-ecte",
                    "Comissão IV — Educação, Cultura, Turismo e Esporte",
                    "Comissão Permanente IV (RI Art. 35, IV e Art. 54, IV).",
                    "Comissão de Educação, Cultura, Turismo e Esporte, Itapeva, itapevense, \
                     Fundação Cultural Cícero Marques, Praça Furquim Pedroso, Camelódromo, \
                     patrimônio histórico, tombamento, APM, Parlamento Jovem, calendário cultural.",
                ),
                default_preset(
                    "itapeva-comissao-5-sasdh",
                    "Comissão V — Saúde, Assistência Social e Direitos Humanos",
                    "Comissão Permanente V (RI Art. 35, V e Art. 54, V).",
                    "Comissão de Saúde, Assistência Social e Direitos Humanos, Itapeva, SUS, \
                     Vigilância Sanitária, epidemiológica, Conselho Municipal de Saúde, \
                     saneamento básico, seguridade social, prioridade absoluta, pessoa com deficiência.",
                ),
                default_preset(
                    "itapeva-comissao-6-aa",
                    "Comissão VI — Agricultura e Abastecimento",
                    "Comissão Permanente VI (RI Art. 35, VI) + distrito e localidades rurais raras.",
                    "Comissão de Agricultura e Abastecimento, Itapeva, Conselho Agrícola Municipal, \
                     hortifrutigranjeiros, cooperativas, Guarizinho, Alto do Brancal, Avencal, Capoeirão, \
                     Caputera, Cercadinho, Pacova, Pirituba, Saltinho do Coqueiral, Sambra, Taipinha.",
                ),
                default_preset(
                    "itapeva-comissao-7-ddpa",
                    "Comissão VII — Direitos Difusos, Coletivos e Proteção Animal",
                    "Comissão Permanente VII (RI Art. 35, VII e Art. 54, VII).",
                    "Comissão de Direitos Difusos e Coletivos e Proteção Animal, Itapeva, \
                     Mata do Carmo, Recanto Pilão d'Água, Canyon do Itanguá, Rio Taquari, \
                     CETESB, COMDEC, JARI, Defesa do Consumidor, matas ciliares, bem-estar animal.",
                ),
            ],
        }
    }

    /// Adiciona presets oficiais faltantes sem sobrescrever nem remover edições do usuário.
    pub fn merge_missing_defaults(&mut self) -> usize {
        let mut added = 0usize;
        for def in Self::with_defaults().presets {
            if !self.presets.iter().any(|p| p.id == def.id) {
                self.presets.push(def);
                added += 1;
            }
        }
        added
    }

    pub fn load_or_create(path: &Path) -> Result<Self, PresetError> {
        if path.exists() {
            let content = crate::core::security::read_to_string_limited(
                path,
                crate::core::security::MAX_PRESETS_JSON_BYTES,
            )?;
            let mut store: PresetStore = serde_json::from_str(&content)?;
            if store.merge_missing_defaults() > 0 {
                let _ = store.save(path);
            }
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
        crate::core::security::restrict_file_permissions(&tmp);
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
    fn default_presets_include_all_ten_itapeva_official_templates() {
        let store = PresetStore::with_defaults();
        assert_eq!(store.presets.len(), 10);
        for num in ["I —", "II —", "III —", "IV —", "V —", "VI —", "VII —"] {
            assert!(
                store.presets.iter().any(|p| p.name.contains(num)),
                "Falta comissão {}",
                num
            );
        }
        assert!(store
            .presets
            .iter()
            .any(|p| p.prompt_text.contains("Guarizinho")));
        assert!(store
            .presets
            .iter()
            .any(|p| p.prompt_text.contains("Vila Ophélia")));
        // Mantém cada prompt bem abaixo do limite de 224 tokens do Whisper.
        for p in &store.presets {
            assert!(
                p.prompt_text.len() <= 550,
                "Prompt longo demais em {}: {} bytes",
                p.id,
                p.prompt_text.len()
            );
        }
    }

    #[test]
    fn merge_missing_defaults_is_non_destructive_and_idempotent() {
        let mut store = PresetStore {
            presets: vec![default_preset(
                "itapeva-sessao-ordinaria",
                "Minha Sessão Custom",
                "Editada pelo usuário",
                "Vereador Customizado",
            )],
        };
        let added = store.merge_missing_defaults();
        assert_eq!(added, 9);
        assert_eq!(store.presets.len(), 10);
        assert_eq!(
            store.find("itapeva-sessao-ordinaria").unwrap().name,
            "Minha Sessão Custom"
        );
        assert_eq!(store.merge_missing_defaults(), 0);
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
