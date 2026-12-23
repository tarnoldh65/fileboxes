//! OpenDocument text (`.odt`).

use std::collections::HashMap;

use roxmltree::Node;

use super::{
    Archive, Result, attr, find, hex, kid, kids, parse, push_paragraph, push_run,
    table_with_pictures,
};
use crate::rich::{Item, List, Paragraph, Run};

pub fn read(bytes: &[u8]) -> Result<Vec<Item>> {
    let mut zip = Archive::new(bytes)?;
    let content = zip
        .text("content.xml")
        .ok_or("could not be read: it has no content in it.")?;
    let styles = zip.text("styles.xml").unwrap_or_else(|| "<x/>".into());
    let (content, styles) = (parse(&content)?, parse(&styles)?);
    let mut reader = Reader {
        zip,
        styles: HashMap::new(),
        lists: HashMap::new(),
    };
    for doc in [&styles, &content] {
        reader.read_styles(doc.root());
    }
    let mut items = Vec::new();
    if let Some(text) = find(content.root(), "text") {
        reader.blocks(text, &mut items);
    }
    Ok(items)
}

/// What a named style sets; unset properties come from its parent style.
#[derive(Default)]
struct Style {
    parent: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    color: Option<[u8; 3]>,
    highlight: Option<[u8; 3]>,
    size: Option<f32>,
    align: Option<&'static str>,
}

impl Style {
    fn read(style: Node) -> Self {
        let text = kid(style, "text-properties");
        let get = |name| text.and_then(|t| attr(t, name));
        let line = |name| get(name).map(|v| v != "none");
        Style {
            parent: attr(style, "parent-style-name").map(str::to_string),
            bold: get("font-weight")
                .map(|w| w == "bold" || w.parse::<u16>().is_ok_and(|w| w >= 600)),
            italic: get("font-style").map(|s| s == "italic" || s == "oblique"),
            underline: line("text-underline-style"),
            strike: line("text-line-through-style"),
            color: get("color").and_then(hex),
            highlight: get("background-color").and_then(hex),
            size: get("font-size")
                .and_then(|s| s.strip_suffix("pt"))
                .and_then(|s| s.parse().ok()),
            align: kid(style, "paragraph-properties")
                .and_then(|p| attr(p, "text-align"))
                .and_then(|a| match a {
                    "center" => Some("center"),
                    "end" | "right" => Some("right"),
                    _ => None,
                }),
        }
    }
}

struct Reader<'a> {
    zip: Archive<'a>,
    styles: HashMap<String, Style>,
    /// List styles: bullets or numbers at each level, from 1.
    lists: HashMap<String, HashMap<u8, List>>,
}

impl Reader<'_> {
    fn read_styles(&mut self, root: Node) {
        for node in root.descendants().filter(Node::is_element) {
            let Some(name) = attr(node, "name") else {
                continue;
            };
            match node.tag_name().name() {
                "style" => {
                    self.styles.insert(name.into(), Style::read(node));
                }
                "list-style" => {
                    let levels = node
                        .children()
                        .filter_map(|level| {
                            let list = match level.tag_name().name() {
                                "list-level-style-number" => List::Numbers,
                                "list-level-style-bullet" | "list-level-style-image" => {
                                    List::Bullets
                                }
                                _ => return None,
                            };
                            Some((attr(level, "level")?.parse().ok()?, list))
                        })
                        .collect();
                    self.lists.insert(name.into(), levels);
                }
                _ => {}
            }
        }
    }

    /// The first value a style or its parents set.
    fn style<T>(&self, name: Option<&str>, get: impl Fn(&Style) -> Option<T>) -> Option<T> {
        let mut name = name;
        // A parent chain this long is a loop.
        for _ in 0..20 {
            let style = self.styles.get(name?)?;
            if let Some(value) = get(style) {
                return Some(value);
            }
            name = style.parent.as_deref();
        }
        None
    }

    /// `run` with the text formatting a style sets.
    fn styled(&self, run: &Run, name: Option<&str>) -> Run {
        Run {
            text: String::new(),
            bold: self.style(name, |s| s.bold).unwrap_or(run.bold),
            italic: self.style(name, |s| s.italic).unwrap_or(run.italic),
            underline: self.style(name, |s| s.underline).unwrap_or(run.underline),
            strike: self.style(name, |s| s.strike).unwrap_or(run.strike),
            color: self.style(name, |s| s.color).or(run.color),
            highlight: self.style(name, |s| s.highlight).or(run.highlight),
            size: self.style(name, |s| s.size).or(run.size),
            link: run.link.clone(),
        }
    }

    fn blocks(&mut self, node: Node, items: &mut Vec<Item>) {
        for child in node.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "p" | "h" => self.paragraph(child, None, 0, items),
                "list" => self.list(child, None, 0, items),
                "table" => self.table(child, items),
                "section" => self.blocks(child, items),
                _ => {}
            }
        }
    }

    /// A list's items; nested lists are one level deeper and keep the list's style
    /// unless they name their own.
    fn list(&mut self, list: Node, style: Option<&str>, level: u8, items: &mut Vec<Item>) {
        let style = attr(list, "style-name").or(style).map(str::to_string);
        let kind = style
            .as_deref()
            .and_then(|s| self.lists.get(s)?.get(&(level + 1)).copied())
            .unwrap_or(List::Bullets);
        for item in list.children().filter(Node::is_element) {
            for child in item.children().filter(Node::is_element) {
                match child.tag_name().name() {
                    "p" | "h" => self.paragraph(child, Some(kind), level, items),
                    "list" => self.list(child, style.as_deref(), level + 1, items),
                    _ => {}
                }
            }
        }
    }

    fn table(&mut self, table: Node, items: &mut Vec<Item>) {
        let mut rows = Vec::new();
        self.rows(table, &mut rows);
        table_with_pictures(rows, items);
    }

    fn rows(&mut self, node: Node, rows: &mut Vec<Vec<Vec<Item>>>) {
        for child in node.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "table-row" => rows.push(
                    child
                        .children()
                        .filter(|c| {
                            matches!(c.tag_name().name(), "table-cell" | "covered-table-cell")
                        })
                        .map(|cell| {
                            let mut cell_items = Vec::new();
                            self.blocks(cell, &mut cell_items);
                            cell_items
                        })
                        .collect(),
                ),
                "table-header-rows" | "table-rows" | "table-row-group" => self.rows(child, rows),
                _ => {}
            }
        }
    }

    fn paragraph(&mut self, p: Node, list: Option<List>, level: u8, items: &mut Vec<Item>) {
        let style = attr(p, "style-name");
        let heading = (p.tag_name().name() == "h").then(|| {
            attr(p, "outline-level")
                .and_then(|l| l.parse().ok())
                .unwrap_or(1u8)
                .clamp(1, 6)
        });
        let mut paragraph = Paragraph {
            runs: Vec::new(),
            heading,
            align: self.style(style, |s| s.align),
            list,
            level,
        };
        let mut run = self.styled(&Run::default(), style);
        self.inline(p, &mut run, &mut paragraph, items);
        push_run(&mut run, &mut paragraph);
        push_paragraph(&mut paragraph, items);
    }

    /// Text, spans, links, and pictures. `run` collects text with the current
    /// formatting, and is added to the paragraph whenever the formatting changes.
    fn inline(
        &mut self,
        node: Node,
        run: &mut Run,
        paragraph: &mut Paragraph,
        items: &mut Vec<Item>,
    ) {
        for child in node.children() {
            if child.is_text() {
                run.text += child.text().unwrap_or_default();
                continue;
            }
            let inner = match child.tag_name().name() {
                "span" => self.styled(run, attr(child, "style-name")),
                "a" => Run {
                    text: String::new(),
                    link: attr(child, "href").map(str::to_string),
                    ..run.clone()
                },
                "s" => {
                    let count = attr(child, "c").and_then(|c| c.parse().ok()).unwrap_or(1);
                    // Spaces that HTML would otherwise collapse into one.
                    run.text += &"\u{a0}".repeat(count);
                    continue;
                }
                "tab" => {
                    run.text.push(' ');
                    continue;
                }
                "line-break" => {
                    run.text.push('\n');
                    continue;
                }
                "frame" => {
                    for image in kids(child, "image") {
                        let bytes = attr(image, "href")
                            .and_then(|href| self.zip.file(href))
                            .unwrap_or_default();
                        push_run(run, paragraph);
                        push_paragraph(paragraph, items);
                        items.push(Item::Image {
                            bytes,
                            caption: String::new(),
                        });
                    }
                    continue;
                }
                "note" | "annotation" => continue,
                _ => run.clone(),
            };
            push_run(run, paragraph);
            let mut inner = Run {
                text: String::new(),
                ..inner
            };
            self.inline(child, &mut inner, paragraph, items);
            push_run(&mut inner, paragraph);
        }
    }
}
