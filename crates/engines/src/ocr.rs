use crate::EngineError;
use lopdf::content::{Content, Operation};
use lopdf::{Document, Object, Stream, dictionary};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrPageResult {
    pub page_number: usize,
    pub text: String,
    pub languages_used: Vec<String>,
}

pub trait OcrEngine: Send + Sync {
    fn recognize_page(
        &self,
        pdf_path: &Path,
        page_number: usize,
        languages: &[String],
        tessdata_dir: &Path,
    ) -> Result<OcrPageResult, EngineError>;
}

/// Manages local offline Tesseract `.traineddata` language packs (`eng`, `sin`, `tam`).
#[derive(Debug, Clone)]
pub struct OcrLanguagePackManager {
    tessdata_dir: PathBuf,
}

impl OcrLanguagePackManager {
    pub fn new(tessdata_dir: PathBuf) -> Result<Self, EngineError> {
        fs::create_dir_all(&tessdata_dir)?;
        Ok(Self { tessdata_dir })
    }

    pub fn tessdata_dir(&self) -> &Path {
        &self.tessdata_dir
    }

    pub fn installed_packs(&self) -> HashSet<String> {
        let mut packs = HashSet::new();
        if let Ok(entries) = fs::read_dir(&self.tessdata_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("traineddata")
                    && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
                {
                    packs.insert(stem.to_string());
                }
            }
        }
        packs
    }

    pub fn missing_packs(&self, requested: &[String]) -> Vec<String> {
        let installed = self.installed_packs();
        requested
            .iter()
            .filter(|lang| !installed.contains(*lang))
            .cloned()
            .collect()
    }

    /// Imports a local `.traineddata` pack after basic non-empty verification.
    /// Existing packs are preserved if validation fails.
    pub fn import_pack(&self, lang_code: &str, source_file: &Path) -> Result<PathBuf, EngineError> {
        if !matches!(lang_code, "eng" | "sin" | "tam") {
            return Err(EngineError::Pdf(format!(
                "unsupported OCR language pack code: {lang_code}"
            )));
        }
        let bytes = fs::read(source_file)?;
        if bytes.len() < 16 {
            return Err(EngineError::Pdf(
                "invalid or truncated traineddata pack".to_string(),
            ));
        }
        let dest = self.tessdata_dir.join(format!("{lang_code}.traineddata"));
        let tmp = self
            .tessdata_dir
            .join(format!(".{lang_code}.traineddata.tmp"));
        fs::write(&tmp, &bytes)?;
        fs::rename(&tmp, &dest)?;
        Ok(dest)
    }

    pub fn remove_pack(&self, lang_code: &str) -> Result<bool, EngineError> {
        let path = self.tessdata_dir.join(format!("{lang_code}.traineddata"));
        if path.exists() {
            fs::remove_file(path)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }
}

/// Real local Tesseract CLI adapter (`pdftoppm` + `tesseract`).
pub struct TesseractAdapter {
    pub tesseract_bin: PathBuf,
    pub pdftoppm_bin: PathBuf,
}

impl TesseractAdapter {
    pub fn system_default() -> Self {
        Self {
            tesseract_bin: PathBuf::from("tesseract"),
            pdftoppm_bin: PathBuf::from("pdftoppm"),
        }
    }

    pub fn is_available(&self) -> bool {
        Command::new(&self.tesseract_bin)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }
}

impl OcrEngine for TesseractAdapter {
    fn recognize_page(
        &self,
        pdf_path: &Path,
        page_number: usize,
        languages: &[String],
        tessdata_dir: &Path,
    ) -> Result<OcrPageResult, EngineError> {
        if !self.is_available() {
            return Err(EngineError::Unavailable(
                "tesseract binary not installed".to_string(),
            ));
        }
        let tmp = tempfile::TempDir::new()?;
        let img_prefix = tmp.path().join("page");
        let p_str = page_number.to_string();
        let render = Command::new(&self.pdftoppm_bin)
            .args(["-png", "-r", "300", "-f", &p_str, "-l", &p_str])
            .arg(pdf_path)
            .arg(&img_prefix)
            .output()?;
        if !render.status.success() {
            return Err(EngineError::Pdf(format!(
                "pdftoppm failed: {}",
                String::from_utf8_lossy(&render.stderr)
            )));
        }
        let rendered_png = fs::read_dir(tmp.path())?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("png"))
            .ok_or_else(|| EngineError::Pdf("pdftoppm produced no PNG output".to_string()))?;

        let lang_arg = languages.join("+");
        let out = Command::new(&self.tesseract_bin)
            .arg(&rendered_png)
            .arg("stdout")
            .arg("--tessdata-dir")
            .arg(tessdata_dir)
            .arg("-l")
            .arg(&lang_arg)
            .output()?;
        if !out.status.success() {
            return Err(EngineError::Pdf(format!(
                "tesseract failed: {}",
                String::from_utf8_lossy(&out.stderr)
            )));
        }
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok(OcrPageResult {
            page_number,
            text,
            languages_used: languages.to_vec(),
        })
    }
}

/// Writes a searchable PDF copy by adding an invisible text layer (rendering mode 3 `Tr`)
/// onto the specified pages while preserving all original pages, visual content, and order.
pub fn write_searchable_pdf(
    source_pdf: &Path,
    ocr_text_by_page: &BTreeMap<usize, String>,
    output_pdf: &Path,
) -> Result<(), EngineError> {
    let mut doc = Document::load(source_pdf)
        .map_err(|e| EngineError::Pdf(format!("failed to load source PDF: {e}")))?;

    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });

    let pages = doc.get_pages();
    for (&page_num, text) in ocr_text_by_page {
        if text.trim().is_empty() {
            continue;
        }
        let Some(&page_id) = pages.get(&(page_num as u32)) else {
            continue;
        };

        // Build an invisible text layer (3 Tr = neither fill nor stroke, still searchable/copyable).
        let mut ops = vec![
            Operation::new("q", vec![]),
            Operation::new("BT", vec![]),
            Operation::new("Tr", vec![3.into()]),
            Operation::new("Tf", vec!["TssOcrF1".into(), 10.into()]),
            Operation::new("Td", vec![36.into(), 750.into()]),
        ];
        for (idx, line) in text.lines().enumerate() {
            if idx > 0 {
                ops.push(Operation::new("Td", vec![0.into(), (-14).into()]));
            }
            ops.push(Operation::new("Tj", vec![Object::string_literal(line)]));
        }
        ops.push(Operation::new("ET", vec![]));
        ops.push(Operation::new("Q", vec![]));

        let layer_bytes = Content { operations: ops }
            .encode()
            .map_err(|e| EngineError::Pdf(format!("encode OCR layer: {e}")))?;
        let layer_stream_id = doc.add_object(Stream::new(dictionary! {}, layer_bytes));

        // Attach our font to the page's Resources/Font dict and append the content stream.
        let existing_contents = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Contents").ok())
            .cloned();

        let new_contents = match existing_contents {
            Some(Object::Reference(r)) => Object::Array(vec![
                Object::Reference(r),
                Object::Reference(layer_stream_id),
            ]),
            Some(Object::Array(mut arr)) => {
                arr.push(Object::Reference(layer_stream_id));
                Object::Array(arr)
            }
            _ => Object::Reference(layer_stream_id),
        };

        // Ensure Resources is a direct or resolved dictionary with TssOcrF1.
        let res_ref = doc
            .get_object(page_id)
            .ok()
            .and_then(|o| o.as_dict().ok())
            .and_then(|d| d.get(b"Resources").ok())
            .and_then(|r| r.as_reference().ok());

        if let Some(rid) = res_ref {
            if let Ok(Object::Dictionary(res_dict)) = doc.get_object_mut(rid) {
                if let Ok(Object::Dictionary(fonts)) = res_dict.get_mut(b"Font") {
                    fonts.set("TssOcrF1", font_id);
                } else {
                    res_dict.set("Font", dictionary! { "TssOcrF1" => font_id });
                }
            }
        } else if let Ok(Object::Dictionary(page_dict)) = doc.get_object_mut(page_id) {
            if let Ok(Object::Dictionary(res_dict)) = page_dict.get_mut(b"Resources") {
                if let Ok(Object::Dictionary(fonts)) = res_dict.get_mut(b"Font") {
                    fonts.set("TssOcrF1", font_id);
                } else {
                    res_dict.set("Font", dictionary! { "TssOcrF1" => font_id });
                }
            } else {
                page_dict.set(
                    "Resources",
                    dictionary! { "Font" => dictionary! { "TssOcrF1" => font_id } },
                );
            }
        }

        if let Ok(Object::Dictionary(page_dict)) = doc.get_object_mut(page_id) {
            page_dict.set("Contents", new_contents);
        }
    }

    doc.compress();
    doc.save(output_pdf)
        .map_err(|e| EngineError::Pdf(format!("failed to save searchable PDF: {e}")))?;
    Ok(())
}
