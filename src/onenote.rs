//! Import of OneNote notebooks (`.onepkg`, or a notebook folder OneNote keeps open on
//! disk) and sections (`.one`).
//!
//! Reading a file produces plain values ([`Entry`] and the types below it); converting
//! those values into a filebox does not depend on the OneNote parser, so it is tested
//! with hand-built values.

use std::collections::{BTreeSet, HashMap};
use std::io::{self, Read};

use onenote_parser::contents::{
    Content as OneContent, EmbeddedFile, Image, OutlineElement, OutlineItem, RichText,
};
use onenote_parser::page::{Page as OnePage, PageContent};
use onenote_parser::property::common::ColorRef;
use onenote_parser::property::rich_text::ParagraphAlignment;
use onenote_parser::section::{Section as OneSection, SectionEntry};
use onenote_parser::{FileSystem, Parser};
use typed_path::{TypedPath, TypedPathBuf};
use uuid::Uuid;

use crate::model::{Block, Filebox, Folder, Id, Name, Page, Section};
use crate::rich;
pub use crate::rich::{Item, List, Paragraph, Run};
use crate::store::Store;

/// File extensions this module imports.
pub const EXTENSIONS: [&str; 2] = ["onepkg", "one"];

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Group { name: String, entries: Vec<Entry> },
    Section { name: String, pages: Vec<NotePage> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct NotePage {
    pub title: String,
    pub containers: Vec<Container>,
}

/// Something placed on a page: a text container, or an image or file on its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Container {
    pub x: f32,
    pub y: f32,
    pub items: Vec<Item>,
}

// ---- Conversion ----

/// A converted filebox and the bytes of its attachments.
pub struct Converted {
    pub filebox: Filebox,
    pub attachments: Vec<(Id, Vec<u8>)>,
}

fn name(text: &str, fallback: &str) -> Name {
    Name::new(text)
        .or_else(|_| Name::new(fallback))
        .expect("fallback names are not empty")
}

/// Builds a filebox named `notebook`. Sections outside any group become folders of one
/// section named after the notebook; each group becomes a section of its own.
pub fn convert(notebook: &str, entries: Vec<Entry>) -> Converted {
    let mut converted = Converted {
        filebox: Filebox::new(name(notebook, "OneNote")),
        attachments: Vec::new(),
    };
    let mut loose = Section::new(name(notebook, "OneNote"));
    for entry in entries {
        match entry {
            Entry::Section { name, pages } => loose.folders.push(converted.folder(&name, pages)),
            Entry::Group { name, entries } => converted.add_group(name, entries),
        }
    }
    if !loose.folders.is_empty() {
        converted.filebox.sections.insert(0, loose);
    }
    converted
}

impl Converted {
    /// Adds a section for the group at `path`, then one for each group nested in it.
    fn add_group(&mut self, path: String, entries: Vec<Entry>) {
        let mut section = Section::new(name(&path, "Section group"));
        let mut groups = Vec::new();
        for entry in entries {
            match entry {
                Entry::Section { name, pages } => section.folders.push(self.folder(&name, pages)),
                Entry::Group { name, entries } => {
                    groups.push((format!("{path} / {name}"), entries))
                }
            }
        }
        self.filebox.sections.push(section);
        for (path, entries) in groups {
            self.add_group(path, entries);
        }
    }

    fn folder(&mut self, folder_name: &str, pages: Vec<NotePage>) -> Folder {
        let mut folder = Folder::new(name(folder_name, "Section"));
        for note in pages {
            let mut page = Page::new(name(&note.title, "Untitled page"));
            page.blocks = self.blocks(note.containers);
            folder.pages.push(page);
        }
        folder
    }

    fn attach(&mut self, bytes: Vec<u8>) -> Id {
        let id = Uuid::new_v4();
        self.attachments.push((id, bytes));
        id
    }

    /// Containers in reading order, top to bottom then left to right.
    fn blocks(&mut self, mut containers: Vec<Container>) -> Vec<Block> {
        containers.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        let mut attach = |bytes| self.attach(bytes);
        containers
            .into_iter()
            .flat_map(|c| rich::blocks(c.items, &mut attach))
            .collect()
    }
}

/// Stores a converted filebox and its attachments, as a new filebox.
pub async fn save(store: &impl Store, converted: Converted) -> io::Result<Filebox> {
    let Converted {
        filebox,
        attachments,
    } = converted;
    for (id, bytes) in attachments {
        store.put_attachment(filebox.id, id, &bytes).await?;
    }
    store.save(&filebox).await?;
    Ok(filebox)
}

/// A notebook read from OneNote files.
pub struct Notebook {
    pub name: String,
    pub entries: Vec<Entry>,
    /// Sections the parser could not read; they are left out of `entries`.
    pub skipped: usize,
}

/// Stores a notebook as a new filebox.
pub async fn import(store: &impl Store, notebook: Notebook) -> io::Result<Filebox> {
    save(store, convert(&notebook.name, notebook.entries)).await
}

// ---- Reading OneNote files ----

/// Files by path; paths use `/`.
type Files = HashMap<TypedPathBuf, Vec<u8>>;

/// Serves files held in memory to the parser.
#[derive(Clone, Copy)]
struct MemoryFs<'a>(&'a Files);

fn read_only() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "OneNote files are read-only")
}

impl FileSystem for MemoryFs<'_> {
    fn is_directory(&self, path: TypedPath) -> io::Result<bool> {
        Ok(self
            .0
            .keys()
            .any(|f| f.to_path() != path && f.starts_with(path.as_bytes())))
    }

    fn read_dir(&self, path: TypedPath) -> io::Result<Vec<TypedPathBuf>> {
        let mut children = BTreeSet::new();
        for file in self.0.keys() {
            if let Ok(rest) = file.strip_prefix(path.as_bytes())
                && let Some(first) = rest.components().next()
            {
                children.insert(path.join(first.as_bytes()));
            }
        }
        Ok(children.into_iter().collect())
    }

    fn read_file(&self, path: TypedPath) -> io::Result<Vec<u8>> {
        self.0.get(&path.to_path_buf()).cloned().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} not found", path.to_string_lossy()),
            )
        })
    }

    fn write_file(&self, _: TypedPath, _: &[u8]) -> io::Result<()> {
        Err(read_only())
    }

    fn stream_to_file(&self, _: TypedPath, _: &mut dyn Read) -> io::Result<()> {
        Err(read_only())
    }

    fn make_dir(&self, _: TypedPath) -> io::Result<()> {
        Err(read_only())
    }

    fn canonicalize(&self, path: TypedPath) -> io::Result<TypedPathBuf> {
        Ok(path.to_path_buf())
    }

    fn exists(&self, path: TypedPath) -> io::Result<bool> {
        Ok(self.0.contains_key(&path.to_path_buf()) || self.is_directory(path)?)
    }
}

fn unreadable(e: onenote_parser::errors::Error) -> io::Error {
    io::Error::other(format!("not a readable OneNote file: {e}"))
}

fn notebook(name: &str, entries: &[SectionEntry], skipped: usize) -> io::Result<Notebook> {
    Ok(Notebook {
        name: name.into(),
        entries: entries.iter().map(entry).collect::<io::Result<_>>()?,
        skipped,
    })
}

/// Reads a `.onepkg` notebook or a `.one` section, named after the file.
pub fn read(bytes: &[u8], file_name: &str) -> io::Result<Notebook> {
    let (stem, extension) = file_name
        .rsplit_once('.')
        .map_or((file_name, String::new()), |(s, e)| {
            (s, e.to_ascii_lowercase())
        });
    let path = TypedPathBuf::from_unix(file_name);
    let files = Files::from([(path.clone(), bytes.to_vec())]);
    let parser = Parser::new_with_fs(MemoryFs(&files));
    let (entries, skipped) = match extension.as_str() {
        "onepkg" => parser
            .parse_package(path.to_path())
            .map(|n| (n.entries().to_vec(), n.report().warnings().len())),
        "one" => parser
            .parse_section_buffer(bytes, path.to_path())
            .map(|s| (vec![SectionEntry::Section(s)], 0)),
        _ => return Err(io::Error::other("not a OneNote file")),
    }
    .map_err(unreadable)?;
    notebook(stem, &entries, skipped)
}

/// The notebook's table of contents (the `.onetoc2` nearest the top; section groups
/// have their own further down) and the name of the folder holding it.
fn table_of_contents(files: &Files) -> io::Result<(&TypedPathBuf, String)> {
    let toc = files
        .keys()
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(b"onetoc2"))
        })
        .min_by_key(|p| p.components().count())
        .ok_or_else(|| {
            io::Error::other("the folder has no OneNote table of contents (.onetoc2)")
        })?;
    let folder = toc.parent();
    let name = folder
        .as_ref()
        .and_then(|p| p.file_name())
        .map_or("OneNote".into(), |n| {
            String::from_utf8_lossy(n).into_owned()
        });
    Ok((toc, name))
}

/// Reads a notebook folder that OneNote keeps open on disk, named after the folder.
/// `files` holds every file in it, with paths that start with the folder's name, such
/// as `Notes/Open Notebook.onetoc2`.
pub fn read_folder(files: Vec<(String, Vec<u8>)>) -> io::Result<Notebook> {
    let files: Files = files
        .into_iter()
        .map(|(path, bytes)| (TypedPathBuf::from_unix(path.replace('\\', "/")), bytes))
        .collect();
    let (toc, name) = table_of_contents(&files)?;
    let parsed = Parser::new_with_fs(MemoryFs(&files))
        .parse_notebook(toc.to_path())
        .map_err(unreadable)?;
    notebook(&name, parsed.entries(), parsed.report().warnings().len())
}

/// Desktop: every file under `dir`, with paths that start with the folder's name.
#[cfg(not(target_arch = "wasm32"))]
pub fn folder_files(dir: &std::path::Path) -> io::Result<Vec<(String, Vec<u8>)>> {
    let base = dir.parent().unwrap_or(dir);
    let mut files = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let relative: Vec<String> = path
                .strip_prefix(base)
                .expect("files are under the folder")
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            files.push((relative.join("/"), std::fs::read(&path)?));
        }
    }
    Ok(files)
}

fn entry(entry: &SectionEntry) -> io::Result<Entry> {
    Ok(match entry {
        SectionEntry::Section(s) => section(s)?,
        SectionEntry::SectionGroup(g) => Entry::Group {
            name: g.display_name().into(),
            entries: g
                .entries()
                .iter()
                .map(self::entry)
                .collect::<io::Result<_>>()?,
        },
    })
}

fn section(section: &OneSection) -> io::Result<Entry> {
    Ok(Entry::Section {
        name: section.display_name().into(),
        pages: section
            .page_series()
            .iter()
            .flat_map(|s| s.pages())
            .map(page)
            .collect::<io::Result<_>>()?,
    })
}

fn page(page: &OnePage) -> io::Result<NotePage> {
    let mut containers = Vec::new();
    for content in page.contents() {
        let mut items = Vec::new();
        let (x, y) = match content {
            PageContent::Outline(o) => {
                outline(o.items(), 0, &mut items)?;
                (o.offset_horizontal(), o.offset_vertical())
            }
            PageContent::Image(i) => {
                items.extend(image(i)?);
                (i.offset_horizontal(), i.offset_vertical())
            }
            PageContent::EmbeddedFile(f) => {
                items.push(file(f)?);
                (f.offset_horizontal(), f.offset_vertical())
            }
            _ => continue,
        };
        containers.push(Container {
            x: x.unwrap_or(0.0),
            y: y.unwrap_or(0.0),
            items,
        });
    }
    Ok(NotePage {
        title: page.title_text().unwrap_or_default().into(),
        containers,
    })
}

fn outline(items: &[OutlineItem], level: u8, out: &mut Vec<Item>) -> io::Result<()> {
    for item in items {
        match item {
            OutlineItem::Element(e) => {
                element(e, level, out)?;
                outline(e.children(), level + e.child_level(), out)?;
            }
            OutlineItem::Group(g) => outline(g.outlines(), level + g.child_level(), out)?,
        }
    }
    Ok(())
}

/// OneNote marks numbered lists with this character in the list format.
const NUMBERED: char = '\u{fffd}';

fn element(element: &OutlineElement, level: u8, out: &mut Vec<Item>) -> io::Result<()> {
    let list = element.list_contents().first().map(|l| {
        if l.list_format().first() == Some(&NUMBERED) {
            List::Numbers
        } else {
            List::Bullets
        }
    });
    for content in element.contents() {
        match content {
            OneContent::RichText(t) => out.push(Item::Paragraph(Paragraph {
                list,
                level,
                ..paragraph(t)
            })),
            OneContent::Table(t) => out.push(Item::Table(
                t.contents()
                    .iter()
                    .map(|row| {
                        row.contents()
                            .iter()
                            .map(|cell| {
                                cell.contents()
                                    .iter()
                                    .flat_map(|e| e.contents())
                                    .filter_map(|c| c.rich_text())
                                    .map(paragraph)
                                    .collect()
                            })
                            .collect()
                    })
                    .collect(),
            )),
            OneContent::Image(i) => out.extend(image(i)?),
            OneContent::EmbeddedFile(f) => out.push(file(f)?),
            _ => {}
        }
    }
    Ok(())
}

fn color(color: Option<ColorRef>) -> Option<[u8; 3]> {
    match color? {
        ColorRef::Manual { r, g, b } => Some([r, g, b]),
        ColorRef::Auto => None,
    }
}

fn paragraph(text: &RichText) -> Paragraph {
    let units: Vec<u16> = text.text().encode_utf16().collect();
    let mut bounds: Vec<usize> = text
        .text_run_indices()
        .iter()
        .map(|&i| (i as usize).min(units.len()))
        .collect();
    bounds.push(units.len());
    let links = text.hyperlinks();
    let mut runs = Vec::new();
    let mut start = 0;
    for (i, end) in bounds.into_iter().enumerate() {
        let (from, to) = (start, end.max(start));
        start = to;
        let style = text.text_run_formatting().get(i);
        // Hidden runs hold link targets, not visible text.
        if style.is_some_and(|s| s.hidden()) {
            continue;
        }
        let link = links
            .iter()
            .find(|l| from >= l.start() as usize && to <= l.end() as usize)
            .map(|l| l.target().to_string());
        let text = String::from_utf16_lossy(&units[from..to]);
        runs.push(match style {
            Some(s) => Run {
                text,
                bold: s.bold(),
                italic: s.italic(),
                underline: s.underline(),
                strike: s.strikethrough(),
                color: color(s.font_color()),
                highlight: color(s.highlight()),
                size: s
                    .font_size()
                    .map(|half_points| f32::from(half_points) / 2.0),
                link,
            },
            None => Run {
                text,
                link,
                ..Run::default()
            },
        });
    }
    let heading = text
        .paragraph_style()
        .style_id()
        .and_then(|id| id.strip_prefix('h')?.parse().ok())
        .filter(|n| (1..=6).contains(n));
    Paragraph {
        runs,
        heading,
        align: match text.paragraph_alignment() {
            ParagraphAlignment::Center => Some("center"),
            ParagraphAlignment::Right => Some("right"),
            _ => None,
        },
        list: None,
        level: 0,
    }
}

fn image(image: &Image) -> io::Result<Option<Item>> {
    let Some(mut reader) = image.read() else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    Ok(Some(Item::Image {
        bytes,
        caption: image.alt_text().unwrap_or_default().into(),
    }))
}

fn file(file: &EmbeddedFile) -> io::Result<Item> {
    let mut bytes = Vec::new();
    file.read().read_to_end(&mut bytes)?;
    Ok(Item::File {
        bytes,
        name: file.filename().into(),
    })
}

#[cfg(test)]
mod tests;
