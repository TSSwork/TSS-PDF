pub mod conversions;
pub mod ocr;
pub mod office;

use lopdf::content::{Content, Operation};
use lopdf::{Bookmark, Document, Object, ObjectId, Stream, dictionary};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("pdf engine error: {0}")]
    Pdf(String),
    #[error("engine unavailable: {0}")]
    Unavailable(String),
}

#[derive(Debug, Clone)]
pub struct PdfValidationInfo {
    pub page_count: usize,
    pub page_texts: Vec<String>,
}

pub trait PdfEngine: Send + Sync {
    fn name(&self) -> &'static str;
    fn merge_pdfs(&self, ordered_inputs: &[PathBuf], output: &Path) -> Result<(), EngineError>;
    fn validate_pdf(&self, path: &Path) -> Result<PdfValidationInfo, EngineError>;
}

/// Pure-Rust PDF engine powered by `lopdf` — works completely offline with zero external binaries.
pub struct DefaultPdfEngine;

impl PdfEngine for DefaultPdfEngine {
    fn name(&self) -> &'static str {
        "pure-rust-lopdf"
    }

    fn merge_pdfs(&self, ordered_inputs: &[PathBuf], output: &Path) -> Result<(), EngineError> {
        if ordered_inputs.is_empty() {
            return Err(EngineError::Pdf("no input PDFs provided".to_string()));
        }

        let mut max_id = 1u32;
        let mut documents_pages: BTreeMap<ObjectId, Object> = BTreeMap::new();
        let mut documents_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
        let mut merged = Document::with_version("1.5");

        for input_path in ordered_inputs {
            let mut doc = Document::load(input_path).map_err(|e| {
                EngineError::Pdf(format!("failed to load {}: {e}", input_path.display()))
            })?;
            doc.renumber_objects_with(max_id);
            max_id = doc.max_id + 1;

            let mut page_ids = Vec::new();
            for (_, object_id) in doc.get_pages() {
                page_ids.push(object_id);
            }
            for page_id in page_ids {
                if let Ok(page_obj) = doc.get_object(page_id) {
                    documents_pages.insert(page_id, page_obj.clone());
                }
            }
            documents_objects.extend(doc.objects);
        }

        let mut catalog_object: Option<(ObjectId, Object)> = None;
        let mut pages_object: Option<(ObjectId, Object)> = None;

        for (object_id, object) in documents_objects {
            match object.type_name().unwrap_or(b"") {
                b"Catalog" => {
                    catalog_object = Some((
                        if let Some((id, _)) = catalog_object {
                            id
                        } else {
                            object_id
                        },
                        object,
                    ));
                }
                b"Pages" => {
                    if let Ok(dictionary) = object.as_dict() {
                        let mut dictionary = dictionary.clone();
                        if let Some((_, ref prev)) = pages_object
                            && let Ok(old_dict) = prev.as_dict()
                        {
                            dictionary.extend(old_dict);
                        }
                        pages_object = Some((
                            if let Some((id, _)) = pages_object {
                                id
                            } else {
                                object_id
                            },
                            Object::Dictionary(dictionary),
                        ));
                    }
                }
                b"Page" | b"Outlines" | b"Outline" => {}
                _ => {
                    merged.objects.insert(object_id, object);
                }
            }
        }

        let Some((pages_id, pages_obj)) = pages_object else {
            return Err(EngineError::Pdf(
                "no Pages root found in inputs".to_string(),
            ));
        };
        let Some((catalog_id, catalog_obj)) = catalog_object else {
            return Err(EngineError::Pdf(
                "no Catalog root found in inputs".to_string(),
            ));
        };

        // Insert pages in exact order they were added (BTreeMap preserves renumbered ID order!).
        let mut kids = Vec::new();
        for (page_id, page_obj) in documents_pages {
            if let Ok(mut dict) = page_obj.as_dict().cloned() {
                dict.set("Parent", pages_id);
                merged.objects.insert(page_id, Object::Dictionary(dict));
                kids.push(Object::Reference(page_id));
            }
        }

        if let Ok(mut pages_dict) = pages_obj.as_dict().cloned() {
            pages_dict.set("Count", kids.len() as u32);
            pages_dict.set("Kids", kids);
            merged
                .objects
                .insert(pages_id, Object::Dictionary(pages_dict));
        }

        if let Ok(mut cat_dict) = catalog_obj.as_dict().cloned() {
            cat_dict.set("Pages", pages_id);
            cat_dict.remove(b"Outlines");
            merged
                .objects
                .insert(catalog_id, Object::Dictionary(cat_dict));
        }

        merged.trailer.set("Root", catalog_id);
        merged.max_id = merged.objects.len() as u32;
        merged.renumber_objects();
        merged.adjust_zero_pages();
        if let Some(n) = merged.build_outline()
            && let Ok(Object::Dictionary(dict)) = merged.get_object_mut(catalog_id)
        {
            dict.set("Outlines", Object::Reference(n));
        }
        let _ = Bookmark::new; // keep import clean if needed
        merged.compress();
        merged
            .save(output)
            .map_err(|e| EngineError::Pdf(format!("failed to save merged PDF: {e}")))?;
        Ok(())
    }

    fn validate_pdf(&self, path: &Path) -> Result<PdfValidationInfo, EngineError> {
        let doc = Document::load(path)
            .map_err(|e| EngineError::Pdf(format!("invalid PDF {}: {e}", path.display())))?;
        let pages = doc.get_pages();
        let page_count = pages.len();
        let mut page_texts = Vec::with_capacity(page_count);
        for page_num in 1..=(page_count as u32) {
            let text = doc.extract_text(&[page_num]).unwrap_or_default();
            page_texts.push(text);
        }
        Ok(PdfValidationInfo {
            page_count,
            page_texts,
        })
    }
}

/// Optional `qpdf` CLI adapter when `qpdf` is installed on the machine.
pub struct QpdfEngine {
    pub binary_path: PathBuf,
}

impl QpdfEngine {
    pub fn system_default() -> Self {
        Self {
            binary_path: PathBuf::from("qpdf"),
        }
    }

    pub fn is_available(&self) -> bool {
        Command::new(&self.binary_path)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }
}

impl PdfEngine for QpdfEngine {
    fn name(&self) -> &'static str {
        "qpdf"
    }

    fn merge_pdfs(&self, ordered_inputs: &[PathBuf], output: &Path) -> Result<(), EngineError> {
        if !self.is_available() {
            return Err(EngineError::Unavailable("qpdf not installed".to_string()));
        }
        let mut cmd = Command::new(&self.binary_path);
        cmd.arg("--empty").arg("--pages");
        for input in ordered_inputs {
            cmd.arg(input);
        }
        cmd.arg("--").arg(output);
        let out = cmd.output()?;
        if !out.status.success() {
            return Err(EngineError::Pdf(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ));
        }
        Ok(())
    }

    fn validate_pdf(&self, path: &Path) -> Result<PdfValidationInfo, EngineError> {
        if self.is_available() {
            let out = Command::new(&self.binary_path)
                .arg("--check")
                .arg(path)
                .output()?;
            if !out.status.success() {
                return Err(EngineError::Pdf(
                    String::from_utf8_lossy(&out.stderr).trim().to_string(),
                ));
            }
        }
        DefaultPdfEngine.validate_pdf(path)
    }
}

/// Creates a valid multi-page PDF with identifiable text per page (for fixtures & tests).
pub fn create_sample_pdf(path: &Path, page_labels: &[&str]) -> Result<(), EngineError> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let resources_id = doc.add_object(dictionary! {
        "Font" => dictionary! {
            "F1" => font_id,
        },
    });

    let mut kids = Vec::new();
    for label in page_labels {
        let content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec!["F1".into(), 18.into()]),
                Operation::new("Td", vec![72.into(), 720.into()]),
                Operation::new("Tj", vec![Object::string_literal(*label)]),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        kids.push(page_id.into());
    }

    let pages = dictionary! {
        "Type" => "Pages",
        "Kids" => kids,
        "Count" => page_labels.len() as i64,
    };
    doc.objects.insert(pages_id, Object::Dictionary(pages));

    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    doc.compress();
    doc.save(path)
        .map_err(|e| EngineError::Pdf(format!("failed to create sample PDF: {e}")))?;
    Ok(())
}

/// Page reference for Split, Remove, Extract, and Reorder operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRef {
    pub source_index: usize,
    pub page_number: usize, // 1-based
}

/// Builds a new PDF containing exactly the referenced pages in exact requested order.
pub fn assemble_page_plan(
    sources: &[PathBuf],
    plan: &[PageRef],
    output: &Path,
) -> Result<(), EngineError> {
    if plan.is_empty() {
        return Err(EngineError::Pdf("output page plan is empty".to_string()));
    }

    // Load each source once and extract each requested page into a clean single-page PDF,
    // then merge in exact plan order. This handles reordering, extraction, removal, and splits
    // across one or multiple sources without rasterizing!
    let loaded: Vec<Document> = sources
        .iter()
        .map(|p| {
            Document::load(p)
                .map_err(|e| EngineError::Pdf(format!("failed to load {}: {e}", p.display())))
        })
        .collect::<Result<_, _>>()?;

    let tmp = tempfile::TempDir::new()?;
    let mut single_pages = Vec::with_capacity(plan.len());

    for (idx, page_ref) in plan.iter().enumerate() {
        let doc = loaded.get(page_ref.source_index).ok_or_else(|| {
            EngineError::Pdf(format!("invalid source_index {}", page_ref.source_index))
        })?;
        let pages = doc.get_pages();
        let total = pages.len();
        if page_ref.page_number == 0 || page_ref.page_number > total {
            return Err(EngineError::Pdf(format!(
                "page {} out of range (1..={total})",
                page_ref.page_number
            )));
        }
        let mut single = doc.clone();
        let to_delete: Vec<u32> = (1..=(total as u32))
            .filter(|&p| p as usize != page_ref.page_number)
            .collect();
        if !to_delete.is_empty() {
            single.delete_pages(&to_delete);
        }
        single.prune_objects();
        let p_path = tmp.path().join(format!("p-{idx:05}.pdf"));
        single
            .save(&p_path)
            .map_err(|e| EngineError::Pdf(format!("save temp page: {e}")))?;
        single_pages.push(p_path);
    }

    DefaultPdfEngine.merge_pdfs(&single_pages, output)
}

/// Structural lossless PDF optimization (prune unused objects + compress streams).
pub fn compress_pdf_lossless(input: &Path, output: &Path) -> Result<(u64, u64), EngineError> {
    let orig_size = std::fs::metadata(input)?.len();
    let mut doc = Document::load(input)
        .map_err(|e| EngineError::Pdf(format!("failed to load PDF for compression: {e}")))?;
    doc.prune_objects();
    doc.renumber_objects();
    doc.compress();
    doc.save(output)
        .map_err(|e| EngineError::Pdf(format!("failed to save compressed PDF: {e}")))?;
    let new_size = std::fs::metadata(output)?.len();
    Ok((orig_size, new_size))
}

/// Attempts structural recovery of a damaged PDF and writes a candidate copy.
pub fn attempt_repair_pdf(input: &Path, output: &Path) -> Result<Vec<String>, EngineError> {
    let mut doc = Document::load(input)
        .map_err(|e| EngineError::Pdf(format!("could not recover PDF structure: {e}")))?;
    let mut warnings = Vec::new();
    let pruned = doc.prune_objects();
    if !pruned.is_empty() {
        warnings.push(format!("Removed {} unreferenced objects", pruned.len()));
    }
    doc.renumber_objects();
    doc.compress();
    doc.save(output)
        .map_err(|e| EngineError::Pdf(format!("failed to write repaired copy: {e}")))?;
    Ok(warnings)
}

/// Renders a single 1-based PDF page to a PNG file using `pdftoppm` for visual Reader / OCR preview.
/// Returns `Ok(Some(png_path))` when `pdftoppm` succeeds, or `Ok(None)` if `pdftoppm` is unavailable.
pub fn render_pdf_page_png(
    pdf_path: &Path,
    page_number: usize,
    dpi: u32,
    out_dir: &Path,
) -> Result<Option<PathBuf>, EngineError> {
    std::fs::create_dir_all(out_dir)?;
    let prefix = out_dir.join(format!("preview-p{page_number}-d{dpi}"));
    let p_str = page_number.to_string();
    let dpi_str = dpi.to_string();
    let out = match Command::new("pdftoppm")
        .args(["-png", "-r", &dpi_str, "-f", &p_str, "-l", &p_str])
        .arg(pdf_path)
        .arg(&prefix)
        .output()
    {
        Ok(o) => o,
        Err(_) => return Ok(None),
    };
    if !out.status.success() {
        return Ok(None);
    }
    let expected_prefix = format!("preview-p{page_number}-d{dpi}-");
    let found = std::fs::read_dir(out_dir)?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&expected_prefix) && n.ends_with(".png"))
        });
    Ok(found)
}
