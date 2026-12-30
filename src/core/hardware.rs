use crate::core::types::{ComputeBackend, ResourceProfile, WhisperModel};
use serde::{Deserialize, Serialize};
use std::process::Command;
use sysinfo::System;

/// Informações detectadas do computador.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareInfo {
    pub cpu_brand: String,
    pub physical_cores: usize,
    pub logical_cores: usize,
    pub total_ram_mb: u64,
    pub available_ram_mb: u64,
    pub detected_backends: Vec<ComputeBackend>,
    pub recommended_backend: ComputeBackend,
}

impl HardwareInfo {
    /// Detecta CPU, RAM e GPUs (CUDA / Vulkan / fallback CPU).
    pub fn detect(selected_model: WhisperModel) -> Self {
        let mut sys = System::new_all();
        sys.refresh_cpu_all();
        sys.refresh_memory();

        let logical_cores = sys.cpus().len().max(1);
        let physical_cores = sys.physical_core_count().unwrap_or(logical_cores).max(1);
        let cpu_brand = sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "CPU genérica".to_string());

        let total_ram_mb = sys.total_memory() / (1024 * 1024);
        let available_ram_mb = sys.available_memory() / (1024 * 1024);

        let mut detected_backends = Vec::new();
        detected_backends.extend(probe_cuda());
        detected_backends.extend(probe_vulkan());
        detected_backends.push(ComputeBackend::Cpu);

        let recommended_backend = select_backend(&detected_backends, selected_model);

        Self {
            cpu_brand,
            physical_cores,
            logical_cores,
            total_ram_mb,
            available_ram_mb,
            detected_backends,
            recommended_backend,
        }
    }

    pub fn recompute_backend(&mut self, model: WhisperModel) {
        self.recommended_backend = select_backend(&self.detected_backends, model);
    }
}

/// Calcula a quantidade segura de threads para não monopolizar o computador.
pub fn recommended_threads(physical_cores: usize, profile: ResourceProfile) -> usize {
    let cores = physical_cores.max(1);
    let ratio = match profile {
        ResourceProfile::Light => 35,
        ResourceProfile::Balanced => 60,
        ResourceProfile::Maximum => 85,
    };
    let raw = (cores * ratio) / 100;
    let capped = if profile == ResourceProfile::Balanced && cores >= 4 {
        raw.min(cores - 2)
    } else if cores >= 2 {
        raw.min(cores - 1)
    } else {
        raw
    };
    capped.max(1)
}

/// Escolhe o melhor backend disponível considerando VRAM mínima do modelo.
pub fn select_backend(backends: &[ComputeBackend], model: WhisperModel) -> ComputeBackend {
    let min_vram = model.recommended_vram_mb();
    if let Some(cuda) = backends.iter().find(|b| match b {
        ComputeBackend::Cuda { vram_mb, .. } => *vram_mb >= min_vram,
        _ => false,
    }) {
        return cuda.clone();
    }
    if let Some(vulkan) = backends
        .iter()
        .find(|b| matches!(b, ComputeBackend::Vulkan { .. }))
    {
        return vulkan.clone();
    }
    ComputeBackend::Cpu
}

/// Faz parsing da saída do `nvidia-smi --query-gpu=name,memory.total --format=csv,noheader,nounits`.
pub fn parse_nvidia_smi_output(output: &str) -> Vec<ComputeBackend> {
    output
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let (name, vram) = trimmed.split_once(',')?;
            let device_name = name.trim();
            let vram_mb = vram.trim().parse::<u64>().ok()?;
            if device_name.is_empty() {
                return None;
            }
            Some(ComputeBackend::Cuda {
                device_name: device_name.to_string(),
                vram_mb,
                cuda_version: None,
            })
        })
        .collect()
}

/// Extrai a versão máxima de CUDA suportada pelo driver a partir do cabeçalho padrão do `nvidia-smi`.
pub fn parse_nvidia_smi_cuda_version(output: &str) -> Option<(u32, u32)> {
    let marker = "CUDA Version:";
    let idx = output.find(marker)?;
    let rest = output[idx + marker.len()..].trim_start();
    let token: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let (maj, min) = token.split_once('.')?;
    let major = maj.parse::<u32>().ok()?;
    let minor = min.parse::<u32>().ok()?;
    Some((major, minor))
}

/// Faz parsing do nome das GPUs físicas em saídas do `vulkaninfo --summary`.
pub fn parse_vulkaninfo_output(output: &str) -> Vec<ComputeBackend> {
    let mut results = Vec::new();
    let mut is_cpu = false;
    let mut pending_name: Option<String> = None;

    let flush = |results: &mut Vec<ComputeBackend>, is_cpu: bool, name: &mut Option<String>| {
        if let Some(device_name) = name.take() {
            let lower = device_name.to_lowercase();
            if !is_cpu && !lower.contains("llvmpipe") && !lower.contains("swiftshader") {
                results.push(ComputeBackend::Vulkan { device_name });
            }
        }
    };

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("GPU") && trimmed.ends_with(':') {
            flush(&mut results, is_cpu, &mut pending_name);
            is_cpu = false;
        } else if let Some(val) = trimmed.strip_prefix("deviceType") {
            let v = val.trim_start_matches([' ', '=']);
            is_cpu = v.contains("PHYSICAL_DEVICE_TYPE_CPU");
        } else if let Some(val) = trimmed.strip_prefix("deviceName") {
            let v = val.trim_start_matches([' ', '=']).trim();
            if !v.is_empty() {
                pending_name = Some(v.to_string());
            }
        }
    }
    flush(&mut results, is_cpu, &mut pending_name);
    results
}

fn probe_cuda_driver_version() -> Option<(u32, u32)> {
    let mut cmd = Command::new("nvidia-smi");
    configure_low_priority(&mut cmd);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse_nvidia_smi_cuda_version(&String::from_utf8_lossy(&out.stdout))
}

fn probe_cuda() -> Vec<ComputeBackend> {
    let mut cmd = Command::new("nvidia-smi");
    cmd.args([
        "--query-gpu=name,memory.total",
        "--format=csv,noheader,nounits",
    ]);
    configure_low_priority(&mut cmd);
    let mut devices = match cmd.output() {
        Ok(out) if out.status.success() => {
            parse_nvidia_smi_output(&String::from_utf8_lossy(&out.stdout))
        }
        _ => Vec::new(),
    };
    if !devices.is_empty() {
        let cuda_ver = probe_cuda_driver_version();
        for dev in &mut devices {
            if let ComputeBackend::Cuda { cuda_version, .. } = dev {
                *cuda_version = cuda_ver;
            }
        }
    }
    devices
}

fn probe_vulkan() -> Vec<ComputeBackend> {
    let mut cmd = Command::new("vulkaninfo");
    cmd.arg("--summary");
    configure_low_priority(&mut cmd);
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let parsed = parse_vulkaninfo_output(&String::from_utf8_lossy(&out.stdout));
            if !parsed.is_empty() {
                return parsed;
            }
        }
    }
    probe_vulkan_fallback()
}

#[cfg(target_os = "linux")]
fn probe_vulkan_fallback() -> Vec<ComputeBackend> {
    let has_loader = std::path::Path::new("/usr/lib/x86_64-linux-gnu/libvulkan.so.1").exists()
        || std::path::Path::new("/usr/lib/libvulkan.so.1").exists()
        || std::path::Path::new("/usr/lib64/libvulkan.so.1").exists();
    if !has_loader {
        return Vec::new();
    }
    let has_gpu_node = std::fs::read_dir("/dev/dri")
        .ok()
        .map(|entries| {
            entries
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("renderD"))
        })
        .unwrap_or(false);
    if has_gpu_node {
        vec![ComputeBackend::Vulkan {
            device_name: "GPU Vulkan detectada".to_string(),
        }]
    } else {
        Vec::new()
    }
}

#[cfg(target_os = "windows")]
fn probe_vulkan_fallback() -> Vec<ComputeBackend> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
    let dll = std::path::Path::new(&windir)
        .join("System32")
        .join("vulkan-1.dll");
    if dll.exists() {
        vec![ComputeBackend::Vulkan {
            device_name: "GPU Vulkan detectada".to_string(),
        }]
    } else {
        Vec::new()
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn probe_vulkan_fallback() -> Vec<ComputeBackend> {
    Vec::new()
}

/// Configura prioridade baixa no processo filho (nice +10 no Linux / BelowNormal + CREATE_NO_WINDOW no Windows).
#[cfg(unix)]
pub fn configure_low_priority(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    unsafe {
        cmd.pre_exec(|| {
            libc::setpriority(libc::PRIO_PROCESS, 0, 10);
            Ok(())
        });
    }
}

#[cfg(windows)]
pub fn configure_low_priority(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
    cmd.creation_flags(BELOW_NORMAL_PRIORITY_CLASS | CREATE_NO_WINDOW);
}

#[cfg(not(any(unix, windows)))]
pub fn configure_low_priority(_cmd: &mut Command) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_respect_resource_profiles_and_leave_headroom() {
        assert_eq!(recommended_threads(1, ResourceProfile::Light), 1);
        assert_eq!(recommended_threads(1, ResourceProfile::Balanced), 1);
        assert_eq!(recommended_threads(1, ResourceProfile::Maximum), 1);

        assert_eq!(recommended_threads(8, ResourceProfile::Light), 2);
        assert_eq!(recommended_threads(8, ResourceProfile::Balanced), 4);
        assert_eq!(recommended_threads(8, ResourceProfile::Maximum), 6);

        assert_eq!(recommended_threads(4, ResourceProfile::Balanced), 2);
        assert_eq!(recommended_threads(16, ResourceProfile::Balanced), 9);
    }

    #[test]
    fn select_backend_prefers_cuda_with_enough_vram_then_vulkan_then_cpu() {
        let cuda_8g = ComputeBackend::Cuda {
            device_name: "RTX 4060".to_string(),
            vram_mb: 8192,
            cuda_version: Some((12, 4)),
        };
        let vulkan = ComputeBackend::Vulkan {
            device_name: "AMD Radeon RX 6600".to_string(),
        };
        assert_eq!(
            select_backend(&[vulkan.clone(), cuda_8g.clone()], WhisperModel::LargeV3),
            cuda_8g
        );

        let cuda_2g = ComputeBackend::Cuda {
            device_name: "MX450".to_string(),
            vram_mb: 2048,
            cuda_version: None,
        };
        assert_eq!(
            select_backend(&[cuda_2g.clone(), vulkan.clone()], WhisperModel::LargeV3),
            vulkan
        );
        assert_eq!(
            select_backend(&[cuda_2g], WhisperModel::LargeV3),
            ComputeBackend::Cpu
        );
        assert_eq!(select_backend(&[], WhisperModel::Small), ComputeBackend::Cpu);
    }

    #[test]
    fn parse_nvidia_smi_extracts_name_and_vram() {
        let raw = "NVIDIA GeForce RTX 3060, 12288\nNVIDIA GeForce GTX 1650, 4096\n";
        let res = parse_nvidia_smi_output(raw);
        assert_eq!(res.len(), 2);
        assert_eq!(
            res[0],
            ComputeBackend::Cuda {
                device_name: "NVIDIA GeForce RTX 3060".to_string(),
                vram_mb: 12288,
                cuda_version: None,
            }
        );
    }

    #[test]
    fn parse_nvidia_smi_cuda_version_extracts_major_minor() {
        let sample_122 = "| NVIDIA-SMI 536.23   Driver Version: 536.23   CUDA Version: 12.2     |";
        let sample_118 = "| NVIDIA-SMI 522.06   Driver Version: 522.06   CUDA Version: 11.8     |";
        let sample_126 = "| NVIDIA-SMI 560.94   Driver Version: 560.94   CUDA Version: 12.6     |";
        assert_eq!(parse_nvidia_smi_cuda_version(sample_122), Some((12, 2)));
        assert_eq!(parse_nvidia_smi_cuda_version(sample_118), Some((11, 8)));
        assert_eq!(parse_nvidia_smi_cuda_version(sample_126), Some((12, 6)));
        assert_eq!(parse_nvidia_smi_cuda_version("sem versão aqui"), None);
    }

    #[test]
    fn parse_vulkaninfo_filters_cpu_llvmpipe_devices() {
        let raw = r#"
GPU0:
    deviceType = PHYSICAL_DEVICE_TYPE_DISCRETE_GPU
    deviceName = AMD Radeon RX 7600
GPU1:
    deviceType = PHYSICAL_DEVICE_TYPE_CPU
    deviceName = llvmpipe (LLVM 17.0.6, 256 bits)
"#;
        let res = parse_vulkaninfo_output(raw);
        assert_eq!(
            res,
            vec![ComputeBackend::Vulkan {
                device_name: "AMD Radeon RX 7600".to_string(),
            }]
        );
    }
}
