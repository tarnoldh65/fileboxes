//! Word documents (`.docx`).

use std::collections::HashMap;

use roxmltree::Node;

use super::{
    Archive, Result, attr, find, hex, kid, kids, parse, push_paragraph, push_run,
    table_with_pictures,
};
use crate::rich::{Item, List, Paragraph, Run};

pub fn read(bytes: &[u8]) -> Result<Vec<Item>> {
    let mut zip = Archive::new(bytes)?;
    let document = zip
        .text("word/document.xml")
        .ok_or("could not be read: it has no document in it.")?;
    let text = |zip: &mut Archive, path| zip.text(path).unwrap_or_else(|| "<x/>".into());
    let (rels, numbering, styles) = (
        text(&mut zip, "word/_rels/document.xml.rels"),
        text(&mut zip, "word/numbering.xml"),
        text(&mut zip, "word/styles.xml"),
    );
    let mut reader = Reader {
        rels: targets(&parse(&rels)?),
        lists: lists(&parse(&numbering)?),
        headings: headings(&parse(&styles)?),
        zip,
    };
    let document = parse(&document)?;
    let mut items = Vec::new();
    if let Some(body) = find(document.root(), "body") {
        reader.blocks(body, &mut items);
    }
    Ok(items)
}

/// Relationship ids and their targets: picture paths and link addresses.
fn targets(rels: &roxmltree::Document) -> HashMap<String, String> {
    rels.descendants()
        .filter_map(|n| Some((attr(n, "Id")?.into(), attr(n, "Target")?.into())))
        .collect()
}

/// Whether each list, at each level, has bullets or numbers.
fn lists(numbering: &roxmltree::Document) -> HashMap<(String, u8), List> {
    let root = numbering.root_element();
    let mut formats = HashMap::new();
    for num in kids(root, "num") {
        let (Some(id), Some(abstract_id)) = (
            attr(num, "numId"),
            kid(num, "abstractNumId").and_then(|n| attr(n, "val")),
        ) else {
            continue;
        };
        let Some(definition) =
            kids(root, "abstractNum").find(|a| attr(*a, "abstractNumId") == Some(abstract_id))
        else {
            continue;
        };
        for level in kids(definition, "lvl") {
            let Some(at) = attr(level, "ilvl").and_then(|l| l.parse().ok()) else {
                continue;
            };
            let format = kid(level, "numFmt").and_then(|n| attr(n, "val"));
            let list = match format {
                Some("bullet") => List::Bullets,
                _ => List::Numbers,
            };
            formats.insert((id.to_string(), at), list);
        }
    }
    formats
}

/// Paragraph styles that are headings, and their level.
fn headings(styles: &roxmltree::Document) -> HashMap<String, u8> {
    kids(styles.root_element(), "style")
        .filter_map(|style| {
            let name = kid(style, "name").and_then(|n| attr(n, "val"))?;
            let level = name
                .to_ascii_lowercase()
                .strip_prefix("heading ")?
                .parse()
                .ok()
                .filter(|l| (1..=6).contains(l))?;
            Some((attr(style, "styleId")?.to_string(), level))
        })
        .collect()
}

/// Whether an on/off property such as `<w:b/>` is on.
fn on(node: Option<Node>) -> bool {
    node.is_some_and(|n| !matches!(attr(n, "val"), Some("0" | "false" | "off" | "none")))
}

fn highlight(name: &str) -> Option<[u8; 3]> {
    Some(match name {
        "yellow" => [0xff, 0xff, 0x00],
        "green" => [0x00, 0xff, 0x00],
        "cyan" => [0x00, 0xff, 0xff],
        "magenta" => [0xff, 0x00, 0xff],
        "blue" => [0x00, 0x00, 0xff],
        "red" => [0xff, 0x00, 0x00],
        "darkBlue" => [0x00, 0x00, 0x80],
        "darkCyan" => [0x00, 0x80, 0x80],
        "darkGreen" => [0x00, 0x80, 0x00],
        "darkMagenta" => [0x80, 0x00, 0x80],
        "darkRed" => [0x80, 0x00, 0x00],
        "darkYellow" => [0x80, 0x80, 0x00],
        "darkGray" => [0x80, 0x80, 0x80],
        "lightGray" => [0xc0, 0xc0, 0xc0],
        "black" => [0x00, 0x00, 0x00],
        "white" => [0xff, 0xff, 0xff],
        _ => return None,
    })
}

struct Reader<'a> {
    zip: Archive<'a>,
    rels: HashMap<String, String>,
    lists: HashMap<(String, u8), List>,
    headings: HashMap<String, u8>,
}

impl Reader<'_> {
    fn blocks(&mut self, node: Node, items: &mut Vec<Item>) {
        for child in node.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "p" => self.paragraph(child, items),
                "tbl" => self.table(child, items),
                "sdt" => {
                    if let Some(content) = kid(child, "sdtContent") {
                        self.blocks(content, items);
                    }
                }
                _ => {}
            }
        }
    }

    fn table(&mut self, table: Node, items: &mut Vec<Item>) {
        let rows = kids(table, "tr")
            .map(|row| {
                kids(row, "tc")
                    .map(|cell| {
                        let mut cell_items = Vec::new();
                        self.blocks(cell, &mut cell_items);
                        cell_items
                    })
                    .collect()
            })
            .collect();
        table_with_pictures(rows, items);
    }

    fn paragraph(&mut self, p: Node, items: &mut Vec<Item>) {
        let props = kid(p, "pPr");
        let prop = |name| {
            props
                .and_then(|n| kid(n, name))
                .and_then(|n| attr(n, "val"))
        };
        let numbering = props.and_then(|n| kid(n, "numPr"));
        let level: u8 = numbering
            .and_then(|n| kid(n, "ilvl"))
            .and_then(|n| attr(n, "val")?.parse().ok())
            .unwrap_or(0);
        let list = numbering
            .and_then(|n| kid(n, "numId"))
            .and_then(|n| attr(n, "val"))
            .and_then(|id| self.lists.get(&(id.to_string(), level)).copied());
        let mut paragraph = Paragraph {
            runs: Vec::new(),
            heading: prop("pStyle").and_then(|s| self.headings.get(s).copied()),
            align: match prop("jc") {
                Some("center") => Some("center"),
                Some("right" | "end") => Some("right"),
                _ => None,
            },
            list,
            level,
        };
        self.inline(p, None, &mut paragraph, items);
        push_paragraph(&mut paragraph, items);
    }

    /// The runs of a paragraph, including those inside links and tracked insertions.
    fn inline(
        &mut self,
        node: Node,
        link: Option<&str>,
        paragraph: &mut Paragraph,
        items: &mut Vec<Item>,
    ) {
        for child in node.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "r" => self.run(child, link, paragraph, items),
                "hyperlink" => {
                    let target = attr(child, "id").and_then(|id| self.rels.get(id).cloned());
                    self.inline(child, target.as_deref(), paragraph, items);
                }
                "ins" | "smartTag" | "fldSimple" | "customXml" => {
                    self.inline(child, link, paragraph, items)
                }
                "sdt" => {
                    if let Some(content) = kid(child, "sdtContent") {
                        self.inline(content, link, paragraph, items);
                    }
                }
                _ => {}
            }
        }
    }

    fn run(
        &mut self,
        r: Node,
        link: Option<&str>,
        paragraph: &mut Paragraph,
        items: &mut Vec<Item>,
    ) {
        let props = kid(r, "rPr");
        let prop = |name| props.and_then(|n| kid(n, name));
        let value = |name| prop(name).and_then(|n| attr(n, "val"));
        let mut run = Run {
            text: String::new(),
            bold: on(prop("b")),
            italic: on(prop("i")),
            underline: on(prop("u")),
            strike: on(prop("strike")) || on(prop("dstrike")),
            color: value("color").and_then(hex),
            highlight: value("highlight")
                .and_then(highlight)
                .or_else(|| prop("shd").and_then(|n| attr(n, "fill")).and_then(hex)),
            size: value("sz")
                .and_then(|s| s.parse::<f32>().ok())
                .map(|s| s / 2.0),
            link: link.map(str::to_string),
        };
        for child in r.children().filter(Node::is_element) {
            match child.tag_name().name() {
                "t" => run.text += child.text().unwrap_or_default(),
                "tab" => run.text.push(' '),
                "br" | "cr" => run.text.push('\n'),
                "noBreakHyphen" => run.text.push('-'),
                "drawing" | "pict" => {
                    let pictures: Vec<Vec<u8>> = child
                        .descendants()
                        .filter_map(|n| match n.tag_name().name() {
                            "blip" => attr(n, "embed"),
                            "imagedata" => attr(n, "id"),
                            _ => None,
                        })
                        .map(|id| self.picture(id))
                        .collect();
                    for bytes in pictures {
                        push_run(&mut run, paragraph);
                        push_paragraph(paragraph, items);
                        items.push(Item::Image {
                            bytes,
                            caption: String::new(),
                        });
                    }
                }
                _ => {}
            }
        }
        push_run(&mut run, paragraph);
    }

    /// A picture's bytes; empty if it is missing, so it is left out and counted.
    fn picture(&mut self, id: &str) -> Vec<u8> {
        let Some(target) = self.rels.get(id) else {
            return Vec::new();
        };
        let path = match target.strip_prefix('/') {
            Some(path) => path.to_string(),
            None => format!("word/{target}"),
        };
        self.zip.file(&path).unwrap_or_default()
    }
}
