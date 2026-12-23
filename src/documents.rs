//! Files dropped onto a page: documents, spreadsheets, and PDFs become blocks.
//!
//! Each format is read into [`Item`]s, which [`rich::blocks`] turns into blocks.

mod docx;
mod odt;
mod pdf;
mod sheet;
#[cfg(test)]
mod tests;

use std::io::{self, Cursor, Read};

use roxmltree::Node;
use uuid::Uuid;
use zip::ZipArchive;

use crate::model::{Block, Id};
use crate::rich::{self, Item, Paragraph, Run};

/// Why a file could not be read, said after its name.
type Result<T> = std::result::Result<T, String>;

/// The blocks a dropped file becomes, and the bytes of their attachments.
#[derive(Debug)]
pub struct Dropped {
    pub blocks: Vec<Block>,
    pub attachments: Vec<(Id, Vec<u8>)>,
    /// Pictures left out because the browser cannot show them.
    pub skipped: usize,
}

/// Converts a dropped file, chosen by its extension. Errors name the file.
pub fn convert(file_name: &str, bytes: &[u8]) -> io::Result<Dropped> {
    let extension = file_name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let items = match extension.as_str() {
        "docx" => docx::read(bytes),
        "odt" => odt::read(bytes),
        "xlsx" => sheet::read(bytes, false),
        "ods" => sheet::read(bytes, true),
        "csv" => sheet::csv(bytes),
        "pdf" => pdf::read(bytes),
        "gdoc" | "gsheet" | "gslides" => Err("is a Google Drive shortcut, which holds only a \
            link. Download it from Google as .docx, .odt, .xlsx, .ods, or .csv first."
            .into()),
        _ => Err(
            "cannot be brought onto a page. Drop a .docx, .odt, .xlsx, .ods, .csv, or \
            .pdf file."
                .into(),
        ),
    }
    .and_then(|items| match items.is_empty() {
        true => Err("has nothing in it to bring over.".into()),
        false => Ok(items),
    })
    .map_err(|why| io::Error::other(format!("{file_name} {why}")))?;

    let mut skipped = 0;
    let items: Vec<Item> = items
        .into_iter()
        .filter(|item| match item {
            Item::Image { bytes, .. } if picture_type(bytes).is_none() => {
                skipped += 1;
                false
            }
            _ => true,
        })
        .collect();
    let mut attachments = Vec::new();
    let blocks = rich::blocks(items, &mut |bytes| {
        let id = Uuid::new_v4();
        attachments.push((id, bytes));
        id
    });
    Ok(Dropped {
        blocks,
        attachments,
        skipped,
    })
}

/// The type of a picture the browser can show, or `None`.
pub fn picture_type(bytes: &[u8]) -> Option<&'static str> {
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        [b'B', b'M', ..] => Some("image/bmp"),
        _ if text.starts_with("<svg") || text.starts_with("<?xml") && text.contains("<svg") => {
            Some("image/svg+xml")
        }
        _ => None,
    }
}

/// The parts of a zip-based document (Word, OpenDocument).
struct Archive<'a>(ZipArchive<Cursor<&'a [u8]>>);

impl<'a> Archive<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self> {
        ZipArchive::new(Cursor::new(bytes))
            .map(Self)
            .map_err(|_| "could not be read: it is not a valid file of its type.".into())
    }

    fn file(&mut self, path: &str) -> Option<Vec<u8>> {
        let mut file = self.0.by_name(path).ok()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    fn text(&mut self, path: &str) -> Option<String> {
        self.file(path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }
}

fn parse(xml: &str) -> Result<roxmltree::Document<'_>> {
    roxmltree::Document::parse(xml).map_err(|e| format!("could not be read: {e}."))
}

// XML helpers that go by local names, so namespace prefixes do not matter.

fn attr<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.attributes()
        .find(|a| a.name() == name)
        .map(|a| a.value())
}

fn kids<'a, 'i>(node: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children()
        .filter(move |n| n.is_element() && n.tag_name().name() == name)
}

fn kid<'a, 'i>(node: Node<'a, 'i>, name: &'static str) -> Option<Node<'a, 'i>> {
    kids(node, name).next()
}

fn find<'a, 'i>(node: Node<'a, 'i>, name: &'static str) -> Option<Node<'a, 'i>> {
    node.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == name)
}

/// `RRGGBB` or `#RRGGBB` as a color.
fn hex(text: &str) -> Option<[u8; 3]> {
    let text = text.trim_start_matches('#');
    if text.len() != 6 {
        return None;
    }
    let part = |i: usize| u8::from_str_radix(text.get(i..i + 2)?, 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

/// Table cells' pictures go after the table, since a table cell holds only text.
fn table_with_pictures(rows: Vec<Vec<Vec<Item>>>, items: &mut Vec<Item>) {
    let mut pictures = Vec::new();
    let rows = rows
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|cell| {
                    cell.into_iter()
                        .filter_map(|item| match item {
                            Item::Paragraph(p) => Some(p),
                            other => {
                                pictures.push(other);
                                None
                            }
                        })
                        .collect()
                })
                .collect()
        })
        .collect();
    items.push(Item::Table(rows));
    items.extend(pictures);
}

/// Adds the run's text so far to the paragraph, keeping its formatting for more text.
fn push_run(run: &mut Run, paragraph: &mut Paragraph) {
    if !run.text.is_empty() {
        paragraph.runs.push(run.clone());
        run.text.clear();
    }
}

/// Adds the paragraph's runs so far as an item, keeping its formatting for more runs.
fn push_paragraph(paragraph: &mut Paragraph, items: &mut Vec<Item>) {
    if !paragraph.runs.is_empty() {
        items.push(Item::Paragraph(paragraph.clone()));
        paragraph.runs.clear();
    }
}
