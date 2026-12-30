use crate::core::report::TranscriptionReport;
use crate::core::types::TranscriptSegment;
use chrono::Utc;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use thiserror::Error;
use zeroize::Zeroize;

/// Limites máximos de leitura de arquivos JSON para prevenir DoS por exaustão de memória (ASVS V5/V12).
pub const MAX_SETTINGS_JSON_BYTES: u64 = 1024 * 1024; // 1 MB
pub const MAX_PRESETS_JSON_BYTES: u64 = 5 * 1024 * 1024; // 5 MB
pub const MAX_TRANSCRIPT_JSON_BYTES: u64 = 50 * 1024 * 1024; // 50 MB
/// Tamanho máximo do log local de auditoria antes de rotacionar para `.1` (DASVS V9 / DA10).
pub const MAX_SECURITY_LOG_BYTES: u64 = 2 * 1024 * 1024; // 2 MB

static CONFIDENTIAL_LOGGING: AtomicBool = AtomicBool::new(false);

/// Domínios oficiais autorizados para downloads e redirects automáticos (ASVS V9/V14).
const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
    "github.com",
    "api.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "huggingface.co",
    "cdn-lfs.hf.co",
    "cdn-lfs-us-1.hf.co",
    "cdn-lfs-eu-1.hf.co",
    "cas-bridge.xethub.hf.co",
];

/// Sufixos oficiais de CDN regional do Hugging Face (sempre com limite de ponto à esquerda).
const ALLOWED_DOWNLOAD_HOST_SUFFIXES: &[&str] = &[".cdn.hf.co", ".xethub.hf.co"];

/// Nomes de dispositivos reservados no Windows (ASVS V12).
const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

#[derive(Debug, Error)]
pub enum SecurityError {
    #[error("URL inválida para download: {0}")]
    InvalidUrl(String),
    #[error("Protocolo inseguro bloqueado (apenas HTTPS é permitido): {0}")]
    InsecureScheme(String),
    #[error("Host não autorizado na política de segurança: {0}")]
    UntrustedHost(String),
    #[error("Falha de verificação de integridade SHA-256 (esperado {expected}, obtido {actual}).")]
    HashMismatch { expected: String, actual: String },
    #[error("Executável ou biblioteca local inseguro bloqueado: {0}")]
    UnsafeExecutable(String),
    #[error("Erro de E/S na verificação de segurança: {0}")]
    Io(#[from] io::Error),
}

/// Valida que a URL usa estritamente HTTPS e pertence à allowlist oficial (sem credenciais embutidas).
pub fn validate_download_url(raw_url: &str) -> Result<Url, SecurityError> {
    let parsed = Url::parse(raw_url).map_err(|_| SecurityError::InvalidUrl(raw_url.to_string()))?;
    if parsed.scheme() != "https" {
        return Err(SecurityError::InsecureScheme(raw_url.to_string()));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(SecurityError::InvalidUrl(
            "Credenciais embutidas em URL não são permitidas.".to_string(),
        ));
    }
    let host = parsed
        .host_str()
        .map(|h| h.to_ascii_lowercase())
        .ok_or_else(|| SecurityError::InvalidUrl(raw_url.to_string()))?;

    let allowed = ALLOWED_DOWNLOAD_HOSTS.iter().any(|&h| h == host)
        || ALLOWED_DOWNLOAD_HOST_SUFFIXES
            .iter()
            .any(|&suffix| host.ends_with(suffix) && host.len() > suffix.len());
    if !allowed {
        return Err(SecurityError::UntrustedHost(host));
    }
    Ok(parsed)
}

/// Protege contra Argument Injection (ASVS V5): garante que caminhos passados a `ffmpeg`/`whisper-cli`
/// nunca comecem com `-` (resolvendo para caminho canônico ou prefixando `./`).
pub fn safe_cli_path(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    let raw = path.to_string_lossy();
    if raw.starts_with('-') {
        PathBuf::from(".").join(path)
    } else {
        path.to_path_buf()
    }
}

/// Sanitiza um nome base (`stem`) de arquivo de saída contra path traversal, caracteres de controle
/// e nomes reservados no Windows (ASVS V5/V12).
pub fn sanitize_file_stem(raw: &str) -> String {
    let mut cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    while cleaned.contains("..") {
        cleaned = cleaned.replace("..", "_");
    }
    let trimmed = cleaned.trim().trim_matches(['.', '_']);
    if trimmed.is_empty() || !trimmed.chars().any(char::is_alphanumeric) {
        return "transcricao".to_string();
    }
    let upper = trimmed.to_ascii_uppercase();
    if WINDOWS_RESERVED_NAMES.contains(&upper.as_str()) {
        format!("{}_arquivo", trimmed)
    } else {
        trimmed.to_string()
    }
}

/// Lê um arquivo de texto garantindo teto de bytes para evitar exaustão de memória (ASVS V5/V12).
pub fn read_to_string_limited(path: &Path, max_bytes: u64) -> io::Result<String> {
    let meta = fs::metadata(path)?;
    if meta.len() > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "Arquivo excede o limite de segurança ({} > {} bytes).",
                meta.len(),
                max_bytes
            ),
        ));
    }
    let file = File::open(path)?;
    let mut buf = String::new();
    file.take(max_bytes + 1).read_to_string(&mut buf)?;
    if buf.len() as u64 > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Conteúdo lido excedeu o limite de segurança.",
        ));
    }
    Ok(buf)
}

/// Calcula o SHA-256 de um arquivo em streaming (buffer 64 KB) e valida contra o hash esperado.
pub fn compute_file_sha256(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<(), SecurityError> {
    let actual = compute_file_sha256(path)?;
    let expected = expected_hex.trim().to_ascii_lowercase();
    if actual != expected {
        return Err(SecurityError::HashMismatch { expected, actual });
    }
    Ok(())
}

/// Restringe permissões de diretórios internos para `0700` em sistemas Unix (ASVS V4/V8).
#[cfg(unix)]
pub fn restrict_dir_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
pub fn restrict_dir_permissions(_path: &Path) {}

/// Restringe permissões de arquivos sensíveis para `0600` em sistemas Unix (ASVS V4/V8).
#[cfg(unix)]
pub fn restrict_file_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
pub fn restrict_file_permissions(_path: &Path) {}

/// Guard RAII que garante a remoção do diretório temporário de trabalho em sucesso, erro ou cancelamento (ASVS V8).
pub struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if self.path.exists() {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

/// Remove o diretório de trabalho atual (CWD) da ordem de busca de DLLs no Windows,
/// mitigando ataques de DLL Hijacking / Planting (TCASVS V2 · DASVS V11 · DA6).
pub fn harden_process_environment() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::LibraryLoader::{
            SetDefaultDllDirectories, SetDllDirectoryW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        };
        let empty_dir: [u16; 1] = [0];
        // SAFETY: APIs Win32 sem estado compartilhado de Rust; ponteiro nulo-terminado válido na stack.
        unsafe {
            SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS);
            SetDllDirectoryW(empty_dir.as_ptr());
        }
    }
}

/// Verifica que um executável ou biblioteca local é um arquivo regular (não symlink) e,
/// no Unix, não é gravável por grupo ou outros usuários (DASVS V10/V11 · DA5/DA6).
pub fn verify_local_executable_safety(path: &Path) -> Result<(), SecurityError> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Err(SecurityError::UnsafeExecutable(format!(
            "Symlink não permitido para executável/biblioteca: {}",
            path.display()
        )));
    }
    if !meta.file_type().is_file() {
        return Err(SecurityError::UnsafeExecutable(format!(
            "Caminho não é arquivo regular: {}",
            path.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode();
        if mode & 0o022 != 0 {
            return Err(SecurityError::UnsafeExecutable(format!(
                "Permissões inseguras ({:o}, gravável por grupo/outros): {}",
                mode & 0o777,
                path.display()
            )));
        }
    }
    Ok(())
}

/// Manifesto local de integridade SHA-256 dos binários, bibliotecas e modelos gerenciados pelo Sonora.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IntegrityManifest {
    pub entries: BTreeMap<String, String>,
}

impl IntegrityManifest {
    pub fn load(path: &Path) -> Self {
        read_to_string_limited(path, MAX_SETTINGS_JSON_BYTES)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_atomic(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
            restrict_dir_permissions(parent);
        }
        let tmp = path.with_extension("json.tmp");
        let payload = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        fs::write(&tmp, payload)?;
        restrict_file_permissions(&tmp);
        fs::rename(tmp, path)?;
        restrict_file_permissions(path);
        Ok(())
    }

    pub fn record(&mut self, file_path: &Path) -> Result<String, SecurityError> {
        let key = manifest_key(file_path);
        let hash = compute_file_sha256(file_path)?;
        self.entries.insert(key, hash.clone());
        Ok(hash)
    }

    /// Retorna `Ok(Some(hash))` se o arquivo constar no manifesto e bater; `Ok(None)` se não registrado.
    pub fn verify(&self, file_path: &Path) -> Result<Option<String>, SecurityError> {
        let key = manifest_key(file_path);
        let Some(expected) = self.entries.get(&key) else {
            return Ok(None);
        };
        verify_file_sha256(file_path, expected)?;
        Ok(Some(expected.clone()))
    }
}

fn manifest_key(path: &Path) -> String {
    fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_string()
}

/// Ponto único de validação de executável/biblioteca gerenciada pelo Sonora:
/// valida permissões/symlink e confere o SHA-256 registrado no manifesto local.
pub fn verify_managed_binary(
    data_root: &Path,
    manifest_path: &Path,
    target: &Path,
) -> Result<(), SecurityError> {
    if let Err(err) = verify_local_executable_safety(target) {
        log_security_event(
            data_root,
            "unsafe_executable_blocked",
            SecuritySeverity::Critical,
            &err.to_string(),
        );
        return Err(err);
    }
    let manifest = IntegrityManifest::load(manifest_path);
    if let Err(err) = manifest.verify(target) {
        log_security_event(
            data_root,
            "integrity_violation",
            SecuritySeverity::Critical,
            &format!("{}: {}", target.display(), err),
        );
        return Err(err);
    }
    Ok(())
}

/// Registra (ou atualiza) o SHA-256 de um arquivo recém-instalado no manifesto local e audita.
pub fn record_managed_artifact(data_root: &Path, manifest_path: &Path, target: &Path) {
    if !target.is_file() {
        return;
    }
    let mut manifest = IntegrityManifest::load(manifest_path);
    if let Ok(hash) = manifest.record(target) {
        let _ = manifest.save_atomic(manifest_path);
        let short = &hash[..hash.len().min(12)];
        let name = target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("artifact");
        log_security_event(
            data_root,
            "dependency_verified",
            SecuritySeverity::Info,
            &format!("{} sha256={}...", name, short),
        );
    }
}

/// Sobrescreve texto e rótulo de orador de um segmento em memória (TCASVS V3 · DASVS V4 · DA3).
pub fn zeroize_segment(seg: &mut TranscriptSegment) {
    seg.text.zeroize();
    if let Some(sp) = seg.speaker.as_mut() {
        sp.zeroize();
    }
    seg.speaker = None;
}

/// Zera todos os segmentos em memória e esvazia o vetor.
pub fn zeroize_segments(segments: &mut Vec<TranscriptSegment>) {
    for seg in segments.iter_mut() {
        zeroize_segment(seg);
    }
    segments.clear();
}

/// Zera campos textuais e caminhos potencialmente sensíveis de um relatório em memória.
pub fn zeroize_report(report: &mut TranscriptionReport) {
    report.source_file.zeroize();
    for path in &mut report.output_files {
        let owned = std::mem::take(path);
        let mut bytes = owned.into_os_string().into_encoded_bytes();
        bytes.zeroize();
    }
    if let Some(notice) = report.export_fallback_notice.as_mut() {
        notice.zeroize();
    }
    report.export_fallback_notice = None;
    report.output_files.clear();
}

/// Severidade dos eventos gravados em `security.log` (DASVS V9 · DA10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SecuritySeverity {
    Info,
    Warning,
    Critical,
}

#[derive(Debug, Serialize)]
struct SecurityLogEntry {
    ts: String,
    severity: SecuritySeverity,
    event: String,
    detail: String,
}

/// Ativa ou desativa a redação automática de detalhes sensíveis no `security.log`.
pub fn set_confidential_logging(enabled: bool) {
    CONFIDENTIAL_LOGGING.store(enabled, Ordering::Relaxed);
}

fn sanitize_log_field(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .chars()
        .take(512)
        .collect()
}

/// Registra um evento sanitizado em `<data_root>/config/security.log`.
pub fn log_security_event(
    data_root: &Path,
    event: &str,
    severity: SecuritySeverity,
    detail: &str,
) {
    let log_path = data_root.join("config").join("security.log");
    let redact = CONFIDENTIAL_LOGGING.load(Ordering::Relaxed);
    log_security_event_to_with_limit(
        &log_path,
        event,
        severity,
        detail,
        redact,
        MAX_SECURITY_LOG_BYTES,
    );
}

/// Grava entrada JSONL sanitizada em `log_path` com rotação automática e permissão `0600`.
pub fn log_security_event_to_with_limit(
    log_path: &Path,
    event: &str,
    severity: SecuritySeverity,
    detail: &str,
    redact_detail: bool,
    max_bytes: u64,
) {
    if let Some(parent) = log_path.parent() {
        let _ = fs::create_dir_all(parent);
        restrict_dir_permissions(parent);
    }
    if let Ok(meta) = fs::metadata(log_path) {
        if meta.len() >= max_bytes {
            let rotated = log_path.with_extension("log.1");
            let _ = fs::rename(log_path, rotated);
        }
    }
    let clean_event = sanitize_log_field(event);
    let clean_detail = if redact_detail {
        "[REDACTED]".to_string()
    } else {
        sanitize_log_field(detail)
    };
    let entry = SecurityLogEntry {
        ts: Utc::now().to_rfc3339(),
        severity,
        event: clean_event,
        detail: clean_detail,
    };
    let Ok(line) = serde_json::to_string(&entry) else {
        return;
    };
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = writeln!(file, "{}", line);
        restrict_file_permissions(log_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_download_url_allows_official_https_and_blocks_http_or_spoofed_hosts() {
        assert!(validate_download_url(
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin"
        )
        .is_ok());
        assert!(validate_download_url(
            "https://us.gcp.cdn.hf.co/xet-bridge-us/abc/ggml-small.bin"
        )
        .is_ok());
        assert!(validate_download_url(
            "https://sa.gcp.cdn.hf.co/xet-bridge-sa/abc/ggml-small.bin"
        )
        .is_ok());
        assert!(validate_download_url(
            "https://cas-bridge.xethub.hf.co/some/path"
        )
        .is_ok());
        assert!(validate_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        )
        .is_ok());

        assert!(matches!(
            validate_download_url("http://github.com/org/repo"),
            Err(SecurityError::InsecureScheme(_))
        ));
        assert!(matches!(
            validate_download_url("https://github.com.evil.example/file.zip"),
            Err(SecurityError::UntrustedHost(_))
        ));
        assert!(matches!(
            validate_download_url("https://evilcdn.hf.co/file.bin"),
            Err(SecurityError::UntrustedHost(_))
        ));
        assert!(matches!(
            validate_download_url("https://us.gcp.cdn.hf.co.evil.com/file.bin"),
            Err(SecurityError::UntrustedHost(_))
        ));
        assert!(matches!(
            validate_download_url("https://.cdn.hf.co/file.bin"),
            Err(SecurityError::UntrustedHost(_))
        ));
        assert!(matches!(
            validate_download_url("https://user:pass@github.com/org/repo"),
            Err(SecurityError::InvalidUrl(_))
        ));
    }

    #[test]
    fn safe_cli_path_neutralizes_leading_dash_arguments() {
        let dangerous = Path::new("-protocol_whitelist.mp4");
        let safe = safe_cli_path(dangerous);
        assert!(!safe.to_string_lossy().starts_with('-'));
        assert!(safe.to_string_lossy().ends_with("-protocol_whitelist.mp4"));
    }

    #[test]
    fn sanitize_file_stem_blocks_traversal_and_windows_reserved_names() {
        assert_eq!(sanitize_file_stem("../../etc/passwd"), "etcpasswd");
        assert_eq!(sanitize_file_stem("CON"), "CON_arquivo");
        assert_eq!(sanitize_file_stem("nul"), "nul_arquivo");
        assert_eq!(sanitize_file_stem("   ...  "), "transcricao");
        assert_eq!(sanitize_file_stem("Sessão Ordinária 12"), "Sessão Ordinária 12");
    }

    #[test]
    fn read_to_string_limited_rejects_oversized_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("big.json");
        fs::write(&file, "x".repeat(256)).unwrap();

        assert!(read_to_string_limited(&file, 256).is_ok());
        assert!(read_to_string_limited(&file, 100).is_err());
    }

    #[test]
    fn verify_file_sha256_detects_tampering() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("model.bin");
        fs::write(&file, b"sonora-test-payload").unwrap();

        let expected = compute_file_sha256(&file).unwrap();
        assert!(verify_file_sha256(&file, &expected).is_ok());
        assert!(matches!(
            verify_file_sha256(&file, "0000deadbeef"),
            Err(SecurityError::HashMismatch { .. })
        ));
    }

    #[test]
    fn temp_dir_guard_removes_directory_on_drop() {
        let root = tempfile::tempdir().unwrap();
        let work = root.path().join("job_work");
        fs::create_dir_all(&work).unwrap();
        fs::write(work.join("normalized.wav"), b"wav-data").unwrap();
        assert!(work.exists());

        {
            let _guard = TempDirGuard::new(work.clone());
            assert!(work.exists());
        }
        assert!(!work.exists());
    }

    #[test]
    fn verify_local_executable_safety_rejects_symlinks_and_world_writable_unix() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("tool");
        fs::write(&bin, b"binary").unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
            assert!(verify_local_executable_safety(&bin).is_ok());

            fs::set_permissions(&bin, fs::Permissions::from_mode(0o777)).unwrap();
            assert!(matches!(
                verify_local_executable_safety(&bin),
                Err(SecurityError::UnsafeExecutable(_))
            ));

            fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
            assert!(verify_local_executable_safety(&bin).is_ok());

            let link = dir.path().join("tool_link");
            std::os::unix::fs::symlink(&bin, &link).unwrap();
            assert!(matches!(
                verify_local_executable_safety(&link),
                Err(SecurityError::UnsafeExecutable(_))
            ));
        }

        #[cfg(not(unix))]
        assert!(verify_local_executable_safety(&bin).is_ok());
    }

    #[test]
    fn integrity_manifest_records_verifies_and_detects_tampering() {
        let dir = tempfile::tempdir().unwrap();
        let manifest_path = dir.path().join("integrity_manifest.json");
        let bin = dir.path().join("libonnxruntime.so");
        fs::write(&bin, b"original-runtime-bytes").unwrap();

        let mut manifest = IntegrityManifest::load(&manifest_path);
        assert!(manifest.verify(&bin).unwrap().is_none());

        let hash = manifest.record(&bin).unwrap();
        manifest.save_atomic(&manifest_path).unwrap();

        let reloaded = IntegrityManifest::load(&manifest_path);
        assert_eq!(reloaded.verify(&bin).unwrap().as_deref(), Some(hash.as_str()));

        // Adultera 1 byte
        fs::write(&bin, b"original-runtime-byteX").unwrap();
        assert!(matches!(
            reloaded.verify(&bin),
            Err(SecurityError::HashMismatch { .. })
        ));
    }

    #[test]
    fn zeroize_helpers_clear_sensitive_segment_and_report_buffers() {
        use crate::core::report::{ReportInput, TranscriptionReport};
        use crate::core::types::{ComputeBackend, Language, ResourceProfile, TranscriptSegment, WhisperModel};

        let mut segments = vec![TranscriptSegment {
            start_ms: 0,
            end_ms: 5000,
            text: "Deliberação em sessão secreta.".to_string(),
            speaker: Some("Vereador X".to_string()),
        }];
        zeroize_segments(&mut segments);
        assert!(segments.is_empty());

        let mut report = TranscriptionReport::build(ReportInput {
            source_file: "sessao_secreta_09.mp4".to_string(),
            source_size_bytes: 1024,
            audio_duration_secs: 60.0,
            extract_time_secs: 1.0,
            transcribe_time_secs: 5.0,
            diarize_time_secs: 0.0,
            backend: ComputeBackend::Cpu,
            resource_profile: ResourceProfile::Balanced,
            threads_used: 2,
            model: WhisperModel::Small,
            language: Language::PtBr,
            diarization_enabled: false,
            resumed_from_checkpoint: false,
            segments: &[],
            output_files: vec![dir_placeholder_path()],
        });
        zeroize_report(&mut report);
        assert!(report.source_file.is_empty());
        assert!(report.output_files.is_empty());
    }

    fn dir_placeholder_path() -> PathBuf {
        PathBuf::from("/cofre/sessao_secreta.txt")
    }

    #[test]
    fn security_log_writes_sanitized_jsonl_redacts_and_rotates() {
        let dir = tempfile::tempdir().unwrap();
        let log_path = dir.path().join("security.log");

        log_security_event_to_with_limit(
            &log_path,
            "download_blocked",
            SecuritySeverity::Warning,
            "url=http://evil\n{\"forged\":true}",
            false,
            10_000,
        );
        log_security_event_to_with_limit(
            &log_path,
            "pipeline_start",
            SecuritySeverity::Info,
            "arquivo=/sigiloso/sessao_secreta.mp4",
            true,
            10_000,
        );

        let raw = fs::read_to_string(&log_path).unwrap();
        let lines: Vec<&str> = raw.lines().collect();
        assert_eq!(lines.len(), 2);

        let first: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(first["event"], "download_blocked");
        assert_eq!(first["severity"], "warning");
        assert!(!first["detail"].as_str().unwrap().contains('\n'));

        let second: serde_json::Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(second["detail"], "[REDACTED]");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&log_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Força rotação com limite pequeno
        log_security_event_to_with_limit(
            &log_path,
            "after_rotate",
            SecuritySeverity::Info,
            "ok",
            false,
            10,
        );
        let rotated = dir.path().join("security.log.1");
        assert!(rotated.exists());
        let new_raw = fs::read_to_string(&log_path).unwrap();
        assert_eq!(new_raw.lines().count(), 1);
        assert!(new_raw.contains("after_rotate"));
    }
}

