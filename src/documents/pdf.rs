//! PDF files: text and pictures, page by page.

use lopdf::Document;
use lopdf::xobject::PdfImage;

use super::Result;
use crate::rich::{Item, Paragraph, Run};

pub fn read(bytes: &[u8]) -> Result<Vec<Item>> {
    let unreadable = |e: &dyn std::fmt::Display| format!("could not be read: {e}.");
    let texts = pdf_extract::extract_text_from_mem_by_pages(bytes).map_err(|e| unreadable(&e))?;
    let document = Document::load_mem(bytes).map_err(|e| unreadable(&e))?;
    let mut items = Vec::new();
    for ((_, page), text) in document.get_pages().into_iter().zip(texts) {
        // Paragraphs are separated by blank lines; their lines are kept as lines.
        for paragraph in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
            items.push(Item::Paragraph(Paragraph {
                runs: vec![Run {
                    text: paragraph.to_string(),
                    ..Run::default()
                }],
                ..Paragraph::default()
            }));
        }
        for image in document.get_page_images(page).unwrap_or_default() {
            items.push(Item::Image {
                bytes: picture(&document, &image),
                caption: String::new(),
            });
        }
    }
    Ok(items)
}

/// A picture as a file the browser can show: JPEGs as they are, and plain RGB or
/// grayscale pixels as a PNG. Anything else is empty, so it is left out and counted.
fn picture(document: &Document, image: &PdfImage) -> Vec<u8> {
    let filters = image.filters.clone().unwrap_or_default();
    match filters.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["DCTDecode"] => image.content.to_vec(),
        [] | ["FlateDecode"] => pixels(document, image).unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn pixels(document: &Document, image: &PdfImage) -> Option<Vec<u8>> {
    let (color, channels) = match (image.color_space.as_deref(), image.bits_per_component) {
        (Some("DeviceRGB"), Some(8)) => (png::ColorType::Rgb, 3),
        (Some("DeviceGray"), Some(8)) => (png::ColorType::Grayscale, 1),
        _ => return None,
    };
    let data = document
        .get_object(image.id)
        .ok()?
        .as_stream()
        .ok()?
        .decompressed_content()
        .unwrap_or_else(|_| image.content.to_vec());
    let (width, height) = (
        u32::try_from(image.width).ok()?,
        u32::try_from(image.height).ok()?,
    );
    if data.len() != width as usize * height as usize * channels {
        return None;
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().ok()?.write_image_data(&data).ok()?;
    Some(out)
}
