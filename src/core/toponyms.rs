use crate::core::types::{fold_ascii_lower, fold_char_ascii, TranscriptSegment};

/// Catálogo oficial das 82 localidades de Itapeva (SP) — Zona Urbana e Zona Rural.
pub const ITAPEVA_OFFICIAL_LOCALITIES: &[&str] = &[
    // Zona Urbana — Bairros e Vilas (17)
    "Bairro de Cima",
    "Vila Aparecida",
    "Vila Bom Jesus",
    "Vila Camargo",
    "Vila Dom Bosco",
    "Vila Nossa Senhora de Fátima",
    "Vila Nova",
    "Vila Ophélia",
    "Vila Ribas",
    "Vila Santa",
    "Vila Santa Maria",
    "Vila Santana",
    "Vila São Benedito",
    "Vila São Francisco de Assis",
    "Vila São José",
    "Vila São Miguel",
    "Vila Sônia",
    // Zona Urbana — Centro e Residenciais (15)
    "Central Park",
    "Centro",
    "Cidade Jardim",
    "Colina dos Pinheiros",
    "Distrito Industrial",
    "Horto do Ipê",
    "Itapeva II",
    "Itapeva III",
    "Itapeva IV",
    "Itapeva V",
    "Morada do Bosque",
    "Portal Itapeva",
    "Recanto Pilão d'Água",
    "Residencial Ouroville I",
    "Residencial Ouroville II",
    // Zona Urbana — Conjuntos Habitacionais (4)
    "Conjunto Habitacional Danilo Lucano Gimenez",
    "Conjunto Habitacional Emílio de La Rua",
    "Conjunto Habitacional Paulo VI",
    "Conjunto Habitacional São Camilo",
    // Zona Urbana — Jardins (19)
    "Jardim América",
    "Jardim Beija-Flor",
    "Jardim Belvedere",
    "Jardim Brasil",
    "Jardim Dona Mírian",
    "Jardim Europa",
    "Jardim Ferrari I",
    "Jardim Ferrari II",
    "Jardim Grajaú",
    "Jardim Guanabara",
    "Jardim Imperador",
    "Jardim Maringá",
    "Jardim Maringá III",
    "Jardim Nova Itapeva",
    "Jardim Pôr do Sol",
    "Jardim Primavera",
    "Jardim Santa Marina",
    "Jardim Santa Rosa",
    "Jardim Virgínia",
    // Zona Urbana — Parques (7)
    "Parque Cimentolândia",
    "Parque Longa Vida",
    "Parque Paineiras",
    "Parque Planalto",
    "Parque Residencial Itapeva",
    "Parque São Jorge",
    "Parque Vista Alegre",
    // Zona Rural — Distrito Oficial (1)
    "Guarizinho",
    // Zona Rural — Bairros e Núcleos Rurais (19)
    "Agrovila",
    "Alto da Colônia",
    "Alto do Brancal",
    "Amarela Velha",
    "Areia Branca",
    "Avencal",
    "Bairro das Pedras",
    "Bairro do Capoeirão",
    "Bairro dos Pintos",
    "Banco da Terra",
    "Caputera",
    "Cercadinho",
    "Cercado Grande",
    "Pacova",
    "Pirituba",
    "Saltinho do Coqueiral",
    "Sambra",
    "São Roque",
    "Taipinha",
];

/// Regras extras para variações fonéticas/ortográficas comuns do Whisper em Itapeva.
/// Formato: `(padrao_sem_acento_minusculo, forma_oficial)`.
const PHONETIC_RULES: &[(&str, &str)] = &[
    // Conjuntos Habitacionais e nomes longos
    ("conjunto habitacional danilo lucano gimenes", "Conjunto Habitacional Danilo Lucano Gimenez"),
    ("danilo lucano gimenes", "Danilo Lucano Gimenez"),
    ("danilo lucano gimenez", "Danilo Lucano Gimenez"),
    ("conjunto habitacional emilio de la rua", "Conjunto Habitacional Emílio de La Rua"),
    ("conjunto habitacional emilio dela rua", "Conjunto Habitacional Emílio de La Rua"),
    ("emilio de la rua", "Emílio de La Rua"),
    ("emilio dela rua", "Emílio de La Rua"),
    ("conjunto habitacional paulo sexto", "Conjunto Habitacional Paulo VI"),
    ("conjunto habitacional paulo 6", "Conjunto Habitacional Paulo VI"),
    ("conjunto habitacional sao camilo", "Conjunto Habitacional São Camilo"),
    // Residenciais, distritos e parques com grafias instáveis
    ("residencial ouro vile ii", "Residencial Ouroville II"),
    ("residencial ouro vile 2", "Residencial Ouroville II"),
    ("residencial ouro ville 2", "Residencial Ouroville II"),
    ("residencial ouroville 2", "Residencial Ouroville II"),
    ("residencial ouro vile i", "Residencial Ouroville I"),
    ("residencial ouro vile 1", "Residencial Ouroville I"),
    ("residencial ouro ville 1", "Residencial Ouroville I"),
    ("residencial ouroville 1", "Residencial Ouroville I"),
    ("ouro vile", "Ouroville"),
    ("ouro ville", "Ouroville"),
    ("ouroville", "Ouroville"),
    ("parque cimento landia", "Parque Cimentolândia"),
    ("cimento landia", "Cimentolândia"),
    ("cimentolandia", "Cimentolândia"),
    ("recanto do pilao d'agua", "Recanto Pilão d'Água"),
    ("recanto pilao dagua", "Recanto Pilão d'Água"),
    ("pilao dagua", "Pilão d'Água"),
    ("pilao d'agua", "Pilão d'Água"),
    ("vila ofelia", "Vila Ophélia"),
    ("vila ophelia", "Vila Ophélia"),
    ("jardim dona miriam", "Jardim Dona Mírian"),
    ("jardim beija flor", "Jardim Beija-Flor"),
    ("jardim ferrari 1", "Jardim Ferrari I"),
    ("jardim ferrari 2", "Jardim Ferrari II"),
    ("jardim maringa 3", "Jardim Maringá III"),
    ("itapeva 2", "Itapeva II"),
    ("itapeva 3", "Itapeva III"),
    ("itapeva 4", "Itapeva IV"),
    ("itapeva 5", "Itapeva V"),
    ("horto do ipe", "Horto do Ipê"),
    ("guarisinho", "Guarizinho"),
    ("guarizinho", "Guarizinho"),
    ("alto do brancau", "Alto do Brancal"),
    ("capoeirao", "Capoeirão"),
    ("caputeira", "Caputera"),
    ("caputera", "Caputera"),
    ("taipinhas", "Taipinha"),
    ("taipinha", "Taipinha"),
    ("saltinho do coquerau", "Saltinho do Coqueiral"),
    ("saltinho do coqueiral", "Saltinho do Coqueiral"),
    ("sambra", "Sambra"),
    ("pacova", "Pacova"),
    ("avencal", "Avencal"),
    ("pirituba", "Pirituba"),
    ("cercadinho", "Cercadinho"),
    ("cercado grande", "Cercado Grande"),
    ("agrovila", "Agrovila"),
];

/// Constrói a tabela ordenada do padrão mais longo ao mais curto (evitando matches parciais).
fn build_rules() -> Vec<(String, &'static str)> {
    let mut rules: Vec<(String, &'static str)> = Vec::new();
    for &canonical in ITAPEVA_OFFICIAL_LOCALITIES {
        // Evita capitalizar "centro" genérico em frases como "no centro da discussão".
        if canonical == "Centro" {
            continue;
        }
        rules.push((fold_ascii_lower(canonical), canonical));
    }
    for &(variant, canonical) in PHONETIC_RULES {
        rules.push((fold_ascii_lower(variant), canonical));
    }
    rules.sort_by_key(|a| std::cmp::Reverse(a.0.len()));
    rules.dedup_by(|a, b| a.0 == b.0);
    rules
}

fn is_word_boundary_char(c: char) -> bool {
    !c.is_alphanumeric() && c != '\'' && c != '’'
}

/// Normaliza grafia, acentuação e capitalização de bairros e distritos de Itapeva
/// respeitando fronteiras de palavra. Retorna `(texto_normalizado, total_substituicoes)`.
pub fn normalize_itapeva_text(input: &str) -> (String, usize) {
    if input.is_empty() {
        return (String::new(), 0);
    }

    let rules = build_rules();
    // Mapeia cada char dobrado para o byte inicial e final no texto original.
    let mut folded = String::with_capacity(input.len());
    let mut char_spans: Vec<(usize, usize)> = Vec::with_capacity(input.chars().count());
    let mut folded_byte_to_char_idx: Vec<usize> = Vec::with_capacity(input.len());

    for (orig_byte, ch) in input.char_indices() {
        let folded_ch = fold_char_ascii(ch);
        let folded_start = folded.len();
        folded.push(folded_ch);
        let char_idx = char_spans.len();
        char_spans.push((orig_byte, orig_byte + ch.len_utf8()));
        for _ in folded_start..folded.len() {
            folded_byte_to_char_idx.push(char_idx);
        }
    }

    let f_bytes = folded.as_bytes();
    let total_chars = char_spans.len();
    let mut out = String::with_capacity(input.len());
    let mut pos_byte = 0usize;
    let mut replacements = 0usize;
    let mut last_orig_byte = 0usize;

    while pos_byte < f_bytes.len() {
        let char_idx = folded_byte_to_char_idx[pos_byte];
        let at_start = char_idx == 0
            || folded[..pos_byte]
                .chars()
                .next_back()
                .map(is_word_boundary_char)
                .unwrap_or(true);

        let mut matched: Option<(usize, &'static str, usize)> = None;
        if at_start {
            for (pat, canonical) in &rules {
                let p_len = pat.len();
                let end_byte = pos_byte + p_len;
                if end_byte <= f_bytes.len() && &f_bytes[pos_byte..end_byte] == pat.as_bytes() {
                    let at_end = end_byte == f_bytes.len()
                        || folded[end_byte..]
                            .chars()
                            .next()
                            .map(is_word_boundary_char)
                            .unwrap_or(true);
                    if at_end {
                        let end_char_idx = folded_byte_to_char_idx[end_byte - 1];
                        let orig_end = char_spans[end_char_idx].1;
                        matched = Some((end_byte, *canonical, orig_end));
                        break;
                    }
                }
            }
        }

        if let Some((end_byte, canonical, orig_end)) = matched {
            let orig_start = char_spans[char_idx].0;
            if &input[orig_start..orig_end] != canonical {
                replacements += 1;
            }
            out.push_str(&input[last_orig_byte..orig_start]);
            out.push_str(canonical);
            last_orig_byte = orig_end;
            pos_byte = end_byte;
        } else {
            let next_char_idx = char_idx + 1;
            if next_char_idx >= total_chars {
                break;
            }
            pos_byte += folded[pos_byte..]
                .chars()
                .next()
                .map(char::len_utf8)
                .unwrap_or(1);
        }
    }

    out.push_str(&input[last_orig_byte..]);
    (out, replacements)
}

/// Aplica o normalizador toponímico de Itapeva a todos os segmentos transcritos.
pub fn normalize_segments(segments: &mut [TranscriptSegment]) -> usize {
    let mut total = 0usize;
    for seg in segments.iter_mut() {
        let (normalized, count) = normalize_itapeva_text(&seg.text);
        if count > 0 {
            seg.text = normalized;
            total += count;
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_catalog_has_all_82_itapeva_localities() {
        assert_eq!(ITAPEVA_OFFICIAL_LOCALITIES.len(), 82);
        assert!(ITAPEVA_OFFICIAL_LOCALITIES.contains(&"Guarizinho"));
        assert!(ITAPEVA_OFFICIAL_LOCALITIES.contains(&"Vila Ophélia"));
        assert!(ITAPEVA_OFFICIAL_LOCALITIES.contains(&"Taipinha"));
        assert!(ITAPEVA_OFFICIAL_LOCALITIES.contains(&"Conjunto Habitacional Emílio de La Rua"));
    }

    #[test]
    fn normalizes_phonetic_and_accent_variants_safely() {
        let input = "Na vila ofelia e no guarisinho, perto do residencial ouro vile 2 e do parque cimento landia, \
            passando pelo pilao dagua e pelo jardim dona miriam.";
        let (out, count) = normalize_itapeva_text(input);
        assert_eq!(
            out,
            "Na Vila Ophélia e no Guarizinho, perto do Residencial Ouroville II e do Parque Cimentolândia, \
            passando pelo Pilão d'Água e pelo Jardim Dona Mírian."
        );
        assert_eq!(count, 6);
    }

    #[test]
    fn respects_word_boundaries_and_ignores_generic_centro() {
        let input = "No centro da discussão sobre a estrada de taipinha e o conjunto habitacional emilio dela rua.";
        let (out, _) = normalize_itapeva_text(input);
        assert!(out.contains("No centro da discussão"));
        assert!(out.contains("Taipinha"));
        assert!(out.contains("Conjunto Habitacional Emílio de La Rua"));

        let unrelated = "O relator apresentou parecer sobre o caputeira no bairro capoeirao.";
        let (out2, count2) = normalize_itapeva_text(unrelated);
        assert!(out2.contains("Caputera"));
        assert!(out2.contains("Capoeirão"));
        assert_eq!(count2, 2);
    }

    #[test]
    fn longest_pattern_wins_over_shorter_substring() {
        let (out, _) = normalize_itapeva_text("no jardim maringa 3 e na vila santa maria");
        assert_eq!(out, "no Jardim Maringá III e na Vila Santa Maria");
    }
}
