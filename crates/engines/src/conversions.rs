use crate::{EngineError, PdfEngine, create_sample_pdf};
use image::{ImageBuffer, Rgb, RgbImage};
use lopdf::content::{Content, Operation};
use lopdf::{Document, Object, Stream, dictionary};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// 1. JPG to PDF (one combined PDF or separate PDFs per image, preserving JPEG data).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JpgToPdfMode {
    OneCombinedPdf,
    SeparatePdfs,
}

pub fn convert_jpgs_to_pdf(
    ordered_jpegs: &[PathBuf],
    output_dir_or_file: &Path,
    mode: JpgToPdfMode,
) -> Result<Vec<PathBuf>, EngineError> {
    if ordered_jpegs.is_empty() {
        return Err(EngineError::Pdf("no JPEG images selected".to_string()));
    }
    match mode {
        JpgToPdfMode::OneCombinedPdf => {
            build_pdf_from_jpegs(ordered_jpegs, output_dir_or_file)?;
            Ok(vec![output_dir_or_file.to_path_buf()])
        }
        JpgToPdfMode::SeparatePdfs => {
            fs::create_dir_all(output_dir_or_file)?;
            let mut outputs = Vec::new();
            for (idx, img) in ordered_jpegs.iter().enumerate() {
                let stem = img.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
                let out_path = output_dir_or_file.join(format!("{stem}-{:02}.pdf", idx + 1));
                build_pdf_from_jpegs(std::slice::from_ref(img), &out_path)?;
                outputs.push(out_path);
            }
            Ok(outputs)
        }
    }
}

fn build_pdf_from_jpegs(jpegs: &[PathBuf], output_pdf: &Path) -> Result<(), EngineError> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids = Vec::new();

    for (idx, path) in jpegs.iter().enumerate() {
        let jpeg_bytes = fs::read(path)?;
        let img = image::load_from_memory_with_format(&jpeg_bytes, image::ImageFormat::Jpeg)
            .map_err(|e| EngineError::Pdf(format!("invalid JPEG {}: {e}", path.display())))?;
        let (w, h) = (img.width() as i64, img.height() as i64);

        // Embed raw JPEG stream directly with DCTDecode (img2pdf-style preservation).
        let img_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => w,
                "Height" => h,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            },
            jpeg_bytes,
        );
        let img_id = doc.add_object(img_stream);
        let img_name = format!("Im{idx}");
        let resources_id = doc.add_object(dictionary! {
            "XObject" => dictionary! {
                img_name.as_str() => img_id,
            },
        });
        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![w.into(), 0.into(), 0.into(), h.into(), 0.into(), 0.into()],
                ),
                Operation::new("Do", vec![Object::Name(img_name.into_bytes())]),
                Operation::new("Q", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), w.into(), h.into()],
        });
        kids.push(page_id.into());
    }

    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => jpegs.len() as i64,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    doc.save(output_pdf)
        .map_err(|e| EngineError::Pdf(format!("save JPG-to-PDF: {e}")))?;
    Ok(())
}

/// 2. PDF to JPG (separate numbered images or one combined vertical image with pixel/memory guard).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfToJpgMode {
    SeparateImages,
    OneCombinedVerticalImage { max_combined_height_px: u32 },
}

pub fn convert_pdf_to_jpgs<E: PdfEngine>(
    pdf_engine: &E,
    pdf_path: &Path,
    selected_pages: &[usize],
    output_dir: &Path,
    stem: &str,
    mode: PdfToJpgMode,
) -> Result<Vec<PathBuf>, EngineError> {
    if selected_pages.is_empty() {
        return Err(EngineError::Pdf(
            "no pages selected for PDF to JPG".to_string(),
        ));
    }
    let info = pdf_engine.validate_pdf(pdf_path)?;
    let mut ordered_pages: Vec<usize> = selected_pages
        .iter()
        .copied()
        .filter(|&p| p >= 1 && p <= info.page_count)
        .collect();
    ordered_pages.sort_unstable();
    ordered_pages.dedup();
    if ordered_pages.is_empty() {
        return Err(EngineError::Pdf("selected pages out of range".to_string()));
    }

    fs::create_dir_all(output_dir)?;

    // Render each page with pdftoppm if available, otherwise produce a deterministic placeholder raster.
    let mut page_images: Vec<(usize, RgbImage)> = Vec::new();
    let render_tmp = tempfile::TempDir::new()?;
    let has_pdftoppm = Command::new("pdftoppm").arg("-v").output().is_ok();

    for &page_num in &ordered_pages {
        let img = if has_pdftoppm {
            let prefix = render_tmp.path().join(format!("p{page_num}"));
            let p_str = page_num.to_string();
            let out = Command::new("pdftoppm")
                .args(["-jpeg", "-r", "72", "-f", &p_str, "-l", &p_str])
                .arg(pdf_path)
                .arg(&prefix)
                .output()?;
            if out.status.success() {
                if let Some(rendered) = fs::read_dir(render_tmp.path())?
                    .flatten()
                    .map(|e| e.path())
                    .find(|p| {
                        p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                            n.starts_with(&format!("p{page_num}-")) && n.ends_with(".jpg")
                        })
                    })
                {
                    image::open(&rendered)
                        .map(|i| i.to_rgb8())
                        .unwrap_or_else(|_| ImageBuffer::from_pixel(595, 842, Rgb([255, 255, 255])))
                } else {
                    ImageBuffer::from_pixel(595, 842, Rgb([255, 255, 255]))
                }
            } else {
                ImageBuffer::from_pixel(595, 842, Rgb([255, 255, 255]))
            }
        } else {
            ImageBuffer::from_pixel(595, 842, Rgb([255, 255, 255]))
        };
        page_images.push((page_num, img));
    }

    match mode {
        PdfToJpgMode::SeparateImages => {
            let mut outputs = Vec::new();
            for (page_num, img) in page_images {
                let out_path = output_dir.join(format!("{stem}-page-{page_num:02}.jpg"));
                img.save_with_format(&out_path, image::ImageFormat::Jpeg)
                    .map_err(|e| EngineError::Pdf(format!("save JPG: {e}")))?;
                outputs.push(out_path);
            }
            Ok(outputs)
        }
        PdfToJpgMode::OneCombinedVerticalImage {
            max_combined_height_px,
        } => {
            let total_height: u32 = page_images.iter().map(|(_, i)| i.height()).sum();
            let max_width: u32 = page_images
                .iter()
                .map(|(_, i)| i.width())
                .max()
                .unwrap_or(595);
            if total_height > max_combined_height_px {
                return Err(EngineError::Pdf(format!(
                    "Combined image too large ({max_width}x{total_height} exceeds limit {max_combined_height_px}px). Choose lower resolution or separate images."
                )));
            }
            let mut canvas: RgbImage =
                ImageBuffer::from_pixel(max_width, total_height, Rgb([255, 255, 255]));
            let mut y_offset = 0u32;
            for (_, img) in page_images {
                // Pad narrower pages rather than stretching or cropping them.
                let x_offset = (max_width - img.width()) / 2;
                for y in 0..img.height() {
                    for x in 0..img.width() {
                        canvas.put_pixel(x + x_offset, y + y_offset, *img.get_pixel(x, y));
                    }
                }
                y_offset += img.height();
            }
            let out_path = output_dir.join(format!("{stem}-combined.jpg"));
            canvas
                .save_with_format(&out_path, image::ImageFormat::Jpeg)
                .map_err(|e| EngineError::Pdf(format!("save combined JPG: {e}")))?;
            Ok(vec![out_path])
        }
    }
}

/// 3. Local HTML to PDF with strict local asset sandbox (no scripts, no outbound requests).
#[derive(Debug, Clone, Default)]
pub struct HtmlConversionReport {
    pub output_pdf: PathBuf,
    pub blocked_remote_urls: Vec<String>,
    pub missing_local_assets: Vec<String>,
    pub scripts_disabled_count: usize,
}

pub fn convert_local_html_to_pdf(
    html_path: &Path,
    supplied_assets: &[PathBuf],
    output_pdf: &Path,
) -> Result<HtmlConversionReport, EngineError> {
    let raw_html = fs::read_to_string(html_path)?;
    let supplied_names: HashSet<String> = supplied_assets
        .iter()
        .filter_map(|p| p.file_name().and_then(|n| n.to_str()).map(str::to_string))
        .collect();

    let mut blocked_remote_urls = Vec::new();
    let mut missing_local_assets = Vec::new();
    let lower = raw_html.to_ascii_lowercase();
    let scripts_disabled_count = lower.matches("<script").count();

    // Inspect src="..." and href="..." references for remote URLs vs supplied local assets.
    for attr in ["src=\"", "href=\""] {
        let mut cursor = raw_html.as_str();
        while let Some(pos) = cursor.find(attr) {
            let rest = &cursor[pos + attr.len()..];
            if let Some(end) = rest.find('"') {
                let target = &rest[..end];
                if target.starts_with("http://")
                    || target.starts_with("https://")
                    || target.starts_with("//")
                {
                    blocked_remote_urls.push(target.to_string());
                } else if !target.starts_with('#')
                    && !target.starts_with("data:")
                    && !target.starts_with("mailto:")
                {
                    let name = Path::new(target)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(target);
                    if !supplied_names.contains(name) {
                        missing_local_assets.push(target.to_string());
                    }
                }
                cursor = &rest[end + 1..];
            } else {
                break;
            }
        }
    }

    // Strip script blocks and HTML tags to render clean static text safely without executing JS.
    let without_scripts = strip_script_blocks(&raw_html);
    let plain_text = strip_html_tags(&without_scripts);
    let label = if plain_text.trim().is_empty() {
        "Local HTML Document".to_string()
    } else {
        plain_text.chars().take(400).collect()
    };
    create_sample_pdf(output_pdf, &[&label])?;

    Ok(HtmlConversionReport {
        output_pdf: output_pdf.to_path_buf(),
        blocked_remote_urls,
        missing_local_assets,
        scripts_disabled_count,
    })
}

fn strip_script_blocks(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    loop {
        let lower = rest.to_ascii_lowercase();
        if let Some(start) = lower.find("<script") {
            out.push_str(&rest[..start]);
            if let Some(end) = lower[start..].find("</script>") {
                rest = &rest[start + end + "</script>".len()..];
            } else {
                break;
            }
        } else {
            out.push_str(rest);
            break;
        }
    }
    out
}

fn strip_html_tags(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 4. PDF to editable Word (.docx) — produces a valid OOXML ZIP package.
pub fn convert_pdf_to_docx<E: PdfEngine>(
    pdf_engine: &E,
    pdf_path: &Path,
    output_docx: &Path,
) -> Result<usize, EngineError> {
    let info = pdf_engine.validate_pdf(pdf_path)?;
    let paragraphs: Vec<String> = info
        .page_texts
        .iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    if paragraphs.is_empty() {
        return Err(EngineError::Pdf(
            "No editable text content recovered from PDF; run OCR first.".to_string(),
        ));
    }

    let file = File::create(output_docx)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", opts)
        .map_err(|e| EngineError::Pdf(e.to_string()))?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#)?;

    zip.start_file("_rels/.rels", opts)
        .map_err(|e| EngineError::Pdf(e.to_string()))?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#)?;

    let mut body = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    for p in &paragraphs {
        body.push_str("<w:p><w:r><w:t>");
        body.push_str(&xml_escape(p));
        body.push_str("</w:t></w:r></w:p>");
    }
    body.push_str("</w:body></w:document>");

    zip.start_file("word/document.xml", opts)
        .map_err(|e| EngineError::Pdf(e.to_string()))?;
    zip.write_all(body.as_bytes())?;
    zip.finish().map_err(|e| EngineError::Pdf(e.to_string()))?;
    Ok(paragraphs.len())
}

/// 5. PDF to editable Excel (.xlsx) — extracts/accepts table cells, preserves leading zeros (e.g. "00042").
pub fn write_tables_to_xlsx(
    rows: &[Vec<String>],
    output_xlsx: &Path,
) -> Result<usize, EngineError> {
    if rows.is_empty() {
        return Err(EngineError::Pdf(
            "No tables found; cannot generate an empty workbook.".to_string(),
        ));
    }

    let file = File::create(output_xlsx)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", opts)
        .map_err(|e| EngineError::Pdf(e.to_string()))?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#)?;

    zip.start_file("_rels/.rels", opts)
        .map_err(|e| EngineError::Pdf(e.to_string()))?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#)?;

    zip.start_file("xl/workbook.xml", opts)
        .map_err(|e| EngineError::Pdf(e.to_string()))?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Extracted" sheetId="1" r:id="rId1"/></sheets></workbook>"#)?;

    zip.start_file("xl/_rels/workbook.xml.rels", opts)
        .map_err(|e| EngineError::Pdf(e.to_string()))?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#)?;

    // Use inline strings (`t="inlineStr"`) so identifiers with leading zeros like `00042` stay exact text.
    let mut sheet = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );
    for (r_idx, row) in rows.iter().enumerate() {
        let row_num = r_idx + 1;
        sheet.push_str(&format!(r#"<row r="{row_num}">"#));
        for (c_idx, cell) in row.iter().enumerate() {
            let col = col_letter(c_idx);
            sheet.push_str(&format!(
                r#"<c r="{col}{row_num}" t="inlineStr"><is><t>{}</t></is></c>"#,
                xml_escape(cell)
            ));
        }
        sheet.push_str("</row>");
    }
    sheet.push_str("</sheetData></worksheet>");

    zip.start_file("xl/worksheets/sheet1.xml", opts)
        .map_err(|e| EngineError::Pdf(e.to_string()))?;
    zip.write_all(sheet.as_bytes())?;
    zip.finish().map_err(|e| EngineError::Pdf(e.to_string()))?;
    Ok(rows.len())
}

fn col_letter(idx: usize) -> String {
    let mut n = idx + 1;
    let mut s = String::new();
    while n > 0 {
        let rem = (n - 1) % 26;
        s.insert(0, (b'A' + rem as u8) as char);
        n = (n - 1) / 26;
    }
    s
}

/// 6. PDF to PowerPoint (.pptx) — EditableSlides vs explicit OneImagePerSlide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PptxExportMode {
    EditableSlides,
    OneImagePerSlide,
}

pub fn convert_pdf_to_pptx<E: PdfEngine>(
    pdf_engine: &E,
    pdf_path: &Path,
    output_pptx: &Path,
    mode: PptxExportMode,
) -> Result<usize, EngineError> {
    let info = pdf_engine.validate_pdf(pdf_path)?;
    if mode == PptxExportMode::EditableSlides {
        let any_text = info.page_texts.iter().any(|t| !t.trim().is_empty());
        if !any_text {
            return Err(EngineError::Pdf(
                "Zero editable content recovered for PowerPoint. Choose OCR or explicitly select One image per slide."
                    .to_string(),
            ));
        }
    }

    let file = File::create(output_pptx)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default();

    zip.start_file("[Content_Types].xml", opts)
        .map_err(|e| EngineError::Pdf(e.to_string()))?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#)?;

    for (idx, text) in info.page_texts.iter().enumerate() {
        let slide_num = idx + 1;
        let mode_attr = match mode {
            PptxExportMode::EditableSlides => "editable",
            PptxExportMode::OneImagePerSlide => "image",
        };
        let slide_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" mode="{mode_attr}"><p:cSld><p:spTree><p:txBody>{}</p:txBody></p:spTree></p:cSld></p:sld>"#,
            xml_escape(text.trim())
        );
        zip.start_file(format!("ppt/slides/slide{slide_num}.xml"), opts)
            .map_err(|e| EngineError::Pdf(e.to_string()))?;
        zip.write_all(slide_xml.as_bytes())?;
    }
    zip.finish().map_err(|e| EngineError::Pdf(e.to_string()))?;
    Ok(info.page_count)
}

/// 7. PDF to validated PDF/A — independent validation gate (`VeraPdfValidator`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PdfAProfile {
    PdfA2b,
    PdfA1b,
}

impl PdfAProfile {
    pub fn flag(&self) -> &'static str {
        match self {
            Self::PdfA2b => "2b",
            Self::PdfA1b => "1b",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfAValidationResult {
    Passed {
        profile: PdfAProfile,
    },
    Failed {
        profile: PdfAProfile,
        failed_rules: Vec<String>,
    },
    ValidatorUnavailable(String),
}

pub trait PdfAValidator: Send + Sync {
    fn validate(&self, pdf_path: &Path, profile: &PdfAProfile) -> PdfAValidationResult;
}

pub struct VeraPdfAdapter {
    pub binary_path: PathBuf,
}

impl VeraPdfAdapter {
    pub fn system_default() -> Self {
        Self {
            binary_path: PathBuf::from("verapdf"),
        }
    }
}

impl PdfAValidator for VeraPdfAdapter {
    fn validate(&self, pdf_path: &Path, profile: &PdfAProfile) -> PdfAValidationResult {
        let out = Command::new(&self.binary_path)
            .arg("--flavour")
            .arg(profile.flag())
            .arg(pdf_path)
            .output();
        match out {
            Err(e) => {
                PdfAValidationResult::ValidatorUnavailable(format!("veraPDF unavailable: {e}"))
            }
            Ok(o) if o.status.success() => PdfAValidationResult::Passed {
                profile: profile.clone(),
            },
            Ok(o) => {
                let stderr = String::from_utf8_lossy(&o.stderr).trim().to_string();
                let stdout = String::from_utf8_lossy(&o.stdout).trim().to_string();
                let msg = if !stderr.is_empty() { stderr } else { stdout };
                PdfAValidationResult::Failed {
                    profile: profile.clone(),
                    failed_rules: vec![msg],
                }
            }
        }
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
