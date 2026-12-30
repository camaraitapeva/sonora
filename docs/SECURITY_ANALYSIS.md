# Análise Consolidada de Segurança — Sonora (ASVS L2 · TCASVS v5.0 · DASVS · Desktop App Top 10)

Este documento consolida a verificação de segurança do aplicativo desktop nativo **Sonora** (Rust + `egui`/`eframe`) em quatro referenciais complementares da OWASP e da comunidade de segurança desktop:

1. **OWASP ASVS v4/L2** (*Application Security Verification Standard* — base de engenharia segura preservada integralmente)
2. **OWASP TCASVS v5.0** (*Thick Client Application Security Verification Standard* — específico para software desktop fora do sandbox do navegador)
3. **DASVS (AFINE)** (*Desktop Application Security Verification Standard* — domínios V1–V12)
4. **OWASP Desktop App Security Top 10** (DA1–DA10)

---

## 1. Arquitetura e Fronteiras de Confiança

O Sonora não expõe servidor HTTP, API de rede nem banco de dados remoto. Suas fronteiras de confiança são:

1. **Arquivos de mídia externos (não confiáveis):** vídeos/áudios trazidos de gravações de plenário, transmissões online ou mídias removíveis.
2. **Downloads HTTPS sob demanda:** obtenção de `ffmpeg`, `whisper-cli`, modelos `.bin` e runtime/modelo ONNX.
3. **Subprocessos filhos e bibliotecas dinâmicas:** `ffmpeg`, `ffprobe`, `whisper-cli`, `nvidia-smi`, `vulkaninfo`, `libonnxruntime.so`/`onnxruntime.dll` e gerenciador de arquivos do SO (`explorer` / `xdg-open` / `open`).
4. **Armazenamento local e memória:** `config/settings.json`, `config/presets.json`, `config/integrity_manifest.json`, `config/security.log`, `cache/checkpoints/*.json`, `cache/work/*`, área de transferência (clipboard) e arquivos exportados (`.txt`, `.srt`, `.vtt`, `.md`, `.docx`).

---

## 2. Matriz OWASP ASVS Nível 2 (Base Preservada)

| Capítulo | Status | Controles Implementados e Evidências |
| :--- | :--- | :--- |
| **V1 — Arquitetura e Design** | **Conforme** | Separação `src/core/*` vs `src/ui/*`; controles centralizados em `src/core/security.rs`. |
| **V2 / V3 — Autenticação e Sessão** | *N/A* | Aplicativo desktop local offline sem contas, cookies ou tokens. |
| **V4 — Controle de Acesso (SO)** | **Conforme** | Diretórios internos (`config`, `checkpoints`, `work`) com permissão `0700`; JSONs e `security.log` com `0600`; binários extraídos com `0755` estrito (sem escrita para grupo/outros). |
| **V5 — Validação e Sanitização** | **Conforme** | Zero invocações via shell (`sh -c`/`cmd /C`). `safe_cli_path` bloqueia *Argument Injection* (prefixo `-`). `sanitize_file_stem` bloqueia traversal, caracteres de controle e nomes reservados Windows (`CON`, `NUL`, `COM1..9`, `LPT1..9`). |
| **V6 — Criptografia / Integridade** | **Conforme** | `SHA-256` em streaming (`compute_file_sha256` / `verify_file_sha256`) + manifesto local `IntegrityManifest` validando binários e modelos gerenciados antes da execução. |
| **V7 — Tratamento de Erros** | **Conforme** | Erros tipados (`thiserror`), truncamento de `stderr` e fallback seguro sem panic para `settings.json` / `integrity_manifest.json` corrompidos. |
| **V8 — Proteção de Dados e Privacidade** | **Conforme** | Processamento 100% local (zero telemetria/nuvem). Limpeza garantida de WAVs/chunks temporários via RAII (`TempDirGuard`). **Modo Sigiloso** desativa checkpoints em disco, zera memória (`zeroize`), bloqueia clipboard e redige detalhes no `security.log`. |
| **V9 — Comunicação Segura** | **Conforme** | `reqwest` com `rustls-tls`, `.https_only(true)` e `Policy::custom` validando cada hop de redirect contra allowlist oficial (GitHub e Hugging Face). |
| **V10 — Código Malicioso e `unsafe`** | **Conforme** | Apenas **2 blocos `unsafe` mínimos e auditáveis**: (1) `src/core/hardware.rs` (`libc::setpriority(PRIO_PROCESS, 0, 10)` no Unix — async-signal-safe); (2) `src/core/security.rs` (`SetDefaultDllDirectories` + `SetDllDirectoryW` no Windows — endurecimento de busca de DLL). |
| **V11 — Lógica de Negócio** | **Conforme** | Cancelamento instantâneo (`kill()`), gravação atômica (`.tmp` + `rename`) e UI sem estados contraditórios (checkpoint e clipboard desabilitados no Modo Sigiloso). |
| **V12 — Arquivos e Recursos** | **Conforme** | Extração `.zip`/`.tar.*` aceita apenas arquivos regulares (anti-symlink/FIFO), valida nomes e impõe tetos anti-*Zip Bomb* diferenciados (`512 MB`/arquivo e `1.2 GB`/pacote por padrão; `1.5 GB`/arquivo e `4.0 GB`/pacote exclusivamente para o runtime `whisper.cpp` CUDA). Leituras JSON limitadas (`1 MB`, `5 MB`, `50 MB`). `open_in_file_manager` valida `dir.is_dir()`. |
| **V13 — API e Web Services** | *N/A* | Sem endpoints de rede expostos. |
| **V14 — Configuração, Dependências e CI/CD** | **Conforme** | `.github/workflows/release.yml` com `permissions: contents: read` global (`write` restrito ao job `release`), `clippy --all-targets -- -D warnings`, `cargo test --lib`, `rustsec/audit-check@v2` e geração de `SHA256SUMS.txt`. |

---

## 3. Matriz Complementar Desktop (TCASVS v5.0 · DASVS · Desktop App Top 10)

### 3.1 OWASP TCASVS v5.0 (6 capítulos)

| Capítulo TCASVS | Status | Evidências no Sonora |
| :--- | :--- | :--- |
| **V1 — Architecture and Threat Modeling** | **Conforme** | Fronteiras de confiança documentadas; separação estrita core/UI; política de execução 100% offline. |
| **V2 — Build, Deployment, and Environment Hardening** | **Conforme** | `[profile.release]` (`strip = "symbols"`, `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `overflow-checks = true`); `.cargo/config.toml` (Full RELRO + PIE no Linux; CFG + ASLR 64-bit + DEP no Windows); `harden_process_environment()` no Windows (`SetDefaultDllDirectories` + `SetDllDirectoryW("")`); `SHA256SUMS.txt` nas releases. |
| **V3 — Data Storage and Protection** | **Conforme** | Permissões `0700`/`0600` (Unix), `TempDirGuard`, `zeroize_segments`/`zeroize_report` no Modo Sigiloso (pipeline, limpeza da fila e `on_exit`), e bloqueio da cópia para área de transferência no Modo Sigiloso. |
| **V4 — Code Quality and Exploit Mitigation** | **Conforme** | Rust memory-safe + `overflow-checks = true` em release + `clippy -D warnings` + `cargo test --lib` + apenas 2 blocos `unsafe` mínimos. |
| **V5 — Cryptography** | **Conforme** | TLS moderno via `rustls` (sem OpenSSL nativo frágil), `SHA-256` em streaming e `IntegrityManifest` local. |
| **V6 — Network Communication** | **Conforme** | HTTPS obrigatório, allowlist de hosts e validação por hop em redirects. |

### 3.2 DASVS (12 domínios)

| Domínio DASVS | Status | Notas / Evidências |
| :--- | :--- | :--- |
| **V1 — Architecture** | **Conforme** | Arquitetura modular e centralização em `security.rs`. |
| **V2 — Authentication** | *N/A* | Sem autenticação local/remota. |
| **V3 — Access Control** | **Conforme** | Permissões `0700`/`0600` e `verify_local_executable_safety` (rejeita symlinks e arquivos graváveis por grupo/outros). |
| **V4 — Data Protection** | **Conforme** | Zeroize de segmentos/relatórios e eliminação de checkpoints em disco no Modo Sigiloso. |
| **V5 — Communication (IPC)** | **Conforme** | Comunicação interna apenas via `crossbeam-channel` em memória; subprocessos sem shell com `safe_cli_path`. |
| **V6 — Validation & Output Encoding** | **Conforme** | Sanitização de nomes, limites JSON e sanitização de caracteres de controle em `security.log`. |
| **V7 — File Operations** | **Conforme** | Escrita atômica, anti-symlink, anti-Zip Slip e anti-Zip Bomb. |
| **V8 — Hardware Integration** | **Parcial/Conforme** | Detecção CUDA/Vulkan passiva via subprocessos sem privilégios elevados e prioridade reduzida (`nice +10` / `BELOW_NORMAL_PRIORITY_CLASS`). |
| **V9 — Logging & Monitoring** | **Conforme** | `<data_dir>/config/security.log` em JSONL sanitizado, permissão `0600`, rotação em `2 MB` (`security.log.1`) e redação automática `[REDACTED]` no Modo Sigiloso. |
| **V10 — Installation & Updates** | **Conforme** | `SHA256SUMS.txt` nas releases do GitHub; registro SHA-256 no `IntegrityManifest` após download/extração. |
| **V11 — Self-Protection & Integrity** | **Conforme** | Release hardening (RELRO/PIE/CFG/DEP/ASLR, `strip`, `overflow-checks`), DLL hijacking mitigation e `verify_managed_binary` antes de executar `ffmpeg`/`whisper-cli`/modelos/`onnxruntime`. |
| **V12 — UI Security & User Privacy** | **Conforme** | Botão "Copiar relatório" desabilitado com tooltip bilíngue no Modo Sigiloso; guarda também aplicada no handler `ExecutionAction::CopyReport`; limpeza automática em `on_exit`. |

### 3.3 OWASP Desktop App Security Top 10

| Código | Risco | Status | Mitigação Principal |
| :--- | :--- | :--- | :--- |
| **DA1** | Injections | **Mitigado** | Sem shell, `safe_cli_path` (anti-argument injection) e sanitização JSONL no `security.log`. |
| **DA2** | Broken Auth & Session | *N/A* | Sem login ou sessões. |
| **DA3** | Sensitive Data Exposure | **Mitigado** | Modo Sigiloso sem checkpoints, `zeroize` em memória, bloqueio de clipboard e redação `[REDACTED]` em logs. |
| **DA4** | Improper Cryptography | **Mitigado** | `rustls-tls` e `SHA-256` em streaming (nenhum algoritmo obsoleto como MD5/SHA-1). |
| **DA5** | Improper Authorization | **Mitigado** | Permissões `0700`/`0600`/`0755` estritas e rejeição de binários graváveis por grupo/outros. |
| **DA6** | Security Misconfiguration | **Mitigado** | `SetDefaultDllDirectories` + `SetDllDirectoryW("")` no Windows; priorização de `bin_dir` antes do `PATH`. |
| **DA7** | Insecure Communication | **Mitigado** | HTTPS obrigatório + allowlist de hosts em todos os hops de redirect. |
| **DA8** | Poor Code Quality | **Mitigado** | `strip`, `lto`, `panic=abort`, `overflow-checks=true`, RELRO/PIE/CFG/DEP/ASLR, `clippy -D warnings` e `SHA256SUMS.txt`. |
| **DA9** | Known Vulnerabilities | **Mitigado** | `rustsec/audit-check@v2` em CI a cada push/PR. |
| **DA10** | Insufficient Logging & Monitoring | **Mitigado** | Audit log JSONL local `security.log` com rotação e zero vazamento de transcrições. |

---

## 4. Verificação de Integridade das Releases (`SHA256SUMS.txt`)

- **Linux:**
  ```bash
  sha256sum -c SHA256SUMS.txt --ignore-missing
  ```
- **Windows (PowerShell):**
  ```powershell
  Get-FileHash .\sonora-windows-x64.exe -Algorithm SHA256
  ```
  Compare o hash retornado com a linha correspondente em `SHA256SUMS.txt`.

---

## 5. Recomendações Operacionais para a Câmara Municipal

1. **Sessões Secretas (RI Art. 98) e Reuniões Sigilosas de Honrarias (RI Art. 217 §2º):**
   - Ative o checkbox **Modo Sigiloso** antes de iniciar a transcrição.
   - Salve o arquivo final diretamente em pasta ou mídia criptografada de acesso restrito à Mesa Diretora.
2. **Estações Compartilhadas:**
   - Utilize contas individuais do sistema operacional (no Linux, o Sonora aplica permissões `0700`/`0600`/`0755`; no Windows, utilize perfis individuais e BitLocker quando disponível).
3. **Auditoria Local:**
   - Administradores de TI podem inspecionar `<pasta_de_dados>/config/security.log` para acompanhar verificações de integridade e bloqueios de URL/extração/executáveis sem expor conteúdo transcrito.
