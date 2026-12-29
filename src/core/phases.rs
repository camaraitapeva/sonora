use crate::core::types::{fold_ascii_lower, TranscriptSegment};
use serde::{Deserialize, Serialize};

/// Fases regimentais detectáveis em sessões plenárias (RI Arts. 78–94, 176–195).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LegislativePhase {
    OpeningAndMinutes,
    Expediente,
    TribunaDoPovo,
    TemaLivre,
    OrdemDoDia,
    ExplicacaoPessoal,
    QuestaoDeOrdem,
    Votacao,
}

impl LegislativePhase {
    pub fn label(self) -> &'static str {
        match self {
            LegislativePhase::OpeningAndMinutes => "Abertura / Aprovação da Ata",
            LegislativePhase::Expediente => "Expediente",
            LegislativePhase::TribunaDoPovo => "Tribuna do Povo",
            LegislativePhase::TemaLivre => "Tema Livre",
            LegislativePhase::OrdemDoDia => "Ordem do Dia",
            LegislativePhase::ExplicacaoPessoal => "Explicação Pessoal",
            LegislativePhase::QuestaoDeOrdem => "Questão de Ordem / Pela Ordem",
            LegislativePhase::Votacao => "Votação",
        }
    }

    fn debounce_ms(self) -> u64 {
        match self {
            LegislativePhase::QuestaoDeOrdem | LegislativePhase::Votacao => 20_000,
            _ => 60_000,
        }
    }
}

/// Marcador de início de uma fase regimental.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseMarker {
    pub segment_index: usize,
    pub start_ms: u64,
    pub phase: LegislativePhase,
}

const PHASE_RULES: &[(LegislativePhase, &[&str])] = &[
    (
        LegislativePhase::OpeningAndMinutes,
        &[
            "declaro aberta a sessao",
            "aberta a sessao",
            "aprovacao da ata",
            "ata da sessao anterior",
            "coloco em votacao a ata",
        ],
    ),
    (
        LegislativePhase::TribunaDoPovo,
        &["tribuna do povo", "tribuna livre", "uso da tribuna popular"],
    ),
    (
        LegislativePhase::TemaLivre,
        &["passamos ao tema livre", "inicio ao tema livre", "no tema livre", "tema livre"],
    ),
    (
        LegislativePhase::OrdemDoDia,
        &[
            "passamos a ordem do dia",
            "inicio a ordem do dia",
            "na ordem do dia",
            "ordem do dia",
        ],
    ),
    (
        LegislativePhase::ExplicacaoPessoal,
        &["explicacao pessoal"],
    ),
    (
        LegislativePhase::QuestaoDeOrdem,
        &["questao de ordem", "pela ordem"],
    ),
    (
        LegislativePhase::Votacao,
        &[
            "em votacao",
            "passamos a votacao",
            "votacao nominal",
            "votacao simbolica",
            "votacao eletronica",
        ],
    ),
    (
        LegislativePhase::Expediente,
        &[
            "passamos ao expediente",
            "leitura do expediente",
            "materia do expediente",
            "no expediente",
        ],
    ),
];

/// Detecta heuristicamente transições de fases regimentais com janela de supressão (debounce).
pub fn detect_legislative_phases(segments: &[TranscriptSegment]) -> Vec<PhaseMarker> {
    let mut markers: Vec<PhaseMarker> = Vec::new();
    let mut last_seen: std::collections::HashMap<LegislativePhase, u64> =
        std::collections::HashMap::new();

    for (idx, seg) in segments.iter().enumerate() {
        let folded = fold_ascii_lower(&seg.text);
        if folded.trim().is_empty() {
            continue;
        }
        let matched = PHASE_RULES.iter().find_map(|(phase, phrases)| {
            phrases
                .iter()
                .any(|p| folded.contains(p))
                .then_some(*phase)
        });

        if let Some(phase) = matched {
            let suppressed = last_seen
                .get(&phase)
                .map(|&prev_ms| seg.start_ms.saturating_sub(prev_ms) < phase.debounce_ms())
                .unwrap_or(false);
            if !suppressed {
                last_seen.insert(phase, seg.start_ms);
                markers.push(PhaseMarker {
                    segment_index: idx,
                    start_ms: seg.start_ms,
                    phase,
                });
            }
        }
    }
    markers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(start_secs: u64, text: &str) -> TranscriptSegment {
        TranscriptSegment {
            start_ms: start_secs * 1000,
            end_ms: (start_secs + 5) * 1000,
            text: text.to_string(),
            speaker: None,
        }
    }

    #[test]
    fn detects_ordinary_session_phases_and_debounces_duplicates() {
        let segs = vec![
            seg(0, "Declaro aberta a sessão ordinária."),
            seg(60, "Passamos ao expediente e leitura de ofícios."),
            seg(75, "Ainda no expediente temos requerimentos."), // deve ser suprimido (<60s)
            seg(300, "Convidamos o cidadão para a Tribuna do Povo."),
            seg(900, "Encerrada a tribuna, passamos ao tema livre."),
            seg(1800, "Havendo quórum, passamos à Ordem do Dia."),
            seg(1850, "Questão de ordem, senhor presidente."),
            seg(1900, "Projeto em votação nominal."),
            seg(3600, "Seguimos para a explicação pessoal."),
        ];

        let markers = detect_legislative_phases(&segs);
        let phases: Vec<LegislativePhase> = markers.iter().map(|m| m.phase).collect();
        assert_eq!(
            phases,
            vec![
                LegislativePhase::OpeningAndMinutes,
                LegislativePhase::Expediente,
                LegislativePhase::TribunaDoPovo,
                LegislativePhase::TemaLivre,
                LegislativePhase::OrdemDoDia,
                LegislativePhase::QuestaoDeOrdem,
                LegislativePhase::Votacao,
                LegislativePhase::ExplicacaoPessoal,
            ]
        );
    }
}
