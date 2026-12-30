<p align="center">
  <img src="assets/sonora.png" alt="Ícone do Sonora" width="112" />
</p>

# Sonora

Transcritor desktop nativo multiplataforma (**Windows** e **Linux**) em **Rust (`egui` / `eframe`)** para reuniões de comissão e sessões ordinárias, com processamento **100% local**, aceleração por GPU (**CUDA** / **Vulkan**) ou **CPU**, e foco em privacidade e segurança.

> **Versão atual:** `v0.2.2` — desenvolvimento ativo em esquema **SemVer `0.MINOR.PATCH`** até a consolidação da `1.0.0`. Consulte o [CHANGELOG.md](CHANGELOG.md).

---

## Principais Recursos

- **100% local e offline:** nenhum áudio, vídeo ou texto transcrito é enviado para serviços em nuvem.
- **Extração e regulagem automática de áudio:** converte vídeos e áudios (`MP4`, `MKV`, `MOV`, `MP3`, `WAV`, `M4A`, `OGG`, `FLAC`, etc.) para WAV 16 kHz mono com filtros `highpass=80`, `lowpass=7500` e `loudnorm` (EBU R128).
- **Motor `whisper.cpp` com aceleração automática:** detecta **CUDA**, **Vulkan** ou **CPU** e oferece perfis de uso de recursos (*Leve ~35%*, *Equilibrado ~60%*, *Máximo ~85%*) para não monopolizar o computador.
- **Gerenciador automático de dependências:** baixa sob demanda (via HTTPS resumível) o `ffmpeg`/`ffprobe`, `whisper-cli`, modelos `ggml-*.bin` e o pacote opcional de diarização ONNX.
- **Interface bilíngue:** suporte completo a **Português (PT-BR)** e **Inglês (EN-US)**, independente do idioma de transcrição.
- **Fila em lote, ETA e relatório final:** exibe progresso em tempo real, tempo restante estimado e gera relatório técnico (`.txt` / `.json`).
- **Exportação multi-formato:** TXT corrido *(padrão)*, TXT com timestamps, SRT, VTT, Markdown e DOCX.
- **Checkpoints incrementais:** retomada automática em caso de interrupção.
- **Especialização Câmara Municipal de Itapeva/SP:** 10 presets oficiais (Sessão Ordinária, Extraordinária/Solene, CEI/Processante e 7 Comissões Permanentes do RI Art. 35), normalizador toponímico opcional das 82 localidades urbanas/rurais e detector heurístico opcional de 8 fases regimentais.
- **Modo Sigiloso (*Confidential Mode*):** voltado a sessões secretas (ex.: RI Art. 98 / Art. 217 §2º), desativa checkpoints em disco, remove temporários via RAII, zera buffers sensíveis em memória (`zeroize`), bloqueia cópia para a área de transferência e redige detalhes em `config/security.log`.

---

## Download e Verificação de Integridade

Baixe os binários prontos para uso na aba [**Releases**](https://github.com/camaraitapeva/sonora/releases):

- **Windows (x64):** `sonora-windows-x64.exe`
- **Linux (x64):** `sonora-linux-x64`
- **Checksums:** `SHA256SUMS.txt`

### Verificar integridade (SHA-256)

**Linux:**
```bash
sha256sum -c SHA256SUMS.txt --ignore-missing
chmod +x sonora-linux-x64
./sonora-linux-x64
```

**Windows (PowerShell):**
```powershell
Get-FileHash .\sonora-windows-x64.exe -Algorithm SHA256
```
Compare o hash exibido com a linha correspondente em `SHA256SUMS.txt`.

### Aviso do Windows SmartScreen

O Windows Defender SmartScreen pode exibir *"O Windows protegeu o computador"* em executáveis novos baixados da internet que ainda não possuem **assinatura digital Authenticode** de uma Autoridade Certificadora comercial (ou reputação acumulada junto à Microsoft). Isso **não** significa que o arquivo contenha vírus.

1. **Valide primeiro** que o arquivo foi baixado desta página oficial e que o hash **SHA-256** confere com `SHA256SUMS.txt`.
2. **Para executar no Windows:** clique em **Mais informações → Executar assim mesmo**, ou remova a marca de download da internet via PowerShell:
   ```powershell
   Unblock-File .\sonora-windows-x64.exe
   ```
3. **Para eliminar o aviso definitivamente:**
   - **Assinatura automática no GitHub Actions:** configure os secrets `WINDOWS_CERT_PFX_BASE64` (certificado Code Signing `.pfx` em Base64) e `WINDOWS_CERT_PASSWORD` em *Settings → Secrets and variables → Actions* — o workflow assinará automaticamente o `.exe` com `signtool` e timestamp DigiCert.
   - **Alternativas:** utilizar *Azure Trusted Signing*, instalar um certificado interno via GPO/AD nas estações da Câmara Municipal, ou submeter o executável para análise em [Microsoft Security Intelligence](https://www.microsoft.com/en-us/wdsi/filesubmission).

### Proteção contra Ransomware (Acesso a Pastas Controladas)

Se o **Acesso a Pastas Controladas** do Windows Defender estiver ativo, ele pode bloquear a gravação em `Documentos`, `Área de Trabalho`, `Vídeos` ou `OneDrive` (`os error 5`). A partir da `v0.1.9`, o Sonora **salva automaticamente os arquivos na pasta segura de contingência** (`%LOCALAPPDATA%\Sonora\Sonora\data\transcricoes`) para você nunca perder uma transcrição, exibindo um aviso no relatório final.

Para gravar diretamente na pasta de origem:
1. Abra **Segurança do Windows → Proteção contra vírus e ameaças → Gerenciar proteção contra ransomware**.
2. Clique em **Permitir um app através do Acesso a pastas controladas → Adicionar app permitido → Procurar todos os apps**.
3. Selecione o executável `sonora-windows-x64.exe` (ou escolha uma **Pasta de saída...** fora das pastas controladas, que agora fica salva em `settings.json`).

---

## Compilar a partir do Código-Fonte

Requisitos: **Rust (stable)** via `rustup`. No Linux, instale também os pacotes de desenvolvimento gráfico:

```bash
# Ubuntu / Debian
sudo apt-get install -y --no-install-recommends \
  libx11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libxkbcommon-dev libwayland-dev libfontconfig1-dev libgl1-mesa-dev pkg-config

git clone https://github.com/camaraitapeva/sonora.git
cd sonora
cargo test --lib
cargo build --release
```

O binário otimizado e endurecido será gerado em `target/release/sonora` (ou `target/release/sonora.exe` no Windows).

---

## Segurança e Privacidade

O Sonora segue controles documentados para **OWASP ASVS Nível 2**, **OWASP TCASVS v5.0**, **DASVS** e **OWASP Desktop App Security Top 10**:

- Política de segurança e reporte de vulnerabilidades: [SECURITY.md](SECURITY.md)
- Matriz técnica detalhada de controles: [docs/SECURITY_ANALYSIS.md](docs/SECURITY_ANALYSIS.md)

---

## Manutenção e Licença

Este repositório oficial é mantido por **Câmara Municipal de Itapeva (`@camaraitapeva`)** e **Thiago Lima (`@camaraitapevatl`)**. Qualquer pessoa pode baixar, estudar e modificar o código para **fins não comerciais** (uso pessoal, educacional ou em órgãos públicos sem fins lucrativos), **sendo proibida a venda ou exploração comercial** sem autorização prévia dos titulares.

Distribuído sob a licença **[PolyForm Noncommercial License 1.0.0](LICENSE.md)** (`PolyForm-Noncommercial-1.0.0`).
