use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// Idioma de transcrição suportado pelo Whisper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    PtBr,
    Auto,
    En,
    Es,
    Fr,
    De,
    It,
}

impl Language {
    pub const ALL: &'static [Language] = &[
        Language::PtBr,
        Language::Auto,
        Language::En,
        Language::Es,
        Language::Fr,
        Language::De,
        Language::It,
    ];

    pub fn whisper_code(self) -> &'static str {
        match self {
            Language::PtBr => "pt",
            Language::Auto => "auto",
            Language::En => "en",
            Language::Es => "es",
            Language::Fr => "fr",
            Language::De => "de",
            Language::It => "it",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Language::PtBr => "Português (pt-BR)",
            Language::Auto => "Detectar automaticamente",
            Language::En => "Inglês (en)",
            Language::Es => "Espanhol (es)",
            Language::Fr => "Francês (fr)",
            Language::De => "Alemão (de)",
            Language::It => "Italiano (it)",
        }
    }
}

/// Modelo binário GGML do whisper.cpp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WhisperModel {
    #[default]
    LargeV3Turbo,
    LargeV3,
    Medium,
    Small,
}

impl WhisperModel {
    pub const ALL: &'static [WhisperModel] = &[
        WhisperModel::LargeV3Turbo,
        WhisperModel::LargeV3,
        WhisperModel::Medium,
        WhisperModel::Small,
    ];

    pub fn id(self) -> &'static str {
        match self {
            WhisperModel::LargeV3Turbo => "large-v3-turbo",
            WhisperModel::LargeV3 => "large-v3",
            WhisperModel::Medium => "medium",
            WhisperModel::Small => "small",
        }
    }

    pub fn filename(self) -> &'static str {
        match self {
            WhisperModel::LargeV3Turbo => "ggml-large-v3-turbo.bin",
            WhisperModel::LargeV3 => "ggml-large-v3.bin",
            WhisperModel::Medium => "ggml-medium.bin",
            WhisperModel::Small => "ggml-small.bin",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            WhisperModel::LargeV3Turbo => "Large v3 Turbo (~1.6 GB - Recomendado)",
            WhisperModel::LargeV3 => "Large v3 (~3.1 GB - Precisão máxima)",
            WhisperModel::Medium => "Medium (~1.5 GB - Equilíbrio)",
            WhisperModel::Small => "Small (~466 MB - Leve / CPU modesta)",
        }
    }

    pub fn download_url(self) -> String {
        format!(
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}",
            self.filename()
        )
    }

    /// Tamanho aproximado esperado em bytes.
    pub fn approx_size_bytes(self) -> u64 {
        match self {
            WhisperModel::LargeV3Turbo => 1_624_555_275,
            WhisperModel::LargeV3 => 3_095_033_483,
            WhisperModel::Medium => 1_533_763_059,
            WhisperModel::Small => 487_601_967,
        }
    }

    /// Tamanho mínimo razoável (90% do aproximado) para validar arquivo não truncado.
    pub fn min_valid_bytes(self) -> u64 {
        (self.approx_size_bytes() as f64 * 0.90) as u64
    }

    /// VRAM recomendada em MB para rodar confortavelmente na GPU.
    pub fn recommended_vram_mb(self) -> u64 {
        match self {
            WhisperModel::LargeV3Turbo => 3_200,
            WhisperModel::LargeV3 => 5_500,
            WhisperModel::Medium => 3_000,
            WhisperModel::Small => 1_500,
        }
    }
}

/// Perfil de uso de recursos do computador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ResourceProfile {
    Light,
    #[default]
    Balanced,
    Maximum,
}

impl ResourceProfile {
    pub const ALL: &'static [ResourceProfile] = &[
        ResourceProfile::Light,
        ResourceProfile::Balanced,
        ResourceProfile::Maximum,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ResourceProfile::Light => "Leve (~35%)",
            ResourceProfile::Balanced => "Equilibrado (~60%)",
            ResourceProfile::Maximum => "Máximo (~85%)",
        }
    }
}

/// Backend de aceleração selecionado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ComputeBackend {
    Cuda {
        device_name: String,
        vram_mb: u64,
        #[serde(default)]
        cuda_version: Option<(u32, u32)>,
    },
    Vulkan {
        device_name: String,
    },
    Cpu,
}

impl ComputeBackend {
    pub fn label(&self) -> String {
        match self {
            ComputeBackend::Cuda {
                device_name,
                vram_mb,
                cuda_version,
            } => match cuda_version {
                Some((maj, min)) => {
                    format!("GPU CUDA {}.{}: {} ({} MB VRAM)", maj, min, device_name, vram_mb)
                }
                None => format!("GPU CUDA: {} ({} MB VRAM)", device_name, vram_mb),
            },
            ComputeBackend::Vulkan { device_name } => format!("GPU Vulkan: {}", device_name),
            ComputeBackend::Cpu => "CPU (sem GPU aceleradora ativa)".to_string(),
        }
    }

    pub fn uses_gpu(&self) -> bool {
        !matches!(self, ComputeBackend::Cpu)
    }

    pub fn short_name(&self) -> &'static str {
        match self {
            ComputeBackend::Cuda { .. } => "CUDA",
            ComputeBackend::Vulkan { .. } => "Vulkan",
            ComputeBackend::Cpu => "CPU",
        }
    }
}

/// Formatos de saída suportados pelo Sonora.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum OutputFormat {
    PlainTxt,
    TimestampedTxt,
    Srt,
    Vtt,
    Markdown,
    Docx,
}

impl OutputFormat {
    pub const ALL: &'static [OutputFormat] = &[
        OutputFormat::PlainTxt,
        OutputFormat::TimestampedTxt,
        OutputFormat::Srt,
        OutputFormat::Vtt,
        OutputFormat::Markdown,
        OutputFormat::Docx,
    ];

    pub fn label(self) -> &'static str {
        match self {
            OutputFormat::PlainTxt => "TXT corrido (padrão)",
            OutputFormat::TimestampedTxt => "TXT com timestamps",
            OutputFormat::Srt => "SRT (legendas)",
            OutputFormat::Vtt => "VTT (legendas web)",
            OutputFormat::Markdown => "Markdown (.md)",
            OutputFormat::Docx => "Word (.docx)",
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            OutputFormat::PlainTxt => ".txt",
            OutputFormat::TimestampedTxt => "_timestamps.txt",
            OutputFormat::Srt => ".srt",
            OutputFormat::Vtt => ".vtt",
            OutputFormat::Markdown => ".md",
            OutputFormat::Docx => ".docx",
        }
    }
}

/// Configuração de saída da transcrição.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputConfig {
    pub formats: BTreeSet<OutputFormat>,
    pub break_paragraphs_on_pause: bool,
    pub pause_threshold_secs: f64,
    pub output_dir: Option<PathBuf>,
    #[serde(default)]
    pub mark_legislative_phases: bool,
    #[serde(default)]
    pub normalize_itapeva_toponyms: bool,
}

impl Default for OutputConfig {
    fn default() -> Self {
        let mut formats = BTreeSet::new();
        formats.insert(OutputFormat::PlainTxt);
        Self {
            formats,
            break_paragraphs_on_pause: true,
            pause_threshold_secs: 2.5,
            output_dir: None,
            mark_legislative_phases: false,
            normalize_itapeva_toponyms: false,
        }
    }
}

impl OutputConfig {
    /// Garante que ao menos TXT corrido esteja selecionado.
    pub fn normalized(&self) -> Self {
        let mut copy = self.clone();
        if copy.formats.is_empty() {
            copy.formats.insert(OutputFormat::PlainTxt);
        }
        if !copy.pause_threshold_secs.is_finite() || copy.pause_threshold_secs < 0.5 {
            copy.pause_threshold_secs = 2.5;
        }
        copy
    }
}

/// Segmento transcrito com timestamps absolutos em milissegundos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub speaker: Option<String>,
}

/// Bloco de áudio extraído e cortado em silêncio natural.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioChunk {
    pub index: usize,
    pub start_ms: u64,
    pub end_ms: u64,
    pub path: PathBuf,
}

/// Metadados técnicos lidos via ffprobe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioMetadata {
    pub duration_secs: f64,
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub file_size_bytes: u64,
}

/// Etapa atual do processamento de um item da fila.
#[derive(Debug, Clone, PartialEq)]
pub enum PipelineStage {
    Inspecting,
    ExtractingAudio { percent: f32 },
    SplittingAudio,
    Transcribing { chunk: usize, total: usize, chunk_percent: f32 },
    Diarizing,
    Exporting,
    Completed,
}

impl PipelineStage {
    pub fn label(&self) -> String {
        match self {
            PipelineStage::Inspecting => "Analisando arquivo de mídia...".to_string(),
            PipelineStage::ExtractingAudio { percent } => {
                format!("Extraindo e regulando áudio 16 kHz mono ({:.0}%)", percent * 100.0)
            }
            PipelineStage::SplittingAudio => {
                "Detectando silêncios e dividindo em blocos...".to_string()
            }
            PipelineStage::Transcribing {
                chunk,
                total,
                chunk_percent,
            } => {
                format!(
                    "Transcrevendo bloco {}/{} ({:.0}%)",
                    chunk,
                    total,
                    chunk_percent * 100.0
                )
            }
            PipelineStage::Diarizing => {
                "Identificando falantes (diarização ONNX)...".to_string()
            }
            PipelineStage::Exporting => "Exportando arquivos e gerando relatório...".to_string(),
            PipelineStage::Completed => "Concluído".to_string(),
        }
    }
}

/// Progresso enviado continuamente do worker para a GUI.
#[derive(Debug, Clone)]
pub struct JobProgress {
    pub file_path: PathBuf,
    pub stage: PipelineStage,
    pub overall_percent: f32,
    pub elapsed_secs: f64,
    pub eta_secs: Option<f64>,
    pub realtime_factor: Option<f64>,
}

/// Estimador puro de tempo restante (ETA) com suavização EMA.
#[derive(Debug, Clone, Default)]
pub struct EtaEstimator {
    smoothed_rate: Option<f64>,
}

impl EtaEstimator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Atualiza e retorna o ETA em segundos dado progresso em (0.0..=1.0) e tempo decorrido.
    pub fn update(&mut self, progress: f64, elapsed_secs: f64) -> Option<f64> {
        if !progress.is_finite() || !elapsed_secs.is_finite() || progress < 0.02 || elapsed_secs <= 0.5
        {
            return None;
        }
        let clamped = progress.clamp(0.0, 1.0);
        if clamped >= 0.9999 {
            return Some(0.0);
        }
        let instant_rate = clamped / elapsed_secs;
        let alpha = 0.25;
        let rate = match self.smoothed_rate {
            Some(prev) => alpha * instant_rate + (1.0 - alpha) * prev,
            None => instant_rate,
        };
        self.smoothed_rate = Some(rate);
        if rate <= 1e-9 {
            None
        } else {
            Some(((1.0 - clamped) / rate).max(0.0))
        }
    }
}

/// Formata segundos em `HH:MM:SS`.
pub fn format_duration_hms(secs: f64) -> String {
    let total = if secs.is_finite() && secs > 0.0 {
        secs.round() as u64
    } else {
        0
    };
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{:02}:{:02}:{:02}", h, m, s)
}

/// Formata milissegundos em timestamp de legenda (`HH:MM:SS,mmm` para SRT ou `.` para VTT).
pub fn format_timestamp_ms(ms: u64, separator: char) -> String {
    let hours = ms / 3_600_000;
    let minutes = (ms % 3_600_000) / 60_000;
    let seconds = (ms % 60_000) / 1_000;
    let millis = ms % 1_000;
    format!(
        "{:02}:{:02}:{:02}{}{:03}",
        hours, minutes, seconds, separator, millis
    )
}

/// Formata bytes em unidade legível (KB/MB/GB).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

/// Converte caracteres latinos acentuados e apóstrofos tipográficos para ASCII minúsculo.
pub fn fold_char_ascii(c: char) -> char {
    match c {
        'á' | 'à' | 'ã' | 'â' | 'ä' | 'Á' | 'À' | 'Ã' | 'Â' | 'Ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
        'ó' | 'ò' | 'õ' | 'ô' | 'ö' | 'Ó' | 'Ò' | 'Õ' | 'Ô' | 'Ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
        'ç' | 'Ç' => 'c',
        'ñ' | 'Ñ' => 'n',
        '’' | '‘' => '\'',
        other => other.to_ascii_lowercase(),
    }
}

/// Converte toda a string para ASCII minúsculo sem acentos.
pub fn fold_ascii_lower(s: &str) -> String {
    s.chars().map(fold_char_ascii).collect()
}
