//! Formatted text, tables, and pictures read from other formats, and their conversion to
//! page blocks. Shared by the OneNote importer and dropped documents.

use crate::model::{Block, Content, Id, Table};
use crate::sanitize::{escape, sanitize};

/// Something read from a document, in reading order.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Paragraph(Paragraph),
    /// Rows of cells, each cell a list of paragraphs.
    Table(Vec<Vec<Vec<Paragraph>>>),
    Image {
        bytes: Vec<u8>,
        caption: String,
    },
    File {
        bytes: Vec<u8>,
        name: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum List {
    Bullets,
    Numbers,
}

impl List {
    fn tag(self) -> &'static str {
        match self {
            List::Bullets => "ul",
            List::Numbers => "ol",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Paragraph {
    pub runs: Vec<Run>,
    /// 1 to 6 for Heading 1 to Heading 6.
    pub heading: Option<u8>,
    /// `center` or `right`; `None` is left.
    pub align: Option<&'static str>,
    pub list: Option<List>,
    /// Indent level; nested list items have a higher level than their parent.
    pub level: u8,
}

impl Paragraph {
    fn is_empty(&self) -> bool {
        self.runs.iter().all(|r| r.text.trim().is_empty())
    }
}

/// A stretch of text with one formatting.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Option<[u8; 3]>,
    pub highlight: Option<[u8; 3]>,
    /// Font size in points.
    pub size: Option<f32>,
    pub link: Option<String>,
}

/// The default font size of OneNote and Word, which is left out of the HTML.
const DEFAULT_SIZE: f32 = 11.0;

/// Items as blocks: paragraphs in a row become one text block; tables, images, and files
/// are blocks of their own. `attach` stores an attachment's bytes and returns its id.
pub fn blocks(items: Vec<Item>, attach: &mut impl FnMut(Vec<u8>) -> Id) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut text = Vec::new();
    for item in items {
        let content = match item {
            Item::Paragraph(p) => {
                text.push(p);
                continue;
            }
            Item::Table(rows) => Content::Table(table(&rows)),
            Item::Image { bytes, caption } => Content::Image {
                attachment: attach(bytes),
                caption,
            },
            Item::File { bytes, name } => Content::File {
                attachment: attach(bytes),
                file_name: name,
            },
        };
        push_text(&mut blocks, &mut text);
        blocks.push(Block::new(content));
    }
    push_text(&mut blocks, &mut text);
    blocks
}

fn push_text(blocks: &mut Vec<Block>, text: &mut Vec<Paragraph>) {
    let html = paragraphs_html(text);
    text.clear();
    if !html.is_empty() {
        blocks.push(Block::new(Content::Text {
            html: sanitize(&html),
        }));
    }
}

/// A table with every row padded to the widest one. A cell's paragraphs are joined
/// with line breaks.
fn table(rows: &[Vec<Vec<Paragraph>>]) -> Table {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let mut cells: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            let mut cells: Vec<String> = row
                .iter()
                .map(|cell| {
                    let lines: Vec<String> = cell
                        .iter()
                        .filter(|p| !p.is_empty())
                        .map(|p| inline_html(&p.runs))
                        .collect();
                    sanitize(&lines.join("<br>"))
                })
                .collect();
            cells.resize(columns, String::new());
            cells
        })
        .collect();
    if cells.is_empty() {
        cells.push(vec![String::new()]);
    }
    Table { cells }
}

/// Paragraphs as HTML: list items are nested by level; other paragraphs become
/// headings, aligned divs, or plain paragraphs. Empty paragraphs are dropped.
fn paragraphs_html(paragraphs: &[Paragraph]) -> String {
    let mut html = String::new();
    // The lists open around the current item, innermost last.
    let mut open: Vec<(List, u8)> = Vec::new();
    for p in paragraphs.iter().filter(|p| !p.is_empty()) {
        let content = inline_html(&p.runs);
        let Some(list) = p.list else {
            while let Some((list, _)) = open.pop() {
                html += &format!("</li></{}>", list.tag());
            }
            let tag = match (p.heading, p.align) {
                (Some(n), _) => format!("h{n}"),
                (None, Some(_)) => "div".into(),
                (None, None) => "p".into(),
            };
            let style = p
                .align
                .map(|a| format!(" style=\"text-align:{a}\""))
                .unwrap_or_default();
            html += &format!("<{tag}{style}>{content}</{tag}>");
            continue;
        };
        while let Some(&(other, level)) = open.last()
            && (level > p.level || (level == p.level && other != list))
        {
            html += &format!("</li></{}>", other.tag());
            open.pop();
        }
        if open.last().is_some_and(|&(_, level)| level == p.level) {
            html += "</li><li>";
        } else {
            html += &format!("<{}><li>", list.tag());
            open.push((list, p.level));
        }
        html += &content;
    }
    while let Some((list, _)) = open.pop() {
        html += &format!("</li></{}>", list.tag());
    }
    html
}

/// Runs as inline HTML. Leading spaces of the first run are kept, so indented lines
/// such as pasted commands keep their indent; trailing spaces of the last are dropped.
fn inline_html(runs: &[Run]) -> String {
    let last = runs.len().saturating_sub(1);
    runs.iter()
        .enumerate()
        .map(|(i, run)| run_html(run, i == 0, i == last))
        .collect()
}

fn run_html(run: &Run, first: bool, last: bool) -> String {
    let mut text = if last { run.text.trim_end() } else { &run.text }.to_string();
    if first {
        let rest = text.trim_start_matches(' ');
        text = "\u{a0}".repeat(text.len() - rest.len()) + rest;
    }
    let mut html = escape(&text).replace(['\u{b}', '\n', '\r'], "<br>");
    // OneNote links typed URLs without storing a separate target.
    let trimmed = text.trim();
    let bare_url =
        (trimmed.starts_with("http://") || trimmed.starts_with("https://")).then_some(trimmed);
    if let Some(link) = run.link.as_deref().or(bare_url) {
        html = format!("<a href=\"{}\">{html}</a>", escape(link));
    }
    let style: Vec<String> = [
        run.color
            .map(|[r, g, b]| format!("color:#{r:02x}{g:02x}{b:02x}")),
        run.highlight
            .map(|[r, g, b]| format!("background-color:#{r:02x}{g:02x}{b:02x}")),
        run.size
            .filter(|&s| s != DEFAULT_SIZE)
            .map(|s| format!("font-size:{s}pt")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !style.is_empty() {
        html = format!("<span style=\"{}\">{html}</span>", style.join(";"));
    }
    for (on, tag) in [
        (run.bold, "b"),
        (run.italic, "i"),
        (run.underline, "u"),
        (run.strike, "s"),
    ] {
        if on {
            html = format!("<{tag}>{html}</{tag}>");
        }
    }
    html
}
