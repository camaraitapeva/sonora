# Changelog

Todas as mudanças relevantes do **Sonora** são documentadas neste arquivo.

O formato segue [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/) e o projeto adota **SemVer `0.MINOR.PATCH`** até que a primeira versão consolidada (`1.0.0`) seja atingida:
- `0.1.x` (PATCH): correções de bugs, ajustes finos e endurecimento de segurança.
- `0.x.0` (MINOR): novas funcionalidades relevantes.
- `1.0.0`: reservada para quando o software estiver validado em uso real e consolidado.

## [0.2.2] - 2026-12-30

### Corrigido
- **Progresso final em `100%` (`Concluído`)**: adicionada a variante `PipelineStage::Completed` emitida ao fim de `process_single_file` com `realtime_factor`, levando a barra a `100%` (em verde esmeralda) e `Restante (ETA): 00:00:00` ao concluir o arquivo (em vez de permanecer em `98%` / `Exportando...`).
- **Botões do cabeçalho do relatório**: substituído `ui.horizontal_wrapped` por `ui.allocate_ui_with_layout` com largura fixa no cabeçalho do relatório em `src/ui/panels.rs`, garantindo que `Abrir pasta`, `Copiar relatório`, `Salvar TXT` e `Salvar JSON` fiquem sempre visíveis e alinhados à direita.
- **Pasta segura automática após bloqueio por Ransomware**: ao ocorrer `os error 5` / `PermissionDenied` na exportação, o Sonora agora altera automaticamente `output_dir` para a pasta segura (`data/transcricoes`) tanto para os próximos arquivos do mesmo lote quanto em `config/settings.json`, evitando repetir o aviso em transcrições futuras, e exibe mensagem mais clara confirmando o salvamento bem-sucedido.

## [0.2.1] - 2026-12-30

### Corrigido
- **Tipografia unificada (`sans-serif`)**: removidas todas as 31 chamadas `.monospace()` em `src/ui/panels.rs` e atualizado o comentário de documentação de `badge_text` em `src/ui/theme.rs`, padronizando toda a interface em uma única fonte proporcional (`sans-serif`).
- **Recorte dos seletores da barra lateral**: `Idioma do áudio` e `Modelo Whisper (.bin)` agora ficam empilhados abaixo dos respectivos rótulos e ocupam toda a largura disponível (`ui.available_width().max(180.0)`), eliminando o corte da seta `▾` em qualquer largura da barra lateral (`300..=520 px`).
- **Folga no editor de presets**: ampliada a reserva de largura de `preset_fields_grid` de `80.0` para `96.0 px` para evitar aperto nos rótulos em larguras estreitas.

## [0.2.0] - 2026-12-30

### Alterado
- **Refatoração completa da camada de UI (`egui-desktop-craft` - `src/ui/theme.rs`, `src/ui/panels.rs`, `src/ui/app.rs`):**
  - **Arquitetura de painéis acoplados nativos:** `TopBottomPanel::top("top_bar")`, `TopBottomPanel::bottom("status_bar")`, `SidePanel::left("config_sidebar")` redimensionável (`300..=520 px`, padrão `360 px`) para configurações, formatos, opções e editor de glossário, e `CentralPanel` para banners contextuais, fila de arquivos, execução/progresso e relatório técnico. `egui::Window` mantido apenas para o modal curto **Bibliotecas & Modelos**.
  - **Paleta neutra profunda e geometria nítida:** `#121316` base, `#181A1F` superfícies acopladas, `#0D0E10` inputs/wells, `#262930` bordas finas `1px`, `#2563EB` cor funcional única para foco/seleção/ação primária, cantos `CornerRadius::same(3)`/`4`, `Shadow::NONE` em janelas e espaçamento denso (`item_spacing = [6, 4]`, `button_padding = [8, 4]`).
  - **Tipografia monoespaçada e truncamento seguro:** `.monospace()` em versões, GPU/RAM, threads, índices da fila (`01.`), tamanhos, caminhos de arquivo, percentual da barra de progresso, `Decorrido`, `ETA`, fator de velocidade e valores do relatório; `Label::new(...).truncate()` em nomes e caminhos longos; `ScrollArea::vertical().auto_shrink([false, false])` na sidebar e na fila.
  - **Hierarquia clara de botões:** apenas 1 botão primário (`#2563EB`) por visão (**Iniciar transcrição** e **Baixar agora** no banner de dependências); demais ações são botões secundários neutros com borda `1px`.
  - **Preservação total do core e do estado:** zero alterações em `src/core/`, structs de estado e enums de ação.

## [0.1.9] - 2026-12-30

### Adicionado
- **Contingência automática para Proteção contra Ransomware (`os error 5`):** adicionados `AppPaths::fallback_exports_dir()` (`data/transcricoes`), `ExportError::is_permission_denied()` e campo retrocompatível `TranscriptionReport::export_fallback_notice` (também zerado no Modo Sigiloso). Quando a gravação na pasta de saída sofre `PermissionDenied`, o Sonora salva os arquivos na pasta de contingência fora das Pastas Controladas do Windows, registra `export_permission_denied_fallback` em `security.log`, conclui o job sem perder a transcrição e exibe um aviso âmbar no relatório.
- **Persistência da Pasta de saída (`src/core/settings.rs`, `src/ui/app.rs`):** `output_dir` passou a ser salvo em `config/settings.json` e restaurado ao reabrir o app (com validação `is_dir()`).
- **Guia de Proteção contra Ransomware (`README.md`):** passo a passo para liberar `sonora-windows-x64.exe` no *Acesso a Pastas Controladas* do Windows Defender.

### Corrigido
- **Contraste da barra de progresso e dos badges azuis (`src/ui/theme.rs`, `src/ui/panels.rs`):** criado `styled_progress_bar` com percentual branco em negrito sobre preenchimento azul (`#3B82F6`), ajustado `visuals.selection.stroke` para branco e clareado o texto dos badges azuis (ex.: `Processando`) para azul-celeste (`#93C5FD`).
- **Alinhamento vertical das linhas da fila (`src/ui/panels.rs`):** cada linha da fila agora usa altura fixa `CONTROL_HEIGHT` (`26 px`), `Layout::left_to_right(Align::Center)`, `centered_rich_label` e botões padronizados (`22 px`), alinhando índice, nome do arquivo, tamanho, badge `Processando` e controles.

## [0.1.8] - 2026-12-30

### Adicionado
- **Compatibilidade CUDA por versão do driver (`src/core/types.rs`, `src/core/hardware.rs`, `src/core/dependencies.rs`):** detecta a versão máxima de CUDA suportada pelo driver NVIDIA via `nvidia-smi` (`CUDA Version: X.Y`), exibe no badge do cabeçalho (ex.: `GPU CUDA 12.2: ...`) e filtra automaticamente o pacote `whisper.cpp` compatível (`cuda-11.8.0` para drivers `< 12.4`, `cuda-12.4.0` para drivers `12.4+`, `11.8.0` por padrão se versão desconhecida, ou `whisper-bin-x64.zip` se driver `< 11.8`).
- **Fallback automático para CPU (`-ng`) em runtime (`src/core/whisper.rs`, `src/core/pipeline.rs`):** adicionado detector `is_gpu_runtime_error`; se ocorrer falha de GPU/CUDA durante a transcrição (ex.: `the provided PTX was compiled with an unsupported toolchain`, `out of memory`, erro Vulkan), o bloco atual é reexecutado automaticamente em CPU (`-ng`) sem abortar a fila, registrando o evento em `security.log` e o backend efetivo no relatório final.
- **Botão "Reinstalar motor" (`src/core/dependencies.rs`, `src/ui/`):** disponível na janela **Bibliotecas & Modelos** para remover apenas os arquivos do motor `whisper.cpp` (preservando FFmpeg, modelos GGML e ONNX Runtime) e baixar novamente a build compatível em 1 clique.
- **Verificador de atualizações sob demanda (`src/core/dependencies.rs`, `src/ui/`):** botão discreto **Verificar atualizações** no rodapé (zero tráfego de rede automático na inicialização), comparando versões SemVer via `https://api.github.com/repos/camaraitapeva/sonora/releases/latest` com validação HTTPS + allowlist + anti-*Open Redirect* e exibindo banner no topo com botão **Abrir download no GitHub** quando houver release mais recente.

### Alterado
- **Reutilização de cliente HTTP seguro (`src/core/dependencies.rs`):** extraído `build_secure_http_client` compartilhado entre o downloader de dependências e o verificador de atualizações.

## [0.1.7] - 2026-12-30

### Corrigido
- **Extração de `whisper.cpp` CUDA (`src/core/dependencies.rs`):** aplicados tetos anti-*Zip Bomb* diferenciados via `whisper_extraction_limits(backend)` (`1.5 GB`/arquivo e `4.0 GB`/pacote exclusivamente para `ComputeBackend::Cuda`, mantendo `512 MB`/arquivo e `1.2 GB`/pacote para `FFmpeg`, `ONNX Runtime`, `CPU` e `Vulkan`), resolvendo a falha ao extrair `whisper-bin-win-cuda-12.4.0-x64.zip` (~701 MB compactado).
- **Alinhamento vertical e padding da GUI (`src/ui/panels.rs`, `src/ui/theme.rs`):**
  - **Cabeçalho superior:** nivelados `SONORA`, badges (`v0.1.7`, `GPU`, `RAM`) e bloco direito (`Recursos:`, combos, `Bibliotecas & Modelos`, `Idioma:`) na mesma altura (`BUTTON_HEIGHT = 28 px`) sem `horizontal_wrapped` no modo largo.
  - **`Arquivos e Fila`:** título centralizado verticalmente na altura dos botões (`28 px`, padding `12x5`) com espaçamento antes e depois de `Saída:`.
  - **`Preset de Glossário:`:** rótulo centralizado e botões `Novo`/`Salvar`/`Duplicar`/`Excluir`/`Restaurar padrões` promovidos de `small_button` para altura uniforme (`26 px`, padding `10x4`) alinhados ao `ComboBox`.
  - **Editor de glossário:** adicionado padding interno (`Margin::symmetric(8, 6)`) em todos os `TextEdit` (`Nome:`, `Descrição:` e multilinha), rótulos centralizados em `28 px`, espaçamento entre linhas e expansão dinâmica do campo `Descrição:` (`available_width()`) para evitar cortes no texto.
  - **Execução, relatório e rodapé:** botões padronizados (`30 px` na execução e `28 px` no relatório) e rodapé fixado em `32 px` com alinhamento central ao logo da Câmara.

### Alterado
- **Rótulo e diagnóstico de pacotes (`src/core/dependencies.rs`):** tamanho aproximado de CUDA atualizado de `~280 MB` para `~700 MB`; mensagem de erro de `copy_limited` agora exibe o nome do arquivo e o limite formatado (`format_bytes`).
- **Padding dos badges (`src/ui/theme.rs`):** ajustado de `(9, 3)` para `(10, 4)` para proporção consistente com os controles.
- **Documentação de segurança (`docs/SECURITY_ANALYSIS.md`):** atualizada a linha **V12** com os tetos diferenciados para CUDA.

## [0.1.6] - 2026-12-29

### Corrigido
- **Download de modelos do Hugging Face (`src/core/security.rs`):** liberados os sufixos oficiais de CDN regional **`.cdn.hf.co`** e **`.xethub.hf.co`** (ex.: `us.gcp.cdn.hf.co`), corrigindo o bloqueio de redirect ao baixar `ggml-*.bin` e mantendo proteção estrita anti-spoofing por limite de ponto (`host.len() > suffix.len()`), HTTPS obrigatório e bloqueio de credenciais embutidas.
- **Diagnóstico de erros de redirect/rede (`src/core/dependencies.rs`):** adicionado `format_reqwest_error`, percorrendo a cadeia `Error::source()` para exibir o motivo exato da falha na interface em vez de apenas `error following redirect for url (...)`.

## [0.1.5] - 2026-12-29

### Corrigido
- **Download do `whisper.cpp` no Windows / releases source-only (`src/core/dependencies.rs`):** `WHISPER_RELEASES_API` agora consulta as últimas 15 releases (`/releases?per_page=15`) e `select_whisper_asset_from_releases` ignora rascunhos e tags sem binários anexados (como `v1.9.6`), encontrando automaticamente os binários oficiais na release anterior (ex.: `b5907`). Para Windows com GPU Vulkan sem build Vulkan oficial publicada, faz fallback transparente para `whisper-bin-x64.zip`.
- **Alinhamento vertical dos badges no cabeçalho (`src/ui/panels.rs`):** removido o `ui.horizontal` interno de `render_header_title` e o `ui.horizontal_wrapped` aninhado em volta de `render_header_badges` no modo largo, colocando `SONORA`, o badge de versão (`v0.1.5`), `GPU` e `RAM` exatamente no mesmo eixo horizontal (`Align::Center`).

### Alterado
- **Seleção de CUDA mais recente (`src/core/dependencies.rs`):** quando há múltiplos pacotes CUDA compatíveis na mesma release (ex.: `11.8.0` e `12.4.0`), `select_whisper_release_asset` prioriza `cuda-12` (`cublas-12`) sobre versões anteriores.
- **Detalhe de dependência Windows/Vulkan (`src/core/dependencies.rs`):** mantém o badge mostrando o hardware detectado (`GPU Vulkan`) e informa na janela de **Bibliotecas e modelos** que usará build Vulkan oficial ou pacote x64 padrão (CPU) caso não haja build Vulkan separada.

## [0.1.4] - 2026-12-29

### Corrigido
- **Maximização inicial no Windows (`src/ui/app.rs`):** removido `.with_maximized(true)` do `ViewportBuilder` (que abria a janela em `1100x660` com o botão "Restaurar" já ativo) e substituído por `ViewportCommand::Maximized(true)` enviado uma única vez no primeiro frame após a criação da janela nativa.
- **Alinhamento vertical dos rótulos do cabeçalho (`src/ui/panels.rs`):** adicionado helper `centered_label` com altura fixa (`HEADER_CONTROL_HEIGHT = 26 px`) aplicado a `Recursos:` e `Idioma:`, eliminando o desalinhamento de `Recursos:` em relação ao `ComboBox`.
- **Logo da Câmara diretamente no fundo escuro (`src/ui/panels.rs`):** removido o `Frame` claro (`render_camara_logo_pill` substituído por `render_camara_logo`), eliminando o pill claro no rodapé e a barra branca horizontal no loader.

### Alterado
- **Espaçamento da seção de formatos e opções (`src/ui/panels.rs`):** ampliado o respiro vertical entre o rótulo de formatos de saída e as 3 linhas de checkboxes (`add_space(6.0)`/`add_space(8.0)` e `item_spacing = [12, 8]`).
- **Tamanho do logo da Câmara (`src/ui/panels.rs`):** aumentado em `+5 px` no loader (`42 px` -> `47 px`) e ajustado para `32 px` no rodapé, mantendo o texto discreto `Câmara Municipal de Itapeva` ao lado.
- **Subtítulo movido para o rodapé (`src/ui/panels.rs`):** removido do cabeçalho superior e exibido como `Sonora v0.1.4 - Transcrição local de reuniões de comissão e sessões ordinárias` (e equivalente em EN-US) no canto inferior esquerdo.
- **Metadados "About" no GitHub:** adicionadas descrição bilíngue (PT-BR / EN), website oficial (`https://www.itapeva.sp.leg.br`) e tópicos no repositório `camaraitapeva/sonora`.

## [0.1.3] - 2026-12-29

### Adicionado
- **Ícone oficial do Sonora:** gerados `assets/sonora.png` (256x256 RGBA) e `assets/sonora.ico` (7 resoluções: 16 a 256), substituindo o ícone padrão `"e"` do `eframe` na janela (Windows e Linux) e no executável `.exe` (`build.rs` + `winresource`).
- **Metadados PE `VERSIONINFO` (Windows):** `ProductName`, `FileDescription`, `CompanyName` (*Câmara Municipal de Itapeva*), `LegalCopyright` e `OriginalFilename` embutidos no executável.
- **Loader (splash screen) inicial assíncrono:** detecção de hardware e verificação de dependências movidas para thread em background, abrindo a janela imediatamente com ícone, spinner animado, status bilíngue e logo institucional.
- **Logo da Câmara Municipal de Itapeva:** adicionado `assets/logo_camara.png` no rodapé discreto da interface e na tela de carregamento inicial.
- **Assinatura Authenticode opcional no CI:** etapa condicional `signtool` com timestamp DigiCert em `.github/workflows/release.yml` (ativada automaticamente quando os secrets `WINDOWS_CERT_PFX_BASE64` e `WINDOWS_CERT_PASSWORD` forem configurados).
- **Guia do Windows SmartScreen no `README.md`:** ícone oficial no topo e instruções de verificação `SHA256SUMS.txt`, `Unblock-File` e opções de assinatura digital.

### Corrigido
- **Layout responsivo para `1366x768`:** janela abre maximizada por padrão (restaurada `1100x660`, mínima `760x580`); cabeçalho e banner de dependências agora mantêm 1 linha acima de `1200 px` e quebram em 2 linhas organizadas abaixo disso, eliminando sobreposições.
- **Alinhamento vertical no canto superior direito:** altura uniforme (`26 px`) aplicada aos combos e botões de controle.
- **Padronização tipográfica:** todas as 52 ocorrências de travessão (`—`) em `src/` e `build.rs` foram substituídas por traço (`-`).

## [0.1.2] - 2026-12-29

### Segurança
- **Atualização do crate `zip` para `v9.10.1`** em `Cargo.toml` (adaptando `entry.name()` em `src/core/dependencies.rs` para `Result`), eliminando todas as vulnerabilidades diretas reportadas pelo `cargo-audit`.
- **Exceções temporárias documentadas em `.cargo/audit.toml`** para os 8 advisories transitivos de `docx-rs 0.4.22 -> zip 8.6.0` (inalcançáveis, pois `docx-rs` é usado exclusivamente para escrita de `.docx`).

### CI/CD e Releases
- **Auditoria mais rápida e sem erro `403`:** substituição de `rustsec/audit-check@v2` por `taiki-e/install-action@cargo-audit` + `cargo audit`, mantendo `permissions: contents: read`.
- **Notas completas nas Releases:** workflow agora extrai automaticamente a seção correspondente do `CHANGELOG.md` para o corpo da GitHub Release (`body_path`) e mantém `generate_release_notes: true` com o comparativo completo de commits.

## [0.1.1] - 2026-12-29

### Alterado
- **Licença:** substituição da licença dupla `MIT OR Apache-2.0` pela **PolyForm Noncommercial License 1.0.0** ([LICENSE.md](LICENSE.md)), permitindo uso e modificação para fins não comerciais (incluindo órgãos públicos) e proibindo venda ou exploração comercial sem autorização.
- **Titularidade:** `Required Notice` atualizado para **Câmara Municipal de Itapeva (`@camaraitapeva`) e Thiago Lima (`@camaraitapevatl`)**.
- **Documentação:** `README.md` e `Cargo.toml` (`license-file = "LICENSE.md"`) atualizados para refletir a nova licença e a versão `v0.1.1`.

## [0.1.0] - 2026-12-29

### Adicionado
- **Aplicativo desktop nativo (Windows e Linux)** em Rust (`egui` / `eframe`) com interface gráfica para seleção e fila em lote de arquivos de áudio/vídeo.
- **Extração e normalização de áudio** via `ffmpeg`/`ffprobe` em WAV 16 kHz mono com filtros `highpass=80`, `lowpass=7500` e `loudnorm` (EBU R128).
- **Transcrição local via `whisper-cli`** com detecção automática de hardware (CUDA, Vulkan e CPU), perfis de uso de recursos (*Leve*, *Equilibrado*, *Máximo*), prioridade reduzida de subprocesso, barra de progresso, ETA e relatório final (`.txt`/`.json`).
- **Gerenciador automático de dependências** com download HTTPS resumível (`Range`) de `ffmpeg`/`ffprobe`, `whisper-cli`, modelos `ggml-*.bin` e pacote opcional de diarização ONNX.
- **Checkpoints incrementais atômicos** para retomada segura de transcrições longas.
- **Exportação multi-formato**: TXT corrido (padrão), TXT com timestamps, SRT, VTT, Markdown e DOCX.
- **Especialização Câmara Municipal de Itapeva/SP**: 10 presets oficiais (Sessão Ordinária, Extraordinária/Solene, CEI/Processante e 7 Comissões Permanentes do RI Art. 35), normalizador toponímico opcional das 82 localidades urbanas/rurais e detector heurístico opcional de 8 fases regimentais.
- **Internacionalização (i18n)** completa da interface em **Português (PT-BR)** e **Inglês (EN-US)**, independente do idioma de transcrição.
- **Versionamento dinâmico**: exibição da versão (`v0.1.0`) no cabeçalho da UI, no título da janela, no relatório final e no `User-Agent` via `CARGO_PKG_VERSION`.

### Segurança
- Conformidade documentada em [SECURITY.md](SECURITY.md) e [docs/SECURITY_ANALYSIS.md](docs/SECURITY_ANALYSIS.md) cobrindo **OWASP ASVS Nível 2**, **OWASP TCASVS v5.0**, **DASVS** e **OWASP Desktop App Security Top 10**.
- **HTTPS estrito + allowlist de domínios** em todos os hops de redirect, proteção anti-symlink e anti-*Zip Bomb* na extração, `safe_cli_path` (anti-*Argument Injection*), `sanitize_file_stem` (anti-traversal e nomes reservados Windows) e tetos de leitura JSON.
- **Hardening desktop**: `[profile.release]` (`strip`, `lto = "thin"`, `panic = "abort"`, `overflow-checks = true`), flags de linker (Full RELRO + PIE no Linux; CFG + ASLR 64-bit + DEP no Windows), `SetDefaultDllDirectories`/`SetDllDirectoryW("")` no Windows, `verify_local_executable_safety`, `IntegrityManifest` SHA-256 local e `config/security.log` JSONL sanitizado com rotação em `2 MB`.
- **Modo Sigiloso** (*Confidential Mode* para Sessões Secretas — RI Art. 98 / Art. 217 §2º): desativa checkpoints em disco, remove temporários via RAII (`TempDirGuard`), zera buffers sensíveis em memória (`zeroize`), bloqueia cópia para a área de transferência do SO e redige detalhes em `security.log`.
- **CI/CD**: `.github/workflows/release.yml` com `clippy -D warnings`, `cargo test --lib`, `rustsec/audit-check@v2`, validação de tag vs `Cargo.toml`, geração de `SHA256SUMS.txt` e notas automáticas na GitHub Release.
