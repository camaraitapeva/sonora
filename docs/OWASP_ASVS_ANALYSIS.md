# Análise de Segurança OWASP ASVS (Nível 2) — Sonora

Este documento registra a verificação de segurança do aplicativo desktop **Sonora** alinhada ao **OWASP Application Security Verification Standard (ASVS) — Nível 2**, adaptado para software desktop nativo local em **Rust** voltado a órgãos públicos (reuniões de comissão e sessões ordinárias/secretas).

---

## 1. Arquitetura e Fronteiras de Confiança (ASVS V1)

O Sonora não expõe servidor HTTP, API de rede nem banco de dados remoto. Suas fronteiras de confiança são:

1. **Arquivos de mídia externos (não confiáveis):** vídeos/áudios trazidos de gravações de plenário, transmissões online ou mídias removíveis.
2. **Downloads HTTPS sob demanda:** obtenção de `ffmpeg`, `whisper-cli`, modelos `.bin` e runtime/modelo ONNX.
3. **Subprocessos filhos:** `ffmpeg`, `ffprobe`, `whisper-cli`, `nvidia-smi`, `vulkaninfo` e gerenciador de arquivos do SO (`explorer` / `xdg-open` / `open`).
4. **Armazenamento local:** `config/settings.json`, `config/presets.json`, `cache/checkpoints/*.json`, `cache/work/*` e arquivos exportados (`.txt`, `.srt`, `.vtt`, `.md`, `.docx`).

---

## 2. Matriz de Conformidade OWASP ASVS Nível 2

| Capítulo | Status | Controles Implementados e Evidências |
| :--- | :--- | :--- |
| **V1 — Arquitetura e Design** | **Conforme** | Separação limpa `src/core/*` vs `src/ui/*`; controles de segurança centralizados em `src/core/security.rs`; modelo de ameaças documentado neste arquivo. |
| **V2 — Autenticação** | *N/A* | Aplicativo desktop local sem contas ou autenticação. |
| **V3 — Gerenciamento de Sessão** | *N/A* | Sem sessões web, cookies ou tokens. |
| **V4 — Controle de Acesso (SO)** | **Conforme** | Diretórios internos (`config`, `checkpoints`, `work`) criados com permissão `0700` e arquivos JSON sensíveis gravados com `0600` em sistemas Unix (`restrict_dir_permissions` / `restrict_file_permissions`). |
| **V5 — Validação e Sanitização** | **Conforme** | Nenhuma invocação usa shell (`sh -c` / `cmd /C`). Todos os caminhos passados a `ffmpeg`, `ffprobe`, `whisper-cli` e gerenciador de arquivos passam por `safe_cli_path` (neutralizando *Argument Injection* por nomes iniciados com `-`). Nomes de saída passam por `sanitize_file_stem` (bloqueando `..`, separadores, caracteres de controle e nomes reservados Windows `CON`, `NUL`, `PRN`, `AUX`, `COM1..9`, `LPT1..9`). |
| **V6 — Criptografia / Integridade** | **Conforme** | Verificação de integridade `SHA-256` em streaming (`compute_file_sha256` / `verify_file_sha256`) integrada ao downloader em `dependencies.rs`. Chaves de checkpoint usam SHA-256 sobre cabeçalho/cauda do arquivo. |
| **V7 — Tratamento de Erros** | **Conforme** | Erros tipados (`thiserror`), truncamento das últimas linhas de `stderr` em falhas de subprocesso e fallback seguro sem panic quando `settings.json` estiver corrompido. |
| **V8 — Proteção de Dados e Privacidade** | **Conforme** | Processamento 100% local (zero telemetria/nuvem). Limpeza garantida de WAVs/chunks temporários em sucesso, erro ou cancelamento via RAII (`TempDirGuard` em `pipeline.rs`). **Modo Sigiloso** (*Confidential Mode*) desabilita leitura/gravação de checkpoints em disco para **Sessões Secretas** (RI Art. 98 / Art. 217 §2º). |
| **V9 — Comunicação Segura** | **Conforme** | `reqwest` configurado com `rustls-tls`, `.https_only(true)` e política customizada de redirect (`Policy::custom`) validando **cada hop** contra a allowlist oficial (`validate_download_url`: GitHub e Hugging Face). Bloqueia `http://`, credenciais em URL e domínios spoofados. |
| **V10 — Código Malicioso e `unsafe`** | **Conforme** | Existe exatamente **1 bloco `unsafe`** em toda a base (`src/core/hardware.rs`, `CommandExt::pre_exec` no Unix), executando apenas `libc::setpriority(PRIO_PROCESS, 0, 10)` — syscall *async-signal-safe* sem alocação de memória. |
| **V11 — Lógica de Negócio** | **Conforme** | Cancelamento instantâneo com `kill()` no processo filho; gravação atômica (`.tmp` + `rename`) em configurações, presets e checkpoints; UI impede estado contraditório ao desabilitar retomada de checkpoint durante o Modo Sigiloso. |
| **V12 — Arquivos e Recursos** | **Conforme** | Extração `.zip`/`.tar.*` endurecida em `dependencies.rs`: aceita apenas arquivos regulares (bloqueando symlinks, hardlinks, FIFOs e dispositivos), valida nomes contra traversal e impõe tetos rígidos (`512 MB`/arquivo, `1.2 GB`/pacote — anti-*Zip Bomb*). Leituras JSON limitadas (`1 MB` settings, `5 MB` presets, `50 MB` transcrições — anti-DoS). `open_in_file_manager` valida `dir.is_dir()`. |
| **V13 — API e Web Services** | *N/A* | Sem endpoints ou serviços de rede expostos. |
| **V14 — Configuração, Dependências e CI/CD** | **Conforme** | `.github/workflows/release.yml` com `permissions: contents: read` no topo (`contents: write` restrito ao job `release`), job `security-audit` com `cargo clippy --all-targets -- -D warnings`, `cargo test --lib` e `rustsec/audit-check@v2` para detecção contínua de CVEs no `Cargo.lock`. |

---

## 3. Recomendações Operacionais para a Câmara Municipal

1. **Sessões Secretas (RI Art. 98) e Reuniões Sigilosas de Honrarias (RI Art. 217 §2º):**
   - Ative o checkbox **Modo Sigiloso** antes de iniciar a transcrição.
   - Salve o arquivo final diretamente em pasta ou mídia criptografada de acesso restrito à Mesa Diretora.
2. **Estações Compartilhadas:**
   - Utilize contas individuais do sistema operacional (no Linux, o Sonora já aplica permissões `0700`/`0600` no perfil do usuário; no Windows, utilize perfis individuais e BitLocker quando disponível).
3. **Ambiente Offline / Intranet Restrita:**
   - Baixe uma única vez os binários (`ffmpeg`, `whisper-cli`, `ggml-large-v3-turbo.bin`) em uma estação autorizada e distribua a pasta de dados do Sonora para as demais estações sem necessidade de acesso à internet.
