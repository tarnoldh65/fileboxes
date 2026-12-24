//! Pasted HTML (from a web page, Word, Google Docs, ...) as blocks. The HTML becomes
//! Markdown, the format pages are saved in, and the Markdown becomes blocks.

use std::rc::Rc;

use markup5ever_rcdom::{Node, NodeData};

use base64::Engine;
use htmd::element_handler::{HandlerResult, Handlers};
use htmd::options::{BrStyle, BulletListMarker, Options, TranslationMode};
use htmd::{Element, HtmlToMarkdown};
use pulldown_cmark::{Event, Parser, Tag, TagEnd, html};

use crate::markdown::{parse_table, text_of};
use crate::model::Content;
use crate::sanitize::{escape, sanitize};

/// A block, or a picture still to be fetched.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Block(Content),
    Picture { url: String, caption: String },
}

/// The pasted HTML as blocks and pictures, in order.
pub fn convert(html: &str) -> Vec<Piece> {
    pieces(&to_markdown(html))
}

/// The HTML of pasted content that is only text, which can go in at the cursor. A
/// single paragraph comes without its `<p>`, so it joins the paragraph at the cursor.
pub fn only_text(pieces: &[Piece]) -> Option<&str> {
    let [Piece::Block(Content::Text { html })] = pieces else {
        return None;
    };
    let inner = html
        .strip_prefix("<p>")
        .and_then(|h| h.strip_suffix("</p>"))
        .filter(|inner| !inner.contains("<p>"));
    Some(inner.unwrap_or(html))
}

// ---- HTML to Markdown ----

fn attr<'a>(element: &'a Element, name: &str) -> Option<&'a str> {
    element
        .attrs
        .iter()
        .find(|a| &*a.name.local == name)
        .map(|a| a.value.as_ref())
}

/// A style's declarations as lowercase `(property, value)` pairs.
fn declarations(element: &Element) -> Vec<(String, String)> {
    attr(element, "style")
        .unwrap_or_default()
        .split(';')
        .filter_map(|d| {
            let (property, value) = d.split_once(':')?;
            Some((
                property.trim().to_ascii_lowercase(),
                value.trim().to_ascii_lowercase(),
            ))
        })
        .collect()
}

fn style<'a>(styles: &'a [(String, String)], property: &str) -> Option<&'a str> {
    styles
        .iter()
        .rev()
        .find(|(p, _)| p == property)
        .map(|(_, v)| v.as_str())
}

fn is_bold(weight: &str) -> bool {
    weight == "bold" || weight == "bolder" || weight.parse::<u16>().is_ok_and(|w| w >= 600)
}

/// Colors and sizes that are only the usual defaults, which pasted text drops.
fn is_default(property: &str, value: &str) -> bool {
    match property {
        "color" => matches!(
            value,
            "black" | "#000" | "#000000" | "rgb(0, 0, 0)" | "rgb(0,0,0)" | "windowtext" | "inherit"
        ),
        "background-color" => matches!(
            value,
            "white" | "#fff" | "#ffffff" | "rgb(255, 255, 255)" | "transparent" | "inherit"
        ),
        "font-size" => {
            let number = |unit| value.strip_suffix(unit)?.trim().parse::<f32>().ok();
            matches!(value, "medium" | "inherit")
                || number("pt").is_some_and(|pt| pt == 11.0 || pt == 12.0)
                || number("px") == Some(16.0)
        }
        _ => false,
    }
}

/// Inline formatting set by style, as Google Docs and Word do: bold, italic, and
/// underline as Markdown or tags; color, highlight, and size as a span.
fn styled(handlers: &dyn Handlers, element: Element) -> Option<HandlerResult> {
    let mut content = handlers.walk_children(element.node).content;
    if content.trim().is_empty() {
        return Some(content.into());
    }
    let styles = declarations(&element);
    let tag = element.tag;
    let bold = match style(&styles, "font-weight") {
        Some(weight) => is_bold(weight),
        // Google Docs wraps what it copies in a `<b>` styled as not bold.
        None => matches!(tag, "b" | "strong"),
    };
    let italic = style(&styles, "font-style")
        .map(|s| s == "italic" || s == "oblique")
        .unwrap_or(matches!(tag, "i" | "em"));
    let decoration = style(&styles, "text-decoration")
        .or(style(&styles, "text-decoration-line"))
        .unwrap_or_default();
    let underline = decoration.contains("underline") || tag == "u";
    let strike = decoration.contains("line-through") || matches!(tag, "s" | "strike" | "del");
    let kept: Vec<String> = ["color", "background-color", "font-size"]
        .into_iter()
        .filter_map(|p| {
            let value = style(&styles, p)?;
            (!is_default(p, value)).then(|| format!("{p}:{value}"))
        })
        .collect();
    // Markdown markers must touch the text, so spaces go outside them.
    let (lead, rest) = content.split_at(content.len() - content.trim_start().len());
    let (inner, trail) = rest.split_at(rest.trim_end().len());
    let mut inner = inner.to_string();
    for (on, open, close) in [
        (strike, "<s>", "</s>"),
        (underline, "<u>", "</u>"),
        (italic, "*", "*"),
        (bold, "**", "**"),
    ] {
        if on {
            inner = format!("{open}{inner}{close}");
        }
    }
    if !kept.is_empty() {
        inner = format!("<span style=\"{}\">{inner}</span>", kept.join(";"));
    }
    content = format!("{lead}{inner}{trail}");
    Some(content.into())
}

/// Paragraphs and other blocks: their content as a paragraph, centered or right
/// aligned when their style says so.
fn block(handlers: &dyn Handlers, element: Element) -> Option<HandlerResult> {
    let content = handlers.walk_children(element.node).content;
    let content = content.trim_matches('\n');
    if content.trim().is_empty() {
        return Some("".into());
    }
    let align = style(&declarations(&element), "text-align").and_then(|a| match a {
        "center" => Some("center"),
        "right" | "end" => Some("right"),
        _ => None,
    });
    Some(
        match align {
            Some(align) => {
                format!("\n\n<div style=\"text-align:{align}\">\n\n{content}\n\n</div>\n\n")
            }
            None => format!("\n\n{content}\n\n"),
        }
        .into(),
    )
}

fn dropped(_: &dyn Handlers, _: Element) -> Option<HandlerResult> {
    Some("".into())
}

/// Elements found under `node`, depth first, with the given tag.
fn elements(node: &Rc<Node>, tags: &[&str], out: &mut Vec<Rc<Node>>) {
    for child in node.children.borrow().iter() {
        if let NodeData::Element { name, .. } = &child.data
            && tags.contains(&&*name.local)
        {
            out.push(child.clone());
            continue;
        }
        elements(child, tags, out);
    }
}

/// A table as a Markdown table, its first row the header. A cell's content goes on one
/// line, with line breaks as `<br>`.
fn table(handlers: &dyn Handlers, element: Element) -> Option<HandlerResult> {
    let mut rows = Vec::new();
    elements(element.node, &["tr"], &mut rows);
    let rows: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            let mut cells = Vec::new();
            elements(row, &["td", "th"], &mut cells);
            cells
                .iter()
                .map(|cell| {
                    let content = handlers.walk_children(cell).content;
                    let lines: Vec<&str> = content
                        .lines()
                        // A line break inside the cell ends its line with `\`.
                        .map(|l| l.trim().trim_end_matches('\\').trim_end())
                        .filter(|l| !l.is_empty())
                        .collect();
                    lines.join("<br>").replace('|', "\\|")
                })
                .collect()
        })
        .filter(|row: &Vec<String>| !row.is_empty())
        .collect();
    let columns = rows.iter().map(Vec::len).max()?;
    let line = |row: &[String]| {
        let mut cells = row.to_vec();
        cells.resize(columns, String::new());
        format!("| {} |", cells.join(" | "))
    };
    let mut markdown = vec![line(&rows[0]), line(&vec!["---".into(); columns])];
    markdown.extend(rows[1..].iter().map(|r| line(r)));
    Some(format!("\n\n{}\n\n", markdown.join("\n")).into())
}

fn to_markdown(html: &str) -> String {
    HtmlToMarkdown::builder()
        .options(Options {
            translation_mode: TranslationMode::Pure,
            bullet_list_marker: BulletListMarker::Dash,
            ul_bullet_spacing: 1,
            ol_number_spacing: 1,
            br_style: BrStyle::Backslash,
            ..Default::default()
        })
        .skip_tags(vec![
            "script", "style", "noscript", "template", "svg", "canvas", "iframe", "object",
            "input", "select", "textarea", "button", "head", "title", "meta", "link",
        ])
        .add_handler(
            vec![
                "span", "font", "b", "strong", "i", "em", "u", "s", "strike", "del",
            ],
            styled,
        )
        .add_handler(
            vec![
                "p",
                "div",
                "section",
                "article",
                "main",
                "header",
                "footer",
                "aside",
                "nav",
                "figure",
                "figcaption",
                "center",
                "address",
                "dl",
                "dt",
                "dd",
            ],
            block,
        )
        .add_handler(vec!["table"], table)
        .add_handler(vec!["form"], block)
        .add_handler(vec!["o:p"], dropped)
        .build()
        .convert(html)
        .unwrap_or_default()
}

// ---- Markdown to blocks ----

/// Each top-level element of the Markdown, by its events.
fn top_level(md: &str) -> Vec<Vec<Event<'_>>> {
    let options =
        pulldown_cmark::Options::ENABLE_TABLES | pulldown_cmark::Options::ENABLE_STRIKETHROUGH;
    let mut elements = Vec::new();
    let mut current = Vec::new();
    let mut depth = 0;
    for event in Parser::new_ext(md, options) {
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => {}
        }
        current.push(event);
        if depth == 0 {
            elements.push(std::mem::take(&mut current));
        }
    }
    elements
}

/// Tables and code are blocks of their own; pictures follow the element they were in;
/// everything else between them is one text block.
fn pieces(md: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut text: Vec<Event> = Vec::new();
    let flush = |text: &mut Vec<Event>, pieces: &mut Vec<Piece>| {
        let mut html = String::new();
        html::push_html(&mut html, text.drain(..));
        let html = sanitize(html.trim());
        if !html.trim().is_empty() {
            pieces.push(Piece::Block(Content::Text { html }));
        }
    };
    for events in top_level(md) {
        match &events[0] {
            Event::Start(Tag::Table(_)) => {
                flush(&mut text, &mut pieces);
                pieces.push(Piece::Block(Content::Table(parse_table(&events))));
            }
            Event::Start(Tag::CodeBlock(_)) => {
                flush(&mut text, &mut pieces);
                let code = text_of(&events);
                pieces.push(Piece::Block(Content::Code {
                    text: code.strip_suffix('\n').unwrap_or(&code).into(),
                }));
            }
            _ => {
                let mut pictures = Vec::new();
                let mut rest = Vec::new();
                let mut picture: Option<(String, Vec<Event>)> = None;
                for event in events {
                    match event {
                        Event::Start(Tag::Image { dest_url, .. }) => {
                            picture = Some((dest_url.into_string(), Vec::new()));
                        }
                        Event::End(TagEnd::Image) => {
                            let (url, inner) = picture.take().expect("image started");
                            pictures.push(Piece::Picture {
                                url,
                                caption: text_of(&inner),
                            });
                        }
                        event => match &mut picture {
                            Some((_, inner)) => inner.push(event),
                            None => rest.push(event),
                        },
                    }
                }
                // An element that held only pictures leaves nothing behind.
                if pictures.is_empty() || rest.iter().any(shows_something) {
                    text.extend(rest);
                }
                if !pictures.is_empty() {
                    flush(&mut text, &mut pieces);
                    pieces.extend(pictures);
                }
            }
        }
    }
    flush(&mut text, &mut pieces);
    pieces
}

/// Whether an event puts something on the page.
fn shows_something(event: &Event) -> bool {
    match event {
        Event::Text(t) => !t.trim().is_empty(),
        Event::Start(_) | Event::End(_) | Event::SoftBreak | Event::HardBreak => false,
        _ => true,
    }
}

// ---- Pictures ----

/// Where a pasted picture's bytes are.
#[derive(Debug, PartialEq)]
pub enum Source {
    /// Inside the pasted content itself.
    Data(Vec<u8>),
    Web(String),
    /// A file on this computer, by its path.
    Local(String),
    Unusable,
}

pub fn source(url: &str) -> Source {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    if lower.starts_with("data:") {
        return data(url).map_or(Source::Unusable, Source::Data);
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Source::Web(url.into());
    }
    if lower.starts_with("file:") {
        let path = percent_decode(url[5..].trim_start_matches('/').as_bytes());
        let path = String::from_utf8_lossy(&path).into_owned();
        // `file:///C:/x` is `C:/x`; `file:///home/x` is `/home/x`.
        let windows = path.as_bytes().get(1) == Some(&b':');
        return Source::Local(if windows { path } else { format!("/{path}") });
    }
    Source::Unusable
}

/// The bytes of a `data:` address.
fn data(url: &str) -> Option<Vec<u8>> {
    let (head, payload) = url.split_once(',')?;
    if head.ends_with(";base64") {
        let payload: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
        base64::engine::general_purpose::STANDARD
            .decode(payload)
            .ok()
    } else {
        Some(percent_decode(payload.as_bytes()))
    }
}

fn percent_decode(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    out
}

/// A text block linking to a picture that could not be had.
pub fn link(url: &str, caption: &str) -> Content {
    let caption = if caption.trim().is_empty() {
        "Picture"
    } else {
        caption
    };
    Content::Text {
        html: sanitize(&format!(
            "<p><a href=\"{}\">{}</a></p>",
            escape(url),
            escape(caption)
        )),
    }
}

#[cfg(test)]
mod tests;
