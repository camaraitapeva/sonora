# Política de Segurança — Sonora

## Versões Suportadas

| Versão | Suporte de Segurança |
| :--- | :--- |
| `0.1.x` (`main`) | Ativo |

## Modelo de Execução e Privacidade

O **Sonora** é um aplicativo desktop **100% local**:
- Nenhum áudio, vídeo ou texto transcrito é enviado para servidores externos ou APIs de nuvem.
- As únicas conexões de rede ocorrem sob demanda explícita do usuário para baixar bibliotecas auxiliares (`ffmpeg`, `whisper-cli`, modelos `.bin` e pacote ONNX de diarização), sempre via **HTTPS** e restritas à *allowlist* oficial de domínios em `src/core/security.rs`.
- Para **Sessões Secretas** (ex.: RI Art. 98 / Art. 217 §2º), ative o checkbox **Modo Sigiloso** (*Confidential Mode*), que desativa checkpoints em disco, remove WAVs temporários via RAII, zera buffers sensíveis em memória (`zeroize`), bloqueia a cópia do relatório para a área de transferência do SO e redige detalhes em `config/security.log`.
- Releases oficiais no GitHub incluem `SHA256SUMS.txt` para verificação independente de integridade dos binários Windows e Linux.

## Como Reportar uma Vulnerabilidade

Caso identifique uma falha de segurança:
1. **Não** abra uma Issue pública contendo detalhes exploráveis.
2. Utilize a aba **Security → Advisories → Report a vulnerability** do repositório no GitHub (ou contate diretamente o mantenedor responsável pela TI do órgão).
3. Inclua passos para reprodução, sistema operacional (Windows/Linux) e impacto estimado.

Consulte a matriz completa de conformidade (**OWASP ASVS L2 · TCASVS v5.0 · DASVS · Desktop App Security Top 10**) em [docs/OWASP_ASVS_ANALYSIS.md](docs/OWASP_ASVS_ANALYSIS.md).
