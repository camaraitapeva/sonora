use crate::core::types::{Language, TranscriptSegment, WhisperModel};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use thiserror::Error;

const SAMPLE_WINDOW_BYTES: usize = 65_536;

#[derive(Debug, Error)]
pub enum CheckpointError {
    #[error("Erro de E/S no checkpoint: {0}")]
    Io(#[from] std::io::Error),
    #[error("Erro ao processar JSON de checkpoint: {0}")]
    Json(#[from] serde_json::Error),
}

/// Estado persistido de uma transcrição para retomada incremental.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptionCheckpoint {
    pub key: String,
    pub source_file: String,
    pub model_id: String,
    pub language_code: String,
    pub total_chunks: usize,
    pub completed_chunks: BTreeMap<usize, Vec<TranscriptSegment>>,
    pub updated_at_iso: String,
}

impl TranscriptionCheckpoint {
    pub fn new(
        key: String,
        source_file: String,
        model: WhisperModel,
        language: Language,
        total_chunks: usize,
    ) -> Self {
        Self {
            key,
            source_file,
            model_id: model.id().to_string(),
            language_code: language.whisper_code().to_string(),
            total_chunks,
            completed_chunks: BTreeMap::new(),
            updated_at_iso: Utc::now().to_rfc3339(),
        }
    }

    pub fn record_chunk(&mut self, chunk_index: usize, segments: Vec<TranscriptSegment>) {
        self.completed_chunks.insert(chunk_index, segments);
        self.updated_at_iso = Utc::now().to_rfc3339();
    }

    pub fn is_chunk_done(&self, chunk_index: usize) -> bool {
        self.completed_chunks.contains_key(&chunk_index)
    }

    pub fn merged_segments(&self) -> Vec<TranscriptSegment> {
        self.completed_chunks
            .values()
            .flat_map(|segs| segs.iter().cloned())
            .collect()
    }

    pub fn save_atomic(&self, checkpoint_dir: &Path) -> Result<PathBuf, CheckpointError> {
        fs::create_dir_all(checkpoint_dir)?;
        crate::core::security::restrict_dir_permissions(checkpoint_dir);
        let target = checkpoint_path(checkpoint_dir, &self.key);
        let tmp = target.with_extension("json.tmp");
        let payload = serde_json::to_string_pretty(self)?;
        fs::write(&tmp, payload)?;
        crate::core::security::restrict_file_permissions(&tmp);
        fs::rename(tmp, &target)?;
        Ok(target)
    }

    pub fn load(checkpoint_dir: &Path, key: &str) -> Result<Option<Self>, CheckpointError> {
        let target = checkpoint_path(checkpoint_dir, key);
        if !target.exists() {
            return Ok(None);
        }
        let raw = crate::core::security::read_to_string_limited(
            &target,
            crate::core::security::MAX_TRANSCRIPT_JSON_BYTES,
        )?;
        let cp: Self = serde_json::from_str(&raw)?;
        Ok(Some(cp))
    }

    pub fn remove(checkpoint_dir: &Path, key: &str) -> Result<(), CheckpointError> {
        let target = checkpoint_path(checkpoint_dir, key);
        if target.exists() {
            fs::remove_file(target)?;
        }
        Ok(())
    }
}

fn checkpoint_path(checkpoint_dir: &Path, key: &str) -> PathBuf {
    checkpoint_dir.join(format!("{}.json", key))
}

/// Calcula uma chave determinística baseada no conteúdo parcial, tamanho, nome, modelo e idioma.
pub fn compute_checkpoint_key(
    path: &Path,
    model: WhisperModel,
    language: Language,
) -> Result<String, CheckpointError> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut hasher = Sha256::new();

    if let Some(name) = path.file_name() {
        hasher.update(name.to_string_lossy().as_bytes());
    }
    hasher.update(size.to_le_bytes());
    hasher.update(model.id().as_bytes());
    hasher.update(language.whisper_code().as_bytes());

    let mut buf = vec![0u8; SAMPLE_WINDOW_BYTES];
    let head = file.read(&mut buf)?;
    hasher.update(&buf[..head]);

    if size > SAMPLE_WINDOW_BYTES as u64 {
        let offset = size.saturating_sub(SAMPLE_WINDOW_BYTES as u64);
        file.seek(SeekFrom::Start(offset))?;
        let tail = file.read(&mut buf)?;
        hasher.update(&buf[..tail]);
    }

    let digest = hasher.finalize();
    Ok(hex::encode(&digest[..16]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_is_deterministic_and_sensitive_to_model_and_language() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sessao.wav");
        std::fs::write(&file, b"conteudo-audio-de-teste-1234567890").unwrap();

        let k1 = compute_checkpoint_key(&file, WhisperModel::LargeV3Turbo, Language::PtBr).unwrap();
        let k2 = compute_checkpoint_key(&file, WhisperModel::LargeV3Turbo, Language::PtBr).unwrap();
        let k3 = compute_checkpoint_key(&file, WhisperModel::LargeV3, Language::PtBr).unwrap();
        let k4 = compute_checkpoint_key(&file, WhisperModel::LargeV3Turbo, Language::En).unwrap();

        assert_eq!(k1, k2);
        assert_ne!(k1, k3);
        assert_ne!(k1, k4);
    }

    #[test]
    fn save_load_merge_and_remove_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let key = "abc123".to_string();
        let mut cp = TranscriptionCheckpoint::new(
            key.clone(),
            "sessao.mp4".to_string(),
            WhisperModel::LargeV3Turbo,
            Language::PtBr,
            2,
        );

        cp.record_chunk(
            1,
            vec![TranscriptSegment {
                start_ms: 5000,
                end_ms: 8000,
                text: "Segundo bloco.".to_string(),
                speaker: None,
            }],
        );
        cp.record_chunk(
            0,
            vec![TranscriptSegment {
                start_ms: 0,
                end_ms: 3000,
                text: "Primeiro bloco.".to_string(),
                speaker: None,
            }],
        );
        assert!(cp.is_chunk_done(0));
        assert!(cp.is_chunk_done(1));
        assert!(!cp.is_chunk_done(2));

        cp.save_atomic(dir.path()).unwrap();
        let loaded = TranscriptionCheckpoint::load(dir.path(), &key)
            .unwrap()
            .expect("checkpoint deve existir");
        let merged = loaded.merged_segments();
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].text, "Primeiro bloco.");
        assert_eq!(merged[1].text, "Segundo bloco.");

        TranscriptionCheckpoint::remove(dir.path(), &key).unwrap();
        assert!(TranscriptionCheckpoint::load(dir.path(), &key)
            .unwrap()
            .is_none());
    }
}
