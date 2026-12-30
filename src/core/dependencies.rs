use crate::core::security::{
    log_security_event, record_managed_artifact, restrict_dir_permissions, validate_download_url,
    verify_file_sha256, SecuritySeverity,
};
use crate::core::types::{format_bytes, ComputeBackend, WhisperModel};
use directories::ProjectDirs;
use reqwest::blocking::Client;
use reqwest::header::{CONTENT_LENGTH, RANGE};
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use thiserror::Error;

const MAX_EXTRACTED_FILE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_EXTRACTED_ARCHIVE_BYTES: u64 = 1_200 * 1024 * 1024;
const MAX_EXTRACTED_CUDA_FILE_BYTES: u64 = 1_536 * 1024 * 1024;
const MAX_EXTRACTED_CUDA_ARCHIVE_BYTES: u64 = 4_096 * 1024 * 1024;

pub const FFMPEG_LINUX_URL: &str =
    "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz";
pub const FFMPEG_WINDOWS_URL: &str =
    "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip";

pub const WHISPER_RELEASES_API: &str =
    "https://api.github.com/repos/ggml-org/whisper.cpp/releases?per_page=15";
pub const SONORA_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/camaraitapeva/sonora/releases/latest";
pub const SONORA_RELEASES_PAGE_URL: &str =
    "https://github.com/camaraitapeva/sonora/releases/latest";

// Modelos e runtime compactos e públicos de diarização (ONNX compatíveis com ONNX Runtime).
pub const DIARIZATION_EMBEDDING_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx";
pub const ONNXRUNTIME_LINUX_URL: &str =
    "https://github.com/microsoft/onnxruntime/releases/download/v1.20.1/onnxruntime-linux-x64-1.20.1.tgz";
pub const ONNXRUNTIME_WINDOWS_URL: &str =
    "https://github.com/microsoft/onnxruntime/releases/download/v1.20.1/onnxruntime-win-x64-1.20.1.zip";

#[derive(Debug, Error)]
pub enum DependencyError {
    #[error("Download cancelado pelo usuário.")]
    Canceled,
    #[error("Falha de rede ao baixar {item}: {message}")]
    Network { item: String, message: String },
    #[error("Falha ao extrair pacote {item}: {message}")]
    Extract { item: String, message: String },
    #[error("Erro de E/S: {0}")]
    Io(#[from] std::io::Error),
    #[error("Arquivo baixado inválido ou incompleto para {0}.")]
    InvalidDownload(String),
}

/// Diretórios padrão multiplataforma onde o Sonora armazena binários, modelos e cache.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub root_dir: PathBuf,
    pub bin_dir: PathBuf,
    pub whisper_models_dir: PathBuf,
    pub diarization_dir: PathBuf,
    pub config_dir: PathBuf,
    pub checkpoints_dir: PathBuf,
    pub work_dir: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Self {
        let root_dir = ProjectDirs::from("br", "Sonora", "Sonora")
            .map(|p| p.data_local_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".sonora-data"));
        Self::from_root(root_dir)
    }

    pub fn from_root(root_dir: PathBuf) -> Self {
        let bin_dir = root_dir.join("bin");
        let whisper_models_dir = root_dir.join("models").join("whisper");
        let diarization_dir = root_dir.join("models").join("diarization");
        let config_dir = root_dir.join("config");
        let checkpoints_dir = root_dir.join("cache").join("checkpoints");
        let work_dir = root_dir.join("cache").join("work");
        Self {
            root_dir,
            bin_dir,
            whisper_models_dir,
            diarization_dir,
            config_dir,
            checkpoints_dir,
            work_dir,
        }
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for dir in [
            &self.bin_dir,
            &self.whisper_models_dir,
            &self.diarization_dir,
            &self.config_dir,
            &self.checkpoints_dir,
            &self.work_dir,
        ] {
            fs::create_dir_all(dir)?;
        }
        restrict_dir_permissions(&self.config_dir);
        restrict_dir_permissions(&self.checkpoints_dir);
        restrict_dir_permissions(&self.work_dir);
        Ok(())
    }

    pub fn presets_file(&self) -> PathBuf {
        self.config_dir.join("presets.json")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }

    pub fn integrity_manifest_file(&self) -> PathBuf {
        self.config_dir.join("integrity_manifest.json")
    }

    pub fn whisper_model_path(&self, model: WhisperModel) -> PathBuf {
        self.whisper_models_dir.join(model.filename())
    }

    /// Pasta segura de contingência fora das Pastas Controladas do Windows.
    pub fn fallback_exports_dir(&self) -> PathBuf {
        self.root_dir.join("transcricoes")
    }

    pub fn ffmpeg_binary(&self) -> PathBuf {
        let local = self.bin_dir.join(exe_name("ffmpeg"));
        if local.exists() {
            return local;
        }
        find_in_path("ffmpeg").unwrap_or(local)
    }

    pub fn ffprobe_binary(&self) -> PathBuf {
        let local = self.bin_dir.join(exe_name("ffprobe"));
        if local.exists() {
            return local;
        }
        find_in_path("ffprobe").unwrap_or(local)
    }

    pub fn whisper_cli_binary(&self) -> PathBuf {
        let local = self.bin_dir.join(exe_name("whisper-cli"));
        if local.exists() {
            return local;
        }
        find_in_path("whisper-cli")
            .or_else(|| find_in_path("whisper-cpp"))
            .unwrap_or(local)
    }

    pub fn diarization_segmentation_model(&self) -> PathBuf {
        self.diarization_dir.join("segmentation.onnx")
    }

    pub fn diarization_embedding_model(&self) -> PathBuf {
        self.diarization_dir.join("embedding.onnx")
    }

    pub fn onnxruntime_lib_path(&self) -> PathBuf {
        if cfg!(target_os = "windows") {
            self.bin_dir.join("onnxruntime.dll")
        } else {
            self.bin_dir.join("libonnxruntime.so")
        }
    }
}

pub fn exe_name(base: &str) -> String {
    if cfg!(target_os = "windows") {
        format!("{}.exe", base)
    } else {
        base.to_string()
    }
}

fn find_in_path(tool: &str) -> Option<PathBuf> {
    let target = exe_name(tool);
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(&target);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Tipo de dependência auxiliar gerenciada automaticamente pelo Sonora.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DependencyItem {
    Ffmpeg,
    WhisperCli { backend: ComputeBackend },
    WhisperModel(WhisperModel),
    DiarizationBundle,
}

impl DependencyItem {
    pub fn display_name(&self) -> String {
        match self {
            DependencyItem::Ffmpeg => "FFmpeg + FFprobe (áudio 16 kHz mono / EBU R128)".to_string(),
            DependencyItem::WhisperCli { backend } => {
                format!("Motor whisper.cpp ({})", backend.short_name())
            }
            DependencyItem::WhisperModel(m) => format!("Modelo Whisper {}", m.filename()),
            DependencyItem::DiarizationBundle => {
                "Diarização ONNX (ONNX Runtime + embedding vocal)".to_string()
            }
        }
    }

    pub fn approx_size_label(&self) -> &'static str {
        match self {
            DependencyItem::Ffmpeg => "~90 MB",
            DependencyItem::WhisperCli { backend } => match backend {
                ComputeBackend::Cuda { .. } => "~700 MB",
                ComputeBackend::Vulkan { .. } => "~45 MB",
                ComputeBackend::Cpu => "~15 MB",
            },
            DependencyItem::WhisperModel(WhisperModel::LargeV3Turbo) => "~1.6 GB",
            DependencyItem::WhisperModel(WhisperModel::LargeV3) => "~3.1 GB",
            DependencyItem::WhisperModel(WhisperModel::Medium) => "~1.5 GB",
            DependencyItem::WhisperModel(WhisperModel::Small) => "~466 MB",
            DependencyItem::DiarizationBundle => "~45 MB",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DependencyStatusItem {
    pub item: DependencyItem,
    pub installed: bool,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct DependencyStatusReport {
    pub items: Vec<DependencyStatusItem>,
}

impl DependencyStatusReport {
    pub fn all_ready(&self) -> bool {
        self.items.iter().all(|i| i.installed)
    }

    pub fn missing_items(&self) -> Vec<DependencyItem> {
        self.items
            .iter()
            .filter(|i| !i.installed)
            .map(|i| i.item.clone())
            .collect()
    }
}

/// Evento de progresso de download enviado à interface gráfica.
#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub item_label: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: f64,
    pub stage_note: String,
}

/// Verifica localmente todas as bibliotecas auxiliares necessárias.
pub fn check_dependencies(
    paths: &AppPaths,
    backend: &ComputeBackend,
    model: WhisperModel,
    include_diarization: bool,
) -> DependencyStatusReport {
    let mut items = Vec::new();

    let ffmpeg = paths.ffmpeg_binary();
    let ffprobe = paths.ffprobe_binary();
    let ffmpeg_ok = ffmpeg.is_file() && ffprobe.is_file();
    items.push(DependencyStatusItem {
        item: DependencyItem::Ffmpeg,
        installed: ffmpeg_ok,
        detail: if ffmpeg_ok {
            format!("Encontrado em {}", ffmpeg.display())
        } else {
            "Não encontrado localmente - será baixado automaticamente.".to_string()
        },
    });

    let whisper = paths.whisper_cli_binary();
    let whisper_ok = whisper.is_file();
    items.push(DependencyStatusItem {
        item: DependencyItem::WhisperCli {
            backend: backend.clone(),
        },
        installed: whisper_ok,
        detail: if whisper_ok {
            format!("Encontrado em {}", whisper.display())
        } else if cfg!(target_os = "windows") && matches!(backend, ComputeBackend::Vulkan { .. }) {
            "Motor Vulkan não encontrado - baixará build Vulkan oficial ou pacote x64 padrão (CPU)."
                .to_string()
        } else {
            format!(
                "Motor {} não encontrado - será baixado automaticamente.",
                backend.short_name()
            )
        },
    });

    let model_path = paths.whisper_model_path(model);
    let model_size = fs::metadata(&model_path).map(|m| m.len()).unwrap_or(0);
    let model_ok = model_path.is_file() && model_size >= model.min_valid_bytes();
    items.push(DependencyStatusItem {
        item: DependencyItem::WhisperModel(model),
        installed: model_ok,
        detail: if model_ok {
            format!("Pronto em {}", model_path.display())
        } else if model_size > 0 {
            "Arquivo parcial/incompleto - será retomado automaticamente.".to_string()
        } else {
            "Não encontrado - será baixado automaticamente.".to_string()
        },
    });

    if include_diarization {
        let ort_ok = paths.onnxruntime_lib_path().is_file();
        let emb_ok = paths.diarization_embedding_model().is_file();
        let ok = ort_ok && emb_ok;
        items.push(DependencyStatusItem {
            item: DependencyItem::DiarizationBundle,
            installed: ok,
            detail: if ok {
                "ONNX Runtime e modelo de voz prontos.".to_string()
            } else {
                "Pacote ONNX ausente - será baixado automaticamente.".to_string()
            },
        });
    }

    DependencyStatusReport { items }
}

/// Extrai a versão `(major, minor)` de CUDA de um nome de asset do `whisper.cpp`.
/// Exemplos: `whisper-bin-win-cuda-12.4.0-x64.zip` -> `Some((12, 4))`,
/// `whisper-cublas-11.8.0-bin-x64.zip` -> `Some((11, 8))`.
pub fn parse_asset_cuda_version(asset_name: &str) -> Option<(u32, u32)> {
    let lower = asset_name.to_ascii_lowercase();
    for marker in ["cuda-", "cublas-"] {
        if let Some(idx) = lower.find(marker) {
            let rest = &lower[idx + marker.len()..];
            let mut nums = rest
                .split(|c: char| !c.is_ascii_digit())
                .filter(|s| !s.is_empty());
            let major = nums.next()?.parse::<u32>().ok()?;
            let minor = nums.next()?.parse::<u32>().ok()?;
            return Some((major, minor));
        }
    }
    None
}

/// Seleciona a melhor URL de asset do `ggml-org/whisper.cpp` para o SO e backend informados.
pub fn select_whisper_release_asset(
    asset_names: &[(String, String)],
    target_os: &str,
    backend: &ComputeBackend,
) -> Option<(String, String)> {
    let preferred_tokens: &[&str] = match backend {
        ComputeBackend::Cuda { .. } => &["cuda", "cublas"],
        ComputeBackend::Vulkan { .. } => &["vulkan"],
        ComputeBackend::Cpu => &["bin"],
    };

    let matches_os = |name: &str| {
        let l = name.to_lowercase();
        let is_x64 = l.contains("x64") || l.contains("x86_64");
        match target_os {
            "windows" => {
                l.ends_with(".zip")
                    && is_x64
                    && !l.contains("linux")
                    && !l.contains("ubuntu")
                    && !l.contains("macos")
                    && !l.contains("darwin")
            }
            _ => {
                (l.ends_with(".tar.gz") || l.ends_with(".tar.xz") || l.ends_with(".zip"))
                    && is_x64
                    && (l.contains("linux") || l.contains("ubuntu"))
            }
        }
    };

    if backend.uses_gpu() {
        let mut candidates: Vec<&(String, String)> = asset_names
            .iter()
            .filter(|(n, _)| {
                let l = n.to_lowercase();
                matches_os(n) && preferred_tokens.iter().any(|tok| l.contains(tok))
            })
            .collect();

        if let ComputeBackend::Cuda { cuda_version, .. } = backend {
            if let Some(driver_ver) = *cuda_version {
                // Filtra estritamente builds compilados com CUDA <= versão máxima do driver.
                candidates.retain(|(n, _)| {
                    parse_asset_cuda_version(n).is_some_and(|v| v <= driver_ver)
                });
                candidates.sort_by(|(a, _), (b, _)| {
                    let va = parse_asset_cuda_version(a).unwrap_or((0, 0));
                    let vb = parse_asset_cuda_version(b).unwrap_or((0, 0));
                    vb.cmp(&va)
                });
            } else {
                // Sem versão do driver: prioriza CUDA 11.8 pela maior compatibilidade com drivers antigos.
                candidates.sort_by_key(|(n, _)| match parse_asset_cuda_version(n) {
                    Some((11, 8)) => 0u8,
                    Some((11, _)) => 1u8,
                    Some((12, _)) => 2u8,
                    _ => 3u8,
                });
            }
        }

        if let Some(found) = candidates.first() {
            return Some((*found).clone());
        }
    }
    asset_names
        .iter()
        .find(|(n, _)| {
            let l = n.to_lowercase();
            matches_os(n)
                && !l.contains("cuda")
                && !l.contains("cublas")
                && !l.contains("vulkan")
                && !l.contains("blas")
        })
        .cloned()
}

/// Percorre as releases em ordem (mais recente primeiro), ignorando rascunhos
/// e releases sem binários anexados (ex.: tags source-only).
pub fn select_whisper_asset_from_releases(
    releases: &[serde_json::Value],
    target_os: &str,
    backend: &ComputeBackend,
) -> Option<(String, String)> {
    for release in releases {
        if release["draft"].as_bool().unwrap_or(false) {
            continue;
        }
        let assets: Vec<(String, String)> = release["assets"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| {
                        let name = a["name"].as_str()?.to_string();
                        let url = a["browser_download_url"].as_str()?.to_string();
                        Some((name, url))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if assets.is_empty() {
            continue;
        }
        if let Some(found) = select_whisper_release_asset(&assets, target_os, backend) {
            return Some(found);
        }
    }
    None
}

/// Remove apenas os binários e bibliotecas do motor `whisper.cpp` em `paths.bin_dir`,
/// preservando FFmpeg/FFprobe e ONNX Runtime.
pub fn remove_whisper_engine_files(paths: &AppPaths) -> std::io::Result<usize> {
    if !paths.bin_dir.is_dir() {
        return Ok(0);
    }
    let mut removed = 0usize;
    for entry in fs::read_dir(&paths.bin_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        let preserved = lower.starts_with("ffmpeg")
            || lower.starts_with("ffprobe")
            || lower.starts_with("onnxruntime")
            || lower.starts_with("libonnxruntime");
        let is_engine_file = lower == "whisper-cli"
            || lower == "whisper-cli.exe"
            || lower.ends_with(".dll")
            || lower.contains(".so");
        if !preserved && is_engine_file && fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

/// Resultado da verificação manual de atualizações do Sonora no GitHub Releases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckResult {
    UpToDate {
        latest_version: String,
    },
    UpdateAvailable {
        latest_version: String,
        release_url: String,
    },
}

/// Faz parsing de uma versão SemVer (`v0.1.8`, `0.1.8`, `0.1.8-beta.1`) em `(major, minor, patch)`.
pub fn parse_semver_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Retorna `true` se `latest` for estritamente maior que `current` segundo SemVer.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver_tuple(current), parse_semver_tuple(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

fn build_secure_http_client(log_root: PathBuf, timeout_secs: u64) -> Result<Client, DependencyError> {
    let redirect_policy = Policy::custom(move |attempt| {
        if attempt.previous().len() >= 10 {
            log_security_event(
                &log_root,
                "download_url_blocked",
                SecuritySeverity::Warning,
                "redirect limit exceeded",
            );
            return attempt.error("Limite de redirecionamentos excedido.");
        }
        match validate_download_url(attempt.url().as_str()) {
            Ok(_) => attempt.follow(),
            Err(e) => {
                log_security_event(
                    &log_root,
                    "download_url_blocked",
                    SecuritySeverity::Warning,
                    &e.to_string(),
                );
                attempt.error(e)
            }
        }
    });
    Client::builder()
        .user_agent(concat!(
            "Sonora/",
            env!("CARGO_PKG_VERSION"),
            " (+https://github.com/camaraitapeva/sonora)"
        ))
        .https_only(true)
        .redirect(redirect_policy)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| DependencyError::Network {
            item: "HTTP".to_string(),
            message: e.to_string(),
        })
}

/// Consulta sob demanda a última release oficial do Sonora no GitHub.
/// Valida `html_url` contra a allowlist HTTPS e o prefixo oficial do repositório (anti-Open Redirect).
pub fn check_sonora_update(log_root: &Path, current_version: &str) -> Result<UpdateCheckResult, String> {
    let client = build_secure_http_client(log_root.to_path_buf(), 20).map_err(|e| e.to_string())?;
    let resp = client
        .get(SONORA_LATEST_RELEASE_API)
        .send()
        .map_err(|e| format_reqwest_error(&e))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let val: serde_json::Value = resp.json().map_err(|e| format_reqwest_error(&e))?;
    let tag = val["tag_name"]
        .as_str()
        .ok_or_else(|| "Resposta sem campo tag_name.".to_string())?
        .trim()
        .to_string();
    if is_newer_version(current_version, &tag) {
        let candidate_url = val["html_url"].as_str().unwrap_or(SONORA_RELEASES_PAGE_URL);
        let release_url = if validate_download_url(candidate_url).is_ok()
            && candidate_url.starts_with("https://github.com/camaraitapeva/sonora/")
        {
            candidate_url.to_string()
        } else {
            SONORA_RELEASES_PAGE_URL.to_string()
        };
        Ok(UpdateCheckResult::UpdateAvailable {
            latest_version: tag,
            release_url,
        })
    } else {
        Ok(UpdateCheckResult::UpToDate {
            latest_version: tag,
        })
    }
}

/// Baixa e instala automaticamente todos os itens faltantes com suporte a retomada HTTP Range.
pub fn download_missing_dependencies<F>(
    paths: &AppPaths,
    missing: &[DependencyItem],
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<(), DependencyError>
where
    F: FnMut(DownloadProgress),
{
    paths.ensure_dirs()?;
    let manifest_path = paths.integrity_manifest_file();
    let client = build_secure_http_client(paths.root_dir.clone(), 3600)?;

    for item in missing {
        if cancel.load(Ordering::Relaxed) {
            return Err(DependencyError::Canceled);
        }
        match item {
            DependencyItem::Ffmpeg => {
                let url = if cfg!(target_os = "windows") {
                    FFMPEG_WINDOWS_URL
                } else {
                    FFMPEG_LINUX_URL
                };
                let archive_name = if cfg!(target_os = "windows") {
                    "ffmpeg.zip"
                } else {
                    "ffmpeg.tar.xz"
                };
                let archive_path = paths.work_dir.join(archive_name);
                download_file_resumable(
                    &client,
                    url,
                    &archive_path,
                    &item.display_name(),
                    cancel,
                    &mut on_progress,
                )?;
                on_progress(DownloadProgress {
                    item_label: item.display_name(),
                    downloaded_bytes: 0,
                    total_bytes: None,
                    speed_bps: 0.0,
                    stage_note: "Extraindo ffmpeg e ffprobe...".to_string(),
                });
                let extracted = extract_binaries_by_name(
                    &archive_path,
                    &paths.bin_dir,
                    &[exe_name("ffmpeg"), exe_name("ffprobe")],
                    &item.display_name(),
                )
                .inspect_err(|e| {
                    log_security_event(
                        &paths.root_dir,
                        "archive_rejected",
                        SecuritySeverity::Warning,
                        &e.to_string(),
                    );
                })?;
                for bin in extracted {
                    record_managed_artifact(&paths.root_dir, &manifest_path, &bin);
                }
                let _ = fs::remove_file(&archive_path);
            }
            DependencyItem::WhisperCli { backend } => {
                let (asset_name, url) = resolve_whisper_release_url(&client, backend)?;
                let archive_path = paths.work_dir.join(&asset_name);
                download_file_resumable(
                    &client,
                    &url,
                    &archive_path,
                    &item.display_name(),
                    cancel,
                    &mut on_progress,
                )?;
                on_progress(DownloadProgress {
                    item_label: item.display_name(),
                    downloaded_bytes: 0,
                    total_bytes: None,
                    speed_bps: 0.0,
                    stage_note: "Extraindo motor whisper.cpp e bibliotecas...".to_string(),
                });
                let extracted = extract_whisper_archive(
                    &archive_path,
                    &paths.bin_dir,
                    &item.display_name(),
                    backend,
                )
                        .inspect_err(|e| {
                            log_security_event(
                                &paths.root_dir,
                                "archive_rejected",
                                SecuritySeverity::Warning,
                                &e.to_string(),
                            );
                        })?;
                for bin in extracted {
                    record_managed_artifact(&paths.root_dir, &manifest_path, &bin);
                }
                let _ = fs::remove_file(&archive_path);
            }
            DependencyItem::WhisperModel(model) => {
                let target = paths.whisper_model_path(*model);
                download_file_resumable(
                    &client,
                    &model.download_url(),
                    &target,
                    &item.display_name(),
                    cancel,
                    &mut on_progress,
                )?;
                let size = fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
                if size < model.min_valid_bytes() {
                    return Err(DependencyError::InvalidDownload(item.display_name()));
                }
                record_managed_artifact(&paths.root_dir, &manifest_path, &target);
            }
            DependencyItem::DiarizationBundle => {
                let ort_url = if cfg!(target_os = "windows") {
                    ONNXRUNTIME_WINDOWS_URL
                } else {
                    ONNXRUNTIME_LINUX_URL
                };
                let ort_archive = paths.work_dir.join(if cfg!(target_os = "windows") {
                    "onnxruntime.zip"
                } else {
                    "onnxruntime.tgz"
                });
                download_file_resumable(
                    &client,
                    ort_url,
                    &ort_archive,
                    "ONNX Runtime",
                    cancel,
                    &mut on_progress,
                )?;
                let lib_names = if cfg!(target_os = "windows") {
                    vec!["onnxruntime.dll".to_string()]
                } else {
                    vec!["libonnxruntime.so".to_string()]
                };
                let extracted = extract_onnxruntime_lib(&ort_archive, &paths.bin_dir, &lib_names)
                    .inspect_err(|e| {
                        log_security_event(
                            &paths.root_dir,
                            "archive_rejected",
                            SecuritySeverity::Warning,
                            &e.to_string(),
                        );
                    })?;
                for lib in extracted {
                    record_managed_artifact(&paths.root_dir, &manifest_path, &lib);
                }
                let _ = fs::remove_file(&ort_archive);

                let emb_path = paths.diarization_embedding_model();
                download_file_resumable(
                    &client,
                    DIARIZATION_EMBEDDING_URL,
                    &emb_path,
                    "Modelo ONNX de identificação de voz",
                    cancel,
                    &mut on_progress,
                )?;
                record_managed_artifact(&paths.root_dir, &manifest_path, &emb_path);
            }
        }
    }
    Ok(())
}

fn format_reqwest_error(err: &reqwest::Error) -> String {
    let mut msg = err.to_string();
    let mut src = std::error::Error::source(err);
    while let Some(cause) = src {
        let part = cause.to_string();
        if !part.is_empty() && !msg.contains(&part) {
            msg.push_str(" - ");
            msg.push_str(&part);
        }
        src = cause.source();
    }
    msg
}

fn resolve_whisper_release_url(
    client: &Client,
    backend: &ComputeBackend,
) -> Result<(String, String), DependencyError> {
    let resp = client
        .get(WHISPER_RELEASES_API)
        .send()
        .map_err(|e| DependencyError::Network {
            item: "whisper.cpp release API".to_string(),
            message: format_reqwest_error(&e),
        })?;
    if !resp.status().is_success() {
        return Err(DependencyError::Network {
            item: "whisper.cpp release API".to_string(),
            message: format!("HTTP {}", resp.status()),
        });
    }
    let val: serde_json::Value = resp.json().map_err(|e| DependencyError::Network {
        item: "whisper.cpp release API".to_string(),
        message: format_reqwest_error(&e),
    })?;
    let releases: &[serde_json::Value] = val.as_array().map(Vec::as_slice).unwrap_or(&[]);

    let os = if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    };
    select_whisper_asset_from_releases(releases, os, backend).ok_or_else(|| {
        DependencyError::Network {
            item: "whisper.cpp".to_string(),
            message: format!(
                "Nenhum pacote pré-compilado compatível encontrado para {} / {}.",
                os,
                backend.short_name()
            ),
        }
    })
}

fn download_file_resumable<F>(
    client: &Client,
    url: &str,
    dest: &Path,
    label: &str,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<(), DependencyError>
where
    F: FnMut(DownloadProgress),
{
    download_file_resumable_checked(client, url, dest, label, None, cancel, on_progress)
}

fn download_file_resumable_checked<F>(
    client: &Client,
    url: &str,
    dest: &Path,
    label: &str,
    expected_sha256: Option<&str>,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<(), DependencyError>
where
    F: FnMut(DownloadProgress),
{
    validate_download_url(url).map_err(|e| DependencyError::Network {
        item: label.to_string(),
        message: e.to_string(),
    })?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let part_path = dest.with_extension(format!(
        "{}.part",
        dest.extension().and_then(|s| s.to_str()).unwrap_or("bin")
    ));

    let existing_bytes = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
    let mut req = client.get(url);
    if existing_bytes > 0 {
        req = req.header(RANGE, format!("bytes={}-", existing_bytes));
    }

    let mut resp = req.send().map_err(|e| DependencyError::Network {
        item: label.to_string(),
        message: format_reqwest_error(&e),
    })?;
    if !resp.status().is_success() && resp.status().as_u16() != 206 {
        return Err(DependencyError::Network {
            item: label.to_string(),
            message: format!("HTTP {}", resp.status()),
        });
    }

    let resumed = resp.status().as_u16() == 206;
    let start_offset = if resumed { existing_bytes } else { 0 };
    let content_len = resp
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());
    let total_bytes = content_len.map(|l| l + start_offset);

    let mut file = if resumed {
        OpenOptions::new().create(true).append(true).open(&part_path)?
    } else {
        File::create(&part_path)?
    };

    let mut downloaded = start_offset;
    let mut buf = vec![0u8; 64 * 1024];
    let started = Instant::now();
    let mut last_report = Instant::now() - Duration::from_secs(1);

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(DependencyError::Canceled);
        }
        let n = resp.read(&mut buf).map_err(|e| DependencyError::Network {
            item: label.to_string(),
            message: e.to_string(),
        })?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        downloaded += n as u64;

        if last_report.elapsed() >= Duration::from_millis(120) {
            let elapsed = started.elapsed().as_secs_f64().max(0.05);
            let speed_bps = (downloaded.saturating_sub(start_offset)) as f64 / elapsed;
            on_progress(DownloadProgress {
                item_label: label.to_string(),
                downloaded_bytes: downloaded,
                total_bytes,
                speed_bps,
                stage_note: "Baixando...".to_string(),
            });
            last_report = Instant::now();
        }
    }

    file.flush()?;
    drop(file);
    if let Some(expected_hash) = expected_sha256 {
        if let Err(err) = verify_file_sha256(&part_path, expected_hash) {
            let _ = fs::remove_file(&part_path);
            return Err(DependencyError::InvalidDownload(format!(
                "{}: {}",
                label, err
            )));
        }
    }
    fs::rename(&part_path, dest)?;
    on_progress(DownloadProgress {
        item_label: label.to_string(),
        downloaded_bytes: downloaded,
        total_bytes: Some(downloaded),
        speed_bps: 0.0,
        stage_note: "Concluído.".to_string(),
    });
    Ok(())
}

fn is_safe_extracted_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && !name.chars().any(char::is_control)
}

fn copy_limited<R: Read>(
    reader: &mut R,
    target: &Path,
    max_file_bytes: u64,
    remaining_archive_bytes: &mut u64,
    label: &str,
) -> Result<(), DependencyError> {
    let limit = max_file_bytes.min(*remaining_archive_bytes);
    let mut out = File::create(target)?;
    let mut limited = reader.take(limit.saturating_add(1));
    let written = std::io::copy(&mut limited, &mut out)?;
    if written > limit {
        drop(out);
        let _ = fs::remove_file(target);
        let fname = target
            .file_name()
            .map(|s| s.to_string_lossy())
            .unwrap_or_else(|| target.to_string_lossy());
        return Err(DependencyError::Extract {
            item: label.to_string(),
            message: format!(
                "Limite de segurança de descompressão excedido em '{}' ({}).",
                fname,
                format_bytes(limit)
            ),
        });
    }
    *remaining_archive_bytes = remaining_archive_bytes.saturating_sub(written);
    Ok(())
}

fn extract_matching_entries<F>(
    archive_path: &Path,
    bin_dir: &Path,
    label: &str,
    target_name_for: F,
) -> Result<Vec<PathBuf>, DependencyError>
where
    F: FnMut(&str) -> Option<String>,
{
    extract_matching_entries_with_limits(
        archive_path,
        bin_dir,
        label,
        MAX_EXTRACTED_FILE_BYTES,
        MAX_EXTRACTED_ARCHIVE_BYTES,
        target_name_for,
    )
}

fn extract_matching_entries_with_limits<F>(
    archive_path: &Path,
    bin_dir: &Path,
    label: &str,
    max_file_bytes: u64,
    max_archive_bytes: u64,
    mut target_name_for: F,
) -> Result<Vec<PathBuf>, DependencyError>
where
    F: FnMut(&str) -> Option<String>,
{
    fs::create_dir_all(bin_dir)?;
    let mut remaining = max_archive_bytes;
    let mut extracted = Vec::new();
    let lower = archive_path.to_string_lossy().to_lowercase();
    if lower.ends_with(".zip") {
        let file = File::open(archive_path)?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| DependencyError::Extract {
            item: label.to_string(),
            message: e.to_string(),
        })?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| DependencyError::Extract {
                item: label.to_string(),
                message: e.to_string(),
            })?;
            if entry.is_dir() || entry.is_symlink() {
                continue;
            }
            let Ok(entry_name) = entry.name() else {
                continue;
            };
            let fname = Path::new(entry_name.as_ref())
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            if let Some(out_name) = target_name_for(fname) {
                if !is_safe_extracted_name(&out_name) {
                    continue;
                }
                let target = bin_dir.join(out_name);
                copy_limited(&mut entry, &target, max_file_bytes, &mut remaining, label)?;
                set_executable(&target);
                extracted.push(target);
            }
        }
    } else if lower.ends_with(".tar.xz") {
        let file = File::open(archive_path)?;
        extracted.extend(extract_tar_matching(
            xz2::read::XzDecoder::new(file),
            bin_dir,
            label,
            max_file_bytes,
            &mut remaining,
            target_name_for,
        )?);
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let file = File::open(archive_path)?;
        extracted.extend(extract_tar_matching(
            flate2::read::GzDecoder::new(file),
            bin_dir,
            label,
            max_file_bytes,
            &mut remaining,
            target_name_for,
        )?);
    }
    Ok(extracted)
}

fn extract_tar_matching<R: Read, F>(
    reader: R,
    bin_dir: &Path,
    label: &str,
    max_file_bytes: u64,
    remaining_archive_bytes: &mut u64,
    mut target_name_for: F,
) -> Result<Vec<PathBuf>, DependencyError>
where
    F: FnMut(&str) -> Option<String>,
{
    let mut archive = tar::Archive::new(reader);
    let mut extracted = Vec::new();
    let entries = archive.entries().map_err(|e| DependencyError::Extract {
        item: label.to_string(),
        message: e.to_string(),
    })?;
    for entry_res in entries {
        let mut entry = entry_res.map_err(|e| DependencyError::Extract {
            item: label.to_string(),
            message: e.to_string(),
        })?;
        // Bloqueia symlinks, hardlinks, FIFOs e dispositivos (ASVS V12).
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let fname = entry
            .path()
            .ok()
            .and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();
        if let Some(out_name) = target_name_for(&fname) {
            if !is_safe_extracted_name(&out_name) {
                continue;
            }
            let target = bin_dir.join(out_name);
            copy_limited(
                &mut entry,
                &target,
                max_file_bytes,
                remaining_archive_bytes,
                label,
            )?;
            set_executable(&target);
            extracted.push(target);
        }
    }
    Ok(extracted)
}

fn extract_binaries_by_name(
    archive_path: &Path,
    bin_dir: &Path,
    wanted_names: &[String],
    label: &str,
) -> Result<Vec<PathBuf>, DependencyError> {
    extract_matching_entries(archive_path, bin_dir, label, |fname| {
        wanted_names
            .iter()
            .any(|w| w.eq_ignore_ascii_case(fname))
            .then(|| fname.to_string())
    })
}

fn whisper_extraction_limits(backend: &ComputeBackend) -> (u64, u64) {
    match backend {
        ComputeBackend::Cuda { .. } => {
            (MAX_EXTRACTED_CUDA_FILE_BYTES, MAX_EXTRACTED_CUDA_ARCHIVE_BYTES)
        }
        ComputeBackend::Vulkan { .. } | ComputeBackend::Cpu => {
            (MAX_EXTRACTED_FILE_BYTES, MAX_EXTRACTED_ARCHIVE_BYTES)
        }
    }
}

fn extract_whisper_archive(
    archive_path: &Path,
    bin_dir: &Path,
    label: &str,
    backend: &ComputeBackend,
) -> Result<Vec<PathBuf>, DependencyError> {
    let (max_file_bytes, max_archive_bytes) = whisper_extraction_limits(backend);
    extract_matching_entries_with_limits(
        archive_path,
        bin_dir,
        label,
        max_file_bytes,
        max_archive_bytes,
        |fname| {
            let fl = fname.to_lowercase();
            let keep = fl == "whisper-cli"
                || fl == "whisper-cli.exe"
                || fl.ends_with(".dll")
                || fl.contains(".so");
            keep.then(|| fname.to_string())
        },
    )
}

fn extract_onnxruntime_lib(
    archive_path: &Path,
    bin_dir: &Path,
    wanted: &[String],
) -> Result<Vec<PathBuf>, DependencyError> {
    extract_matching_entries(archive_path, bin_dir, "ONNX Runtime", |fname| {
        if wanted.iter().any(|w| w.eq_ignore_ascii_case(fname)) {
            return Some(fname.to_string());
        }
        #[cfg(unix)]
        if fname.starts_with("libonnxruntime.so.") {
            return Some("libonnxruntime.so".to_string());
        }
        None
    })
}

#[cfg(unix)]
fn set_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o755));
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_dependencies_reports_missing_items_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_root(dir.path().to_path_buf());
        paths.ensure_dirs().unwrap();

        let report = check_dependencies(
            &paths,
            &ComputeBackend::Cpu,
            WhisperModel::LargeV3Turbo,
            true,
        );
        assert!(!report.all_ready());
        let missing = report.missing_items();
        assert!(missing.iter().any(|m| matches!(m, DependencyItem::WhisperModel(_))));
        assert!(missing
            .iter()
            .any(|m| matches!(m, DependencyItem::DiarizationBundle)));
    }

    #[test]
    fn select_whisper_release_asset_prefers_matching_gpu_backend() {
        let assets = vec![
            (
                "whisper-bin-x64.zip".to_string(),
                "https://example/cpu.zip".to_string(),
            ),
            (
                "whisper-cublas-12.4.0-bin-x64.zip".to_string(),
                "https://example/cuda.zip".to_string(),
            ),
            (
                "whisper-vulkan-bin-x64.zip".to_string(),
                "https://example/vulkan.zip".to_string(),
            ),
        ];
        let cuda = ComputeBackend::Cuda {
            device_name: "RTX".to_string(),
            vram_mb: 8192,
            cuda_version: Some((12, 4)),
        };
        assert_eq!(
            select_whisper_release_asset(&assets, "windows", &cuda)
                .unwrap()
                .0,
            "whisper-cublas-12.4.0-bin-x64.zip"
        );
        let vulkan = ComputeBackend::Vulkan {
            device_name: "AMD".to_string(),
        };
        assert_eq!(
            select_whisper_release_asset(&assets, "windows", &vulkan)
                .unwrap()
                .0,
            "whisper-vulkan-bin-x64.zip"
        );
        assert_eq!(
            select_whisper_release_asset(&assets, "windows", &ComputeBackend::Cpu)
                .unwrap()
                .0,
            "whisper-bin-x64.zip"
        );
        assert!(select_whisper_release_asset(&assets, "linux", &ComputeBackend::Cpu).is_none());

        let linux_assets = vec![(
            "whisper-ubuntu-x64-vulkan.tar.gz".to_string(),
            "https://example/linux-vulkan.tar.gz".to_string(),
        )];
        assert_eq!(
            select_whisper_release_asset(&linux_assets, "linux", &vulkan)
                .unwrap()
                .0,
            "whisper-ubuntu-x64-vulkan.tar.gz"
        );
    }

    #[test]
    fn select_whisper_asset_skips_empty_latest_release_and_picks_b5907() {
        let releases: Vec<serde_json::Value> = serde_json::from_str(
            r#"[
                { "tag_name": "v1.9.6", "draft": false, "assets": [] },
                {
                    "tag_name": "b9999-draft",
                    "draft": true,
                    "assets": [
                        { "name": "whisper-bin-x64.zip", "browser_download_url": "https://example/draft.zip" }
                    ]
                },
                {
                    "tag_name": "b5907",
                    "draft": false,
                    "assets": [
                        { "name": "whisper-bin-ubuntu-x64.tar.gz", "browser_download_url": "https://example/ubuntu.tar.gz" },
                        { "name": "whisper-bin-win-cuda-11.8.0-x64.zip", "browser_download_url": "https://example/cuda11.zip" },
                        { "name": "whisper-bin-win-cuda-12.4.0-x64.zip", "browser_download_url": "https://example/cuda12.zip" },
                        { "name": "whisper-bin-x64.zip", "browser_download_url": "https://example/win-cpu.zip" },
                        { "name": "whisper-blas-bin-x64.zip", "browser_download_url": "https://example/win-blas.zip" }
                    ]
                }
            ]"#,
        )
        .unwrap();

        let vulkan = ComputeBackend::Vulkan {
            device_name: "Intel(R) HD Graphics 630".to_string(),
        };
        let cuda_124 = ComputeBackend::Cuda {
            device_name: "RTX".to_string(),
            vram_mb: 8192,
            cuda_version: Some((12, 4)),
        };
        let cuda_122 = ComputeBackend::Cuda {
            device_name: "GTX 1050 Ti".to_string(),
            vram_mb: 4096,
            cuda_version: Some((12, 2)),
        };
        let cuda_112 = ComputeBackend::Cuda {
            device_name: "GTX Old".to_string(),
            vram_mb: 4096,
            cuda_version: Some((11, 2)),
        };
        let cuda_unknown = ComputeBackend::Cuda {
            device_name: "GTX Unknown".to_string(),
            vram_mb: 4096,
            cuda_version: None,
        };

        assert_eq!(
            select_whisper_asset_from_releases(&releases, "windows", &vulkan)
                .unwrap()
                .0,
            "whisper-bin-x64.zip"
        );
        assert_eq!(
            select_whisper_asset_from_releases(&releases, "windows", &cuda_124)
                .unwrap()
                .0,
            "whisper-bin-win-cuda-12.4.0-x64.zip"
        );
        assert_eq!(
            select_whisper_asset_from_releases(&releases, "windows", &cuda_122)
                .unwrap()
                .0,
            "whisper-bin-win-cuda-11.8.0-x64.zip"
        );
        assert_eq!(
            select_whisper_asset_from_releases(&releases, "windows", &cuda_112)
                .unwrap()
                .0,
            "whisper-bin-x64.zip"
        );
        assert_eq!(
            select_whisper_asset_from_releases(&releases, "windows", &cuda_unknown)
                .unwrap()
                .0,
            "whisper-bin-win-cuda-11.8.0-x64.zip"
        );
        assert_eq!(
            select_whisper_asset_from_releases(&releases, "linux", &vulkan)
                .unwrap()
                .0,
            "whisper-bin-ubuntu-x64.tar.gz"
        );
    }

    #[test]
    fn parse_asset_cuda_version_handles_cuda_and_cublas_names() {
        assert_eq!(
            parse_asset_cuda_version("whisper-bin-win-cuda-12.4.0-x64.zip"),
            Some((12, 4))
        );
        assert_eq!(
            parse_asset_cuda_version("whisper-cublas-11.8.0-bin-x64.zip"),
            Some((11, 8))
        );
        assert_eq!(parse_asset_cuda_version("whisper-bin-x64.zip"), None);
    }

    #[test]
    fn remove_whisper_engine_files_cleans_engine_and_preserves_other_tools() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_root(dir.path().to_path_buf());
        fs::create_dir_all(&paths.bin_dir).unwrap();

        for name in [
            "whisper-cli.exe",
            "ggml-cuda.dll",
            "cublas64_12.dll",
            "ffmpeg.exe",
            "ffprobe.exe",
            "onnxruntime.dll",
            "libonnxruntime.so",
        ] {
            fs::write(paths.bin_dir.join(name), b"x").unwrap();
        }

        let removed = remove_whisper_engine_files(&paths).unwrap();
        assert_eq!(removed, 3);
        assert!(!paths.bin_dir.join("whisper-cli.exe").exists());
        assert!(!paths.bin_dir.join("ggml-cuda.dll").exists());
        assert!(!paths.bin_dir.join("cublas64_12.dll").exists());
        assert!(paths.bin_dir.join("ffmpeg.exe").exists());
        assert!(paths.bin_dir.join("ffprobe.exe").exists());
        assert!(paths.bin_dir.join("onnxruntime.dll").exists());
        assert!(paths.bin_dir.join("libonnxruntime.so").exists());
    }

    #[test]
    fn semver_parsing_and_update_comparison_work() {
        assert_eq!(parse_semver_tuple("v0.1.8"), Some((0, 1, 8)));
        assert_eq!(parse_semver_tuple("0.1.8-beta.1"), Some((0, 1, 8)));
        assert_eq!(parse_semver_tuple("invalid"), None);

        assert!(is_newer_version("0.1.8", "v0.1.9"));
        assert!(!is_newer_version("0.1.8", "v0.1.8"));
        assert!(!is_newer_version("0.1.10", "v0.1.9"));
        assert!(is_newer_version("0.1.9", "v0.2.0"));
    }

    #[test]
    fn extract_binaries_by_name_extracts_only_requested_files_from_zip() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("pkg.zip");
        let bin_dir = dir.path().join("bin");

        let file = File::create(&zip_path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        writer.start_file("nested/ffmpeg", opts).unwrap();
        writer.write_all(b"bin-ffmpeg").unwrap();
        writer.start_file("nested/README.txt", opts).unwrap();
        writer.write_all(b"ignore").unwrap();
        writer.finish().unwrap();

        extract_binaries_by_name(&zip_path, &bin_dir, &["ffmpeg".to_string()], "teste").unwrap();
        assert_eq!(fs::read(bin_dir.join("ffmpeg")).unwrap(), b"bin-ffmpeg");
        assert!(!bin_dir.join("README.txt").exists());
    }

    #[test]
    fn extract_zip_rejects_oversized_entry_anti_zip_bomb() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("bomb.zip");
        let bin_dir = dir.path().join("bin");

        let file = File::create(&zip_path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        writer.start_file("ffmpeg", opts).unwrap();
        writer.write_all(&vec![b'A'; 1024]).unwrap();
        writer.finish().unwrap();

        let err = extract_matching_entries_with_limits(
            &zip_path,
            &bin_dir,
            "bomb",
            128,
            256,
            |f| (f == "ffmpeg").then(|| f.to_string()),
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(matches!(err, DependencyError::Extract { .. }));
        assert!(
            msg.contains("ffmpeg") && msg.contains("128 B"),
            "mensagem esperada deveria conter nome do arquivo e limite formatado, obtido: {msg}"
        );
        assert!(!bin_dir.join("ffmpeg").exists());
    }

    #[test]
    fn whisper_extraction_limits_grants_higher_budget_only_to_cuda() {
        let cuda = ComputeBackend::Cuda {
            device_name: "RTX".to_string(),
            vram_mb: 8192,
            cuda_version: Some((12, 4)),
        };
        let vulkan = ComputeBackend::Vulkan {
            device_name: "Intel HD".to_string(),
        };

        assert_eq!(
            whisper_extraction_limits(&cuda),
            (1_536 * 1024 * 1024, 4_096 * 1024 * 1024)
        );
        assert_eq!(
            whisper_extraction_limits(&vulkan),
            (MAX_EXTRACTED_FILE_BYTES, MAX_EXTRACTED_ARCHIVE_BYTES)
        );
        assert_eq!(
            whisper_extraction_limits(&ComputeBackend::Cpu),
            (MAX_EXTRACTED_FILE_BYTES, MAX_EXTRACTED_ARCHIVE_BYTES)
        );
        assert_eq!(
            DependencyItem::WhisperCli { backend: cuda }.approx_size_label(),
            "~700 MB"
        );
    }

    #[test]
    fn extract_tar_ignores_symlinks_and_extracts_only_regular_files() {
        let dir = tempfile::tempdir().unwrap();
        let tar_path = dir.path().join("pkg.tar.gz");
        let bin_dir = dir.path().join("bin");

        {
            let f = File::create(&tar_path).unwrap();
            let enc = flate2::write::GzEncoder::new(f, flate2::Compression::default());
            let mut builder = tar::Builder::new(enc);

            let mut sym = tar::Header::new_gnu();
            sym.set_entry_type(tar::EntryType::Symlink);
            sym.set_size(0);
            sym.set_mode(0o777);
            sym.set_cksum();
            builder
                .append_link(&mut sym, "ffmpeg", "/etc/passwd")
                .unwrap();

            let data = b"regular-ffprobe";
            let mut reg = tar::Header::new_gnu();
            reg.set_entry_type(tar::EntryType::Regular);
            reg.set_size(data.len() as u64);
            reg.set_mode(0o755);
            reg.set_cksum();
            builder.append_data(&mut reg, "ffprobe", &data[..]).unwrap();
            builder.finish().unwrap();
        }

        extract_binaries_by_name(
            &tar_path,
            &bin_dir,
            &["ffmpeg".to_string(), "ffprobe".to_string()],
            "tar-test",
        )
        .unwrap();
        assert!(!bin_dir.join("ffmpeg").exists());
        assert_eq!(fs::read(bin_dir.join("ffprobe")).unwrap(), b"regular-ffprobe");
    }
}
