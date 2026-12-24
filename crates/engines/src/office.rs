use crate::EngineError;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExcelToPdfOptions {
    pub selected_sheets: Option<Vec<String>>,
    pub respect_print_areas: bool,
    pub fit_to_page_width: bool,
}

impl Default for ExcelToPdfOptions {
    fn default() -> Self {
        Self {
            selected_sheets: None,
            respect_print_areas: true,
            fit_to_page_width: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct OfficeConversionResult {
    pub output_pdf: PathBuf,
    pub warnings: Vec<String>,
}

pub trait OfficeToPdfEngine: Send + Sync {
    fn convert_to_pdf(
        &self,
        input: &Path,
        output_pdf: &Path,
        fit_to_page_width: bool,
    ) -> Result<OfficeConversionResult, EngineError>;
}

/// Real local LibreOffice headless adapter using an isolated per-job user profile
/// so it never collides with an open desktop LibreOffice session or executes remote links.
pub struct LibreOfficeAdapter {
    pub binary_path: PathBuf,
}

impl LibreOfficeAdapter {
    pub fn system_default() -> Self {
        Self {
            binary_path: PathBuf::from("libreoffice"),
        }
    }

    pub fn is_available(&self) -> bool {
        Command::new(&self.binary_path)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }
}

impl OfficeToPdfEngine for LibreOfficeAdapter {
    fn convert_to_pdf(
        &self,
        input: &Path,
        output_pdf: &Path,
        fit_to_page_width: bool,
    ) -> Result<OfficeConversionResult, EngineError> {
        if !self.is_available() {
            return Err(EngineError::Unavailable(
                "libreoffice binary not installed".to_string(),
            ));
        }

        let work = tempfile::TempDir::new()?;
        let profile_dir = work.path().join("lo-profile");
        let out_dir = work.path().join("out");
        fs::create_dir_all(&profile_dir)?;
        fs::create_dir_all(&out_dir)?;

        let profile_url = format!("file://{}", profile_dir.display());
        let convert_spec = if fit_to_page_width {
            "pdf:calc_pdf_Export:{\"SinglePageSheets\":{\"type\":\"boolean\",\"value\":\"false\"}}"
        } else {
            "pdf"
        };

        let out = Command::new(&self.binary_path)
            .arg(format!("-env:UserInstallation={profile_url}"))
            .arg("--headless")
            .arg("--norestore")
            .arg("--nolockcheck")
            .arg("--nodefault")
            .arg("--nofirststartwizard")
            .arg("--convert-to")
            .arg(convert_spec)
            .arg("--outdir")
            .arg(&out_dir)
            .arg(input)
            .output()?;

        if !out.status.success() {
            return Err(EngineError::Pdf(format!(
                "libreoffice conversion failed: {}",
                String::from_utf8_lossy(&out.stderr)
            )));
        }

        let generated = fs::read_dir(&out_dir)?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("pdf"))
            .ok_or_else(|| EngineError::Pdf("libreoffice produced no PDF output".to_string()))?;

        fs::copy(&generated, output_pdf)?;
        let mut warnings = Vec::new();
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if !stderr.is_empty() {
            warnings.push(stderr);
        }
        Ok(OfficeConversionResult {
            output_pdf: output_pdf.to_path_buf(),
            warnings,
        })
    }
}
