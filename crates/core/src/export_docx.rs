use std::{
    collections::HashMap,
    fs::File,
    io::Cursor,
    path::Path,
};

use docx_rs::{
    AbstractNumbering, Docx, Level, LevelJc, LevelText, LineSpacing, NumberFormat,
    Numbering, PageMargin, Paragraph, Pic, Run as DocxRun, SpecialIndentType, Start, Style,
    StyleType,
};
use image::{RgbImage, imageops};
use thiserror::Error;

use crate::model::{Block, BlockKind, ProjectSettings, Rect};

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("failed to create output file {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("failed to encode picture crop: {0}")]
    ImageEncode(String),
    #[error("failed to pack docx archive: {0}")]
    Pack(String),
}

/// Crops a `Rect` from `img` and encodes it as PNG bytes + `(width_px, height_px)`.
pub fn crop_picture_png(img: &RgbImage, rect: Rect) -> Result<(Vec<u8>, u32, u32), ExportError> {
    let w = img.width();
    let h = img.height();
    let x0 = (rect.x.round() as u32).min(w.saturating_sub(1));
    let y0 = (rect.y.round() as u32).min(h.saturating_sub(1));
    let cw = (rect.width.round() as u32).clamp(1, w.saturating_sub(x0).max(1));
    let ch = (rect.height.round() as u32).clamp(1, h.saturating_sub(y0).max(1));
    let cropped = imageops::crop_imm(img, x0, y0, cw, ch).to_image();

    let mut png_bytes = Vec::new();
    cropped
        .write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .map_err(|e| ExportError::ImageEncode(e.to_string()))?;
    Ok((png_bytes, cw, ch))
}

/// Exports joined `blocks` to a Word `.docx` file with A4 layout, real Word styles,
/// real bullet lists, inline highlights, embedded pictures, and `sl-SI` language defaults.
/// Never writes issue marks into the `.docx`.
pub fn export_to_docx(
    blocks: &[Block],
    images_by_id: &HashMap<String, RgbImage>,
    settings: &ProjectSettings,
    out_path: &Path,
) -> Result<(), ExportError> {
    let bullet_char = if settings.keep_arrow_bullets { "→" } else { "•" };

    // A4 = 11906 x 16838 twips; 1-inch margins = 1440 twips
    let page_w_twips = 11906u32;
    let page_h_twips = 16838u32;
    let margin_twips = 1440i32;
    let content_w_emu: u64 = ((page_w_twips as i32 - 2 * margin_twips) as u64) * 635;

    let mut docx = Docx::new()
        .page_size(page_w_twips, page_h_twips)
        .page_margin(
            PageMargin::new()
                .top(margin_twips)
                .bottom(margin_twips)
                .left(margin_twips)
                .right(margin_twips),
        )
        .default_size(22)
        .add_style(
            Style::new("Normal", StyleType::Paragraph)
                .name("Normal")
                .size(22)
                .color("1C1F1E"),
        )
        .add_style(
            Style::new("Title", StyleType::Paragraph)
                .name("Title")
                .size(36)
                .bold()
                .color("1C1F1E"),
        )
        .add_style(
            Style::new("Subtitle", StyleType::Paragraph)
                .name("Subtitle")
                .size(26)
                .color("5C6361"),
        )
        .add_style(
            Style::new("Heading1", StyleType::Paragraph)
                .name("heading 1")
                .based_on("Normal")
                .next("Normal")
                .size(30)
                .bold()
                .color("1C1F1E")
                .outline_lvl(0),
        )
        .add_style(
            Style::new("Heading2", StyleType::Paragraph)
                .name("heading 2")
                .based_on("Normal")
                .next("Normal")
                .size(24)
                .bold()
                .color("1C1F1E")
                .outline_lvl(1),
        )
        .add_style(
            Style::new("Heading3", StyleType::Paragraph)
                .name("heading 3")
                .based_on("Normal")
                .next("Normal")
                .size(22)
                .bold()
                .color("1C1F1E")
                .outline_lvl(2),
        )
        .add_abstract_numbering(
            AbstractNumbering::new(1).add_level(
                Level::new(
                    0,
                    Start::new(1),
                    NumberFormat::new("bullet"),
                    LevelText::new(bullet_char),
                    LevelJc::new("left"),
                )
                .indent(
                    Some(720),
                    Some(SpecialIndentType::Hanging(360)),
                    None,
                    None,
                ),
            ),
        )
        .add_numbering(Numbering::new(1, 1));

    for blk in blocks {
        match blk.kind {
            BlockKind::Picture => {
                let mut para = Paragraph::new().line_spacing(LineSpacing::new().before(120).after(120));
                if let Some(sr) = blk.source_refs.first() {
                    if let Some(img) = images_by_id.get(&sr.image_id) {
                        let (png_bytes, cw, ch) = crop_picture_png(img, sr.r#box)?;
                        let nat_w_emu = (cw as u64) * 9525;
                        // Cap picture width to 65% of content width for tall phone diagrams, or full width
                        let max_w_emu = content_w_emu;
                        let target_w_emu = nat_w_emu.min(max_w_emu).max(9525);
                        let target_h_emu = ((target_w_emu as f64) * (ch as f64) / (cw.max(1) as f64))
                            .round()
                            .max(9525.0) as u32;
                        let pic = Pic::new(&png_bytes).size(target_w_emu as u32, target_h_emu);
                        para = para.add_run(DocxRun::new().add_image(pic));
                    }
                }
                docx = docx.add_paragraph(para);
            }
            BlockKind::Title => {
                let mut para = Paragraph::new()
                    .style("Title")
                    .line_spacing(LineSpacing::new().before(0).after(120));
                para = add_block_runs(para, blk, false);
                docx = docx.add_paragraph(para);
            }
            BlockKind::Subtitle => {
                let mut para = Paragraph::new()
                    .style("Subtitle")
                    .line_spacing(LineSpacing::new().before(0).after(200));
                para = add_block_runs(para, blk, false);
                docx = docx.add_paragraph(para);
            }
            BlockKind::Heading => {
                let style_id = match blk.level {
                    1 => "Heading1",
                    3 => "Heading3",
                    _ => "Heading2",
                };
                let mut para = Paragraph::new()
                    .style(style_id)
                    .line_spacing(LineSpacing::new().before(200).after(80));
                para = add_block_runs(para, blk, false);
                docx = docx.add_paragraph(para);
            }
            BlockKind::Bullet => {
                let lvl = (blk.level as usize).min(2);
                let mut para = Paragraph::new()
                    .style("Normal")
                    .numbering(docx_rs::NumberingId::new(1), docx_rs::IndentLevel::new(lvl))
                    .line_spacing(LineSpacing::new().before(20).after(40));
                para = add_block_runs(para, blk, true);
                docx = docx.add_paragraph(para);
            }
            BlockKind::Paragraph => {
                let mut para = Paragraph::new()
                    .style("Normal")
                    .line_spacing(LineSpacing::new().before(40).after(100));
                para = add_block_runs(para, blk, true);
                docx = docx.add_paragraph(para);
            }
        }
    }

    let mut xml_docx = docx.build();
    let lang = if settings.language.trim().is_empty() {
        "sl-SI"
    } else {
        settings.language.trim()
    };
    inject_default_language(&mut xml_docx.styles, lang);

    if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = File::create(out_path).map_err(|source| ExportError::Io {
        path: out_path.display().to_string(),
        source,
    })?;
    xml_docx
        .pack(file)
        .map_err(|e| ExportError::Pack(e.to_string()))?;
    Ok(())
}

fn add_block_runs(mut para: Paragraph, blk: &Block, respect_bold: bool) -> Paragraph {
    for run in &blk.runs {
        let mut r = DocxRun::new().add_text(&run.text);
        if respect_bold && run.bold {
            r = r.bold();
        }
        if run.italic {
            r = r.italic();
        }
        if let Some(hl) = &run.highlight {
            r = r.highlight(hl);
        }
        if let Some(col) = &run.color {
            r = r.color(col);
        }
        para = para.add_run(r);
    }
    para
}

fn inject_default_language(styles_xml: &mut Vec<u8>, lang: &str) {
    let s = String::from_utf8_lossy(styles_xml).into_owned();
    let lang_tag = format!("<w:lang w:val=\"{lang}\" />");
    let updated = if s.contains("<w:rPrDefault><w:rPr />") {
        s.replacen(
            "<w:rPrDefault><w:rPr />",
            &format!("<w:rPrDefault><w:rPr>{lang_tag}</w:rPr>"),
            1,
        )
    } else if s.contains("<w:rPrDefault><w:rPr>") {
        s.replacen(
            "<w:rPrDefault><w:rPr>",
            &format!("<w:rPrDefault><w:rPr>{lang_tag}"),
            1,
        )
    } else {
        s
    };
    *styles_xml = updated.into_bytes();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Run, SourceRef};
    use image::Rgb;

    #[test]
    fn exports_docx_with_styles_bullets_highlights_and_picture() {
        let img = RgbImage::from_pixel(200, 100, Rgb([20, 150, 40]));
        let mut images = HashMap::new();
        images.insert("img1".to_string(), img);

        let blocks = vec![
            Block {
                id: "b0".to_string(),
                kind: BlockKind::Title,
                level: 0,
                runs: vec![Run {
                    text: "Naslov dokumenta".to_string(),
                    bold: true,
                    italic: false,
                    highlight: None,
                    color: None,
                }],
                source_refs: Vec::new(),
                alternatives: Vec::new(),
                edited_by_user: false,
                cut_off: false,
            },
            Block {
                id: "b1".to_string(),
                kind: BlockKind::Heading,
                level: 2,
                runs: vec![Run {
                    text: "POGLAVJE".to_string(),
                    bold: true,
                    italic: false,
                    highlight: None,
                    color: None,
                }],
                source_refs: Vec::new(),
                alternatives: Vec::new(),
                edited_by_user: false,
                cut_off: false,
            },
            Block {
                id: "b2".to_string(),
                kind: BlockKind::Bullet,
                level: 0,
                runs: vec![
                    Run {
                        text: "Navadna ".to_string(),
                        bold: false,
                        italic: false,
                        highlight: None,
                        color: None,
                    },
                    Run {
                        text: "poudarjena".to_string(),
                        bold: false,
                        italic: false,
                        highlight: Some("yellow".to_string()),
                        color: None,
                    },
                ],
                source_refs: Vec::new(),
                alternatives: Vec::new(),
                edited_by_user: false,
                cut_off: false,
            },
            Block {
                id: "b3".to_string(),
                kind: BlockKind::Picture,
                level: 0,
                runs: Vec::new(),
                source_refs: vec![SourceRef {
                    image_id: "img1".to_string(),
                    r#box: Rect {
                        x: 10.0,
                        y: 10.0,
                        width: 120.0,
                        height: 60.0,
                    },
                }],
                alternatives: Vec::new(),
                edited_by_user: false,
                cut_off: false,
            },
        ];

        let tmp = std::env::temp_dir().join("shot2doc_m3_unit_test.docx");
        export_to_docx(&blocks, &images, &ProjectSettings::default(), &tmp).unwrap();
        let meta = std::fs::metadata(&tmp).unwrap();
        assert!(meta.len() > 2000);
        let _ = std::fs::remove_file(&tmp);
    }
}
