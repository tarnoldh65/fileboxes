//! Spreadsheets (`.xlsx`, `.ods`) and CSV files.

use std::io::Cursor;

use calamine::{Data, Ods, Reader, Sheets, Xlsx};

use super::Result;
use crate::rich::{Item, Paragraph, Run};

/// Each sheet with data, as a heading with its name and a table, then its pictures.
/// `ods` chooses OpenDocument over Excel.
pub fn read(bytes: &[u8], ods: bool) -> Result<Vec<Item>> {
    let unreadable = |e: &dyn std::fmt::Display| format!("could not be read: {e}.");
    let cursor = Cursor::new(bytes);
    let mut book = match ods {
        true => Sheets::Ods(Ods::new(cursor).map_err(|e| unreadable(&e))?),
        false => Sheets::Xlsx(Xlsx::new(cursor).map_err(|e| unreadable(&e))?),
    };
    let mut pictures = book.pictures_with_metadata();
    // OpenDocument files do not say which sheet holds a picture.
    let mut loose: Vec<Vec<u8>> = match pictures.is_empty() {
        true => book.pictures().unwrap_or_default(),
        false => Vec::new(),
    }
    .into_iter()
    .map(|(_, bytes)| bytes)
    .collect();
    let mut items = Vec::new();
    for name in book.sheet_names() {
        let range = book.worksheet_range(&name).map_err(|e| unreadable(&e))?;
        let (here, rest): (Vec<_>, Vec<_>) =
            pictures.into_iter().partition(|p| p.sheet_name == name);
        pictures = rest;
        if range.is_empty() && here.is_empty() {
            continue;
        }
        items.push(Item::Paragraph(Paragraph {
            runs: vec![text(name)],
            heading: Some(2),
            ..Paragraph::default()
        }));
        if !range.is_empty() {
            items.push(Item::Table(
                range
                    .rows()
                    .map(|row| row.iter().map(cell_text).collect())
                    .collect(),
            ));
        }
        items.extend(here.into_iter().map(|p| picture(p.data)));
    }
    loose.extend(pictures.into_iter().map(|p| p.data));
    items.extend(loose.into_iter().map(picture));
    Ok(items)
}

/// One table; short rows are padded.
pub fn csv(bytes: &[u8]) -> Result<Vec<Item>> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut rows = Vec::new();
    let records = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(bytes)
        .into_byte_records();
    for record in records {
        let record = record.map_err(|e| format!("could not be read: {e}."))?;
        rows.push(
            record
                .iter()
                .map(|field| paragraphs(String::from_utf8_lossy(field).into_owned()))
                .collect(),
        );
    }
    Ok(match rows.is_empty() {
        true => Vec::new(),
        false => vec![Item::Table(rows)],
    })
}

fn text(text: String) -> Run {
    Run {
        text,
        ..Run::default()
    }
}

/// A cell's text as its paragraphs; an empty cell has none.
fn paragraphs(cell: String) -> Vec<Paragraph> {
    match cell.is_empty() {
        true => Vec::new(),
        false => vec![Paragraph {
            runs: vec![text(cell)],
            ..Paragraph::default()
        }],
    }
}

/// A cell as shown: dates as dates, everything else as its value.
fn cell_text(cell: &Data) -> Vec<Paragraph> {
    let shown = match cell {
        Data::DateTime(date) if !date.is_duration() => match date.as_datetime() {
            // Shown as `2026-12-23 13:30:00`; midnight is a date alone.
            Some(at) => {
                let at = at.to_string();
                at.strip_suffix(" 00:00:00").unwrap_or(&at).to_string()
            }
            None => cell.to_string(),
        },
        _ => cell.to_string(),
    };
    paragraphs(shown)
}

fn picture(bytes: Vec<u8>) -> Item {
    Item::Image {
        bytes,
        caption: String::new(),
    }
}
