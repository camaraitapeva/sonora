use reqwest::Url;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Limites máximos de leitura de arquivos JSON para prevenir DoS por exaustão de memória (ASVS V5/V12).
pub const MAX_SETTINGS_JSON_BYTES: u64 = 1024 * 1024; // 1 MB
pub const MAX_PRESETS_JSON_BYTES: u64 = 5 * 1024 * 1024; // 5 MB
pub const MAX_TRANSCRIPT_JSON_BYTES: u64 = 50 * 1024 * 1024; // 50 MB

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

    let allowed = ALLOWED_DOWNLOAD_HOSTS.iter().any(|&h| h == host);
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
}
