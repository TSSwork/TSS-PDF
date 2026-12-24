use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DefinitionImportError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid definition package: {0}")]
    InvalidPackage(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinitionImportResult {
    pub activated_file: PathBuf,
    pub header_summary: String,
}

/// Imports a ClamAV `.cvd` or `.cld` definition file from local disk or USB.
/// Validates the official `ClamAV-VDB:` 512-byte header before activation so an invalid
/// or truncated file never replaces or corrupts the existing working definition set.
pub fn import_clamav_definition(
    source_file: &Path,
    active_db_dir: &Path,
) -> Result<DefinitionImportResult, DefinitionImportError> {
    let ext = source_file
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "cvd" | "cld" | "cud") {
        return Err(DefinitionImportError::InvalidPackage(format!(
            "unsupported definition extension '.{ext}'; expected .cvd, .cld, or .cud"
        )));
    }

    let bytes = fs::read(source_file)?;
    if bytes.len() < 512 || !bytes.starts_with(b"ClamAV-VDB:") {
        return Err(DefinitionImportError::InvalidPackage(
            "missing valid ClamAV-VDB header; existing definitions preserved".to_string(),
        ));
    }

    let header_summary = String::from_utf8_lossy(&bytes[..bytes.len().min(128)])
        .trim_end_matches('\0')
        .trim()
        .to_string();

    fs::create_dir_all(active_db_dir)?;
    let filename = source_file
        .file_name()
        .ok_or_else(|| DefinitionImportError::InvalidPackage("missing filename".to_string()))?;
    let target = active_db_dir.join(filename);
    let stage = active_db_dir.join(format!(".{}.stage", filename.to_string_lossy()));

    fs::write(&stage, &bytes)?;
    fs::rename(&stage, &target)?;

    Ok(DefinitionImportResult {
        activated_file: target,
        header_summary,
    })
}
