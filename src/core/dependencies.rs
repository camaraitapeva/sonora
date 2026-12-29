use crate::core::types::{ComputeBackend, WhisperModel};
use directories::ProjectDirs;
use reqwest::blocking::Client;
use reqwest::header::{CONTENT_LENGTH, RANGE};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use thiserror::Error;

pub const FFMPEG_LINUX_URL: &str =
    "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz";
pub const FFMPEG_WINDOWS_URL: &str =
    "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip";

pub const WHISPER_RELEASES_API: &str =
    "https://api.github.com/repos/ggml-org/whisper.cpp/releases/latest";

// Modelos compactos e públicos de diarização (ONNX compatíveis com ONNX Runtime).
pub const DIARIZATION_SEGMENTATION_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2";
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
        Ok(())
    }

    pub fn presets_file(&self) -> PathBuf {
        self.config_dir.join("presets.json")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }

    pub fn whisper_model_path(&self, model: WhisperModel) -> PathBuf {
        self.whisper_models_dir.join(model.filename())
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
                ComputeBackend::Cuda { .. } => "~280 MB",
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
            "Não encontrado localmente — será baixado automaticamente.".to_string()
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
        } else {
            format!(
                "Motor {} não encontrado — será baixado automaticamente.",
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
            "Arquivo parcial/incompleto — será retomado automaticamente.".to_string()
        } else {
            "Não encontrado — será baixado automaticamente.".to_string()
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
                "Pacote ONNX ausente — será baixado automaticamente.".to_string()
            },
        });
    }

    DependencyStatusReport { items }
}

/// Seleciona a melhor URL de asset do `ggml-org/whisper.cpp` para o SO e backend informados.
pub fn select_whisper_release_asset(
    asset_names: &[(String, String)],
    target_os: &str,
    backend: &ComputeBackend,
) -> Option<(String, String)> {
    let os_tokens: &[&str] = match target_os {
        "windows" => &["win", "x64"],
        _ => &["linux", "x64"],
    };
    let preferred_tokens: &[&str] = match backend {
        ComputeBackend::Cuda { .. } => &["cuda", "cublas"],
        ComputeBackend::Vulkan { .. } => &["vulkan"],
        ComputeBackend::Cpu => &["bin"],
    };

    let matches_os = |name: &str| {
        let l = name.to_lowercase();
        let is_archive = l.ends_with(".zip") || l.ends_with(".tar.gz") || l.ends_with(".tar.xz");
        is_archive && os_tokens.iter().all(|tok| l.contains(tok))
    };

    // 1. Tenta match exato do backend preferido (CUDA/Vulkan).
    if backend.uses_gpu() {
        if let Some(found) = asset_names.iter().find(|(n, _)| {
            let l = n.to_lowercase();
            matches_os(n) && preferred_tokens.iter().any(|tok| l.contains(tok))
        }) {
            return Some(found.clone());
        }
    }
    // 2. Fallback para build binária padrão CPU (ou sem sufixo cuda/vulkan).
    asset_names
        .iter()
        .find(|(n, _)| {
            let l = n.to_lowercase();
            matches_os(n) && !l.contains("cuda") && !l.contains("cublas") && !l.contains("blas")
        })
        .cloned()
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
    let client = Client::builder()
        .user_agent("Sonora/0.1 (+https://github.com/sonora-app)")
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(3600))
        .build()
        .map_err(|e| DependencyError::Network {
            item: "HTTP".to_string(),
            message: e.to_string(),
        })?;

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
                extract_binaries_by_name(
                    &archive_path,
                    &paths.bin_dir,
                    &[exe_name("ffmpeg"), exe_name("ffprobe")],
                    &item.display_name(),
                )?;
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
                extract_whisper_archive(&archive_path, &paths.bin_dir, &item.display_name())?;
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
                extract_onnxruntime_lib(&ort_archive, &paths.bin_dir, &lib_names)?;
                let _ = fs::remove_file(&ort_archive);

                download_file_resumable(
                    &client,
                    DIARIZATION_EMBEDDING_URL,
                    &paths.diarization_embedding_model(),
                    "Modelo ONNX de identificação de voz",
                    cancel,
                    &mut on_progress,
                )?;
            }
        }
    }
    Ok(())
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
            message: e.to_string(),
        })?;
    if !resp.status().is_success() {
        return Err(DependencyError::Network {
            item: "whisper.cpp release API".to_string(),
            message: format!("HTTP {}", resp.status()),
        });
    }
    let val: serde_json::Value = resp.json().map_err(|e| DependencyError::Network {
        item: "whisper.cpp release API".to_string(),
        message: e.to_string(),
    })?;
    let assets: Vec<(String, String)> = val["assets"]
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

    let os = if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    };
    select_whisper_release_asset(&assets, os, backend).ok_or_else(|| DependencyError::Network {
        item: "whisper.cpp".to_string(),
        message: format!(
            "Nenhum pacote pré-compilado compatível encontrado para {} / {}.",
            os,
            backend.short_name()
        ),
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
        message: e.to_string(),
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

fn extract_binaries_by_name(
    archive_path: &Path,
    bin_dir: &Path,
    wanted_names: &[String],
    label: &str,
) -> Result<(), DependencyError> {
    fs::create_dir_all(bin_dir)?;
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
            let fname = Path::new(entry.name())
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            if wanted_names.iter().any(|w| w.eq_ignore_ascii_case(&fname)) {
                let target = bin_dir.join(&fname);
                let mut out = File::create(&target)?;
                std::io::copy(&mut entry, &mut out)?;
                set_executable(&target);
            }
        }
    } else if lower.ends_with(".tar.xz") {
        let file = File::open(archive_path)?;
        let decompressor = xz2::read::XzDecoder::new(file);
        extract_tar_matching(decompressor, bin_dir, wanted_names, label)?;
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let file = File::open(archive_path)?;
        let decompressor = flate2::read::GzDecoder::new(file);
        extract_tar_matching(decompressor, bin_dir, wanted_names, label)?;
    }
    Ok(())
}

fn extract_tar_matching<R: Read>(
    reader: R,
    bin_dir: &Path,
    wanted_names: &[String],
    label: &str,
) -> Result<(), DependencyError> {
    let mut archive = tar::Archive::new(reader);
    let entries = archive.entries().map_err(|e| DependencyError::Extract {
        item: label.to_string(),
        message: e.to_string(),
    })?;
    for entry_res in entries {
        let mut entry = entry_res.map_err(|e| DependencyError::Extract {
            item: label.to_string(),
            message: e.to_string(),
        })?;
        let fname = entry
            .path()
            .ok()
            .and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();
        if wanted_names.iter().any(|w| w.eq_ignore_ascii_case(&fname)) {
            let target = bin_dir.join(&fname);
            entry.unpack(&target)?;
            set_executable(&target);
        }
    }
    Ok(())
}

fn extract_whisper_archive(
    archive_path: &Path,
    bin_dir: &Path,
    label: &str,
) -> Result<(), DependencyError> {
    fs::create_dir_all(bin_dir)?;
    let lower = archive_path.to_string_lossy().to_lowercase();
    let keep = |fname: &str| {
        let fl = fname.to_lowercase();
        fl == "whisper-cli"
            || fl == "whisper-cli.exe"
            || fl.ends_with(".dll")
            || fl.contains(".so")
    };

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
            let fname = Path::new(entry.name())
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            if keep(&fname) {
                let target = bin_dir.join(&fname);
                let mut out = File::create(&target)?;
                std::io::copy(&mut entry, &mut out)?;
                set_executable(&target);
            }
        }
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let file = File::open(archive_path)?;
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
        for entry_res in archive.entries().map_err(|e| DependencyError::Extract {
            item: label.to_string(),
            message: e.to_string(),
        })? {
            let mut entry = entry_res.map_err(|e| DependencyError::Extract {
                item: label.to_string(),
                message: e.to_string(),
            })?;
            let fname = entry
                .path()
                .ok()
                .and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_string()))
                .unwrap_or_default();
            if keep(&fname) {
                let target = bin_dir.join(&fname);
                entry.unpack(&target)?;
                set_executable(&target);
            }
        }
    }
    Ok(())
}

fn extract_onnxruntime_lib(
    archive_path: &Path,
    bin_dir: &Path,
    wanted: &[String],
) -> Result<(), DependencyError> {
    extract_binaries_by_name(archive_path, bin_dir, wanted, "ONNX Runtime")?;
    // No Linux, o pacote traz libonnxruntime.so.1.20.1 — copiamos/renomeamos se necessário.
    #[cfg(unix)]
    {
        let target = bin_dir.join("libonnxruntime.so");
        if !target.exists() {
            let file = File::open(archive_path)?;
            let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
            if let Ok(entries) = archive.entries() {
                for entry_res in entries.flatten() {
                    let mut entry = entry_res;
                    let fname = entry
                        .path()
                        .ok()
                        .and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_string()))
                        .unwrap_or_default();
                    if fname.starts_with("libonnxruntime.so.") {
                        let _ = entry.unpack(&target);
                        break;
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
fn set_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(perms.mode() | 0o755);
        let _ = fs::set_permissions(path, perms);
    }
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
        // Nota: assets sem token explícito "win" retornam None em filtro estrito.
        let win_assets = vec![
            (
                "whisper-win-x64-bin.zip".to_string(),
                "https://example/win-cpu.zip".to_string(),
            ),
            (
                "whisper-win-x64-cuda.zip".to_string(),
                "https://example/win-cuda.zip".to_string(),
            ),
            (
                "whisper-win-x64-vulkan.zip".to_string(),
                "https://example/win-vulkan.zip".to_string(),
            ),
        ];
        let cuda = ComputeBackend::Cuda {
            device_name: "RTX".to_string(),
            vram_mb: 8192,
        };
        assert_eq!(
            select_whisper_release_asset(&win_assets, "windows", &cuda)
                .unwrap()
                .0,
            "whisper-win-x64-cuda.zip"
        );
        let vulkan = ComputeBackend::Vulkan {
            device_name: "AMD".to_string(),
        };
        assert_eq!(
            select_whisper_release_asset(&win_assets, "windows", &vulkan)
                .unwrap()
                .0,
            "whisper-win-x64-vulkan.zip"
        );
        assert_eq!(
            select_whisper_release_asset(&win_assets, "windows", &ComputeBackend::Cpu)
                .unwrap()
                .0,
            "whisper-win-x64-bin.zip"
        );
        assert!(select_whisper_release_asset(&assets, "windows", &ComputeBackend::Cpu).is_none());
    }
}
