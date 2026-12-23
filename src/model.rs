//! Fileboxes data model: a filebox holds sections, which hold folders, which hold pages.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::sanitize::{escape, sanitize};

pub type Id = Uuid;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    EmptyName,
    NotFound,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Error::EmptyName => "name cannot be empty",
            Error::NotFound => "item not found",
        })
    }
}

/// A non-empty, trimmed name or title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Name(String);

impl Name {
    pub fn new(name: &str) -> Result<Self, Error> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::EmptyName);
        }
        Ok(Self(name.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for Name {
    type Error = Error;

    fn try_from(name: String) -> Result<Self, Error> {
        Self::new(&name)
    }
}

impl From<Name> for String {
    fn from(name: Name) -> Self {
        name.0
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Filebox {
    pub id: Id,
    pub name: Name,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub id: Id,
    pub name: Name,
    pub folders: Vec<Folder>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub id: Id,
    pub name: Name,
    pub pages: Vec<Page>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub id: Id,
    pub title: Name,
    /// Stored as Markdown in `pages/<id>.md`, not in `filebox.json`. Older files still
    /// have blocks here, so they are read when present.
    #[serde(default, skip_serializing)]
    pub blocks: Vec<Block>,
}

/// The id only tells blocks apart on screen. It is not stored, so loading gives new ids.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Block {
    pub id: Id,
    pub half_width: bool,
    pub content: Content,
}

/// Blocks are equal when they hold the same thing, whatever their ids.
impl PartialEq for Block {
    fn eq(&self, other: &Self) -> bool {
        self.half_width == other.half_width && self.content == other.content
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Content {
    Text { html: String },
    Table(Table),
    Image { attachment: Id, caption: String },
    File { attachment: Id, file_name: String },
    Code { text: String },
}

/// A section, folder, or page inside a filebox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Section(Id),
    Folder(Id),
    Page(Id),
}

/// A grid of rich-text cells, each holding sanitized HTML. Every row has the same
/// length, and there is always at least one row and one column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "StoredTable")]
pub struct Table {
    pub cells: Vec<Vec<String>>,
}

/// A table as saved. Files from before cells held formatting have plain-text `rows`.
#[derive(Deserialize)]
struct StoredTable {
    #[serde(default)]
    cells: Vec<Vec<String>>,
    #[serde(default)]
    rows: Vec<Vec<String>>,
}

impl From<StoredTable> for Table {
    fn from(stored: StoredTable) -> Self {
        if !stored.cells.is_empty() {
            return Self {
                cells: stored.cells,
            };
        }
        Self {
            cells: stored
                .rows
                .iter()
                .map(|row| row.iter().map(|text| escape(text)).collect())
                .collect(),
        }
    }
}

impl Default for Table {
    fn default() -> Self {
        Self {
            cells: vec![vec![String::new(); 2]; 2],
        }
    }
}

impl Table {
    pub fn columns(&self) -> usize {
        self.cells[0].len()
    }

    /// Sets a cell's HTML, sanitized like text blocks.
    pub fn set(&mut self, row: usize, column: usize, html: &str) {
        self.cells[row][column] = sanitize(html);
    }

    pub fn add_row(&mut self) {
        self.cells.push(vec![String::new(); self.columns()]);
    }

    pub fn add_column(&mut self) {
        for row in &mut self.cells {
            row.push(String::new());
        }
    }

    /// Removes the last row, unless it is the only one.
    pub fn remove_row(&mut self) {
        if self.cells.len() > 1 {
            self.cells.pop();
        }
    }

    /// Removes the last column, unless it is the only one.
    pub fn remove_column(&mut self) {
        if self.columns() > 1 {
            for row in &mut self.cells {
                row.pop();
            }
        }
    }
}

impl Filebox {
    pub fn new(name: Name) -> Self {
        Self {
            id: Uuid::new_v4(),
            name,
            sections: Vec::new(),
        }
    }

    /// Ids of every attachment referenced by an image or file block.
    pub fn attachments(&self) -> HashSet<Id> {
        attachments(self.pages())
    }

    pub fn pages(&self) -> impl Iterator<Item = &Page> {
        self.sections
            .iter()
            .flat_map(|s| &s.folders)
            .flat_map(|f| &f.pages)
    }

    pub fn pages_mut(&mut self) -> impl Iterator<Item = &mut Page> {
        self.folders_mut().flat_map(|f| &mut f.pages)
    }

    pub fn name_of(&self, item: Item) -> Option<&Name> {
        let folders = || self.sections.iter().flat_map(|s| &s.folders);
        match item {
            Item::Section(id) => self.sections.iter().find(|s| s.id == id).map(|s| &s.name),
            Item::Folder(id) => folders().find(|f| f.id == id).map(|f| &f.name),
            Item::Page(id) => folders()
                .flat_map(|f| &f.pages)
                .find(|p| p.id == id)
                .map(|p| &p.title),
        }
    }

    pub fn rename(&mut self, item: Item, name: Name) -> Result<(), Error> {
        match item {
            Item::Section(id) => find_mut(&mut self.sections, id)?.name = name,
            Item::Folder(id) => self.folder_mut(id)?.name = name,
            Item::Page(id) => self.page_mut(id)?.title = name,
        }
        Ok(())
    }

    /// Deletes an item and everything inside it.
    pub fn delete(&mut self, item: Item) -> Result<(), Error> {
        match item {
            Item::Section(id) => remove(&mut self.sections, id).map(drop),
            Item::Folder(id) => self
                .sections
                .iter_mut()
                .find_map(|s| remove(&mut s.folders, id).ok())
                .map(drop)
                .ok_or(Error::NotFound),
            Item::Page(id) => self
                .folders_mut()
                .find_map(|f| remove(&mut f.pages, id).ok())
                .map(drop)
                .ok_or(Error::NotFound),
        }
    }

    /// Whether [`Filebox::move_item`] would move the item.
    pub fn can_move(&self, item: Item, by: isize) -> bool {
        match item {
            Item::Section(id) => moved_to(&self.sections, id, by).is_some(),
            Item::Folder(id) => self
                .sections
                .iter()
                .any(|s| moved_to(&s.folders, id, by).is_some()),
            Item::Page(id) => self
                .sections
                .iter()
                .flat_map(|s| &s.folders)
                .any(|f| moved_to(&f.pages, id, by).is_some()),
        }
    }

    /// Moves an item by `by` places within its list. Returns whether it moved.
    pub fn move_item(&mut self, item: Item, by: isize) -> bool {
        match item {
            Item::Section(id) => move_by(&mut self.sections, id, by),
            Item::Folder(id) => self
                .sections
                .iter_mut()
                .any(|s| move_by(&mut s.folders, id, by)),
            Item::Page(id) => self.folders_mut().any(|f| move_by(&mut f.pages, id, by)),
        }
    }

    fn folders_mut(&mut self) -> impl Iterator<Item = &mut Folder> {
        self.sections.iter_mut().flat_map(|s| &mut s.folders)
    }

    pub fn page_mut(&mut self, id: Id) -> Result<&mut Page, Error> {
        self.folders_mut()
            .find_map(|f| find_mut(&mut f.pages, id).ok())
            .ok_or(Error::NotFound)
    }

    pub fn folder_mut(&mut self, id: Id) -> Result<&mut Folder, Error> {
        self.folders_mut()
            .find(|f| f.id == id)
            .ok_or(Error::NotFound)
    }
}

/// Ids of every attachment the pages reference.
pub fn attachments<'a>(pages: impl Iterator<Item = &'a Page>) -> HashSet<Id> {
    pages
        .flat_map(|p| &p.blocks)
        .filter_map(|b| match b.content {
            Content::Image { attachment, .. } | Content::File { attachment, .. } => {
                Some(attachment)
            }
            _ => None,
        })
        .collect()
}

impl Section {
    pub fn new(name: Name) -> Self {
        Self {
            id: Uuid::new_v4(),
            name,
            folders: Vec::new(),
        }
    }

    /// A copy with new ids, so both can be in one filebox.
    pub fn duplicate(&self) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: self.name.clone(),
            folders: self.folders.iter().map(Folder::duplicate).collect(),
        }
    }
}

impl Folder {
    pub fn new(name: Name) -> Self {
        Self {
            id: Uuid::new_v4(),
            name,
            pages: Vec::new(),
        }
    }

    /// A copy with new ids, so both can be in one filebox.
    pub fn duplicate(&self) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: self.name.clone(),
            pages: self.pages.iter().map(Page::duplicate).collect(),
        }
    }
}

impl Page {
    pub fn new(title: Name) -> Self {
        Self {
            id: Uuid::new_v4(),
            title,
            blocks: Vec::new(),
        }
    }

    /// A copy with new ids, so both can be in one filebox. Attachments are shared: they
    /// never change, and stay until nothing uses them.
    pub fn duplicate(&self) -> Self {
        let blocks = self.blocks.iter().map(|b| Block {
            id: Uuid::new_v4(),
            ..b.clone()
        });
        Self {
            id: Uuid::new_v4(),
            title: self.title.clone(),
            blocks: blocks.collect(),
        }
    }
}

impl Block {
    pub fn new(content: Content) -> Self {
        Self {
            id: Uuid::new_v4(),
            half_width: false,
            content,
        }
    }
}

pub trait HasId {
    fn id(&self) -> Id;
}

macro_rules! has_id {
    ($($t:ty),*) => {
        $(impl HasId for $t {
            fn id(&self) -> Id {
                self.id
            }
        })*
    };
}

has_id!(Section, Folder, Page, Block);

pub fn find_mut<T: HasId>(items: &mut [T], id: Id) -> Result<&mut T, Error> {
    items
        .iter_mut()
        .find(|i| i.id() == id)
        .ok_or(Error::NotFound)
}

/// Removes and returns an item; for sections and folders this drops everything inside.
pub fn remove<T: HasId>(items: &mut Vec<T>, id: Id) -> Result<T, Error> {
    let index = items
        .iter()
        .position(|i| i.id() == id)
        .ok_or(Error::NotFound)?;
    Ok(items.remove(index))
}

/// Where moving an item by `by` places goes, as (from, to), if it stays in the list.
fn moved_to<T: HasId>(items: &[T], id: Id, by: isize) -> Option<(usize, usize)> {
    let from = items.iter().position(|i| i.id() == id)?;
    let to = from.checked_add_signed(by).filter(|&to| to < items.len())?;
    Some((from, to))
}

/// Moves an item by `by` places, swapping it with its neighbor. Returns whether it moved;
/// a missing item or a move past either end changes nothing.
pub fn move_by<T: HasId>(items: &mut [T], id: Id, by: isize) -> bool {
    moved_to(items, id, by)
        .map(|(from, to)| items.swap(from, to))
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(s: &str) -> Name {
        Name::new(s).unwrap()
    }

    /// Two sections, each with two folders, each with two pages.
    fn sample() -> Filebox {
        let mut fb = Filebox::new(name("Box"));
        for s in ["S1", "S2"] {
            let mut section = Section::new(name(s));
            for f in ["F1", "F2"] {
                let mut folder = Folder::new(name(&format!("{s}{f}")));
                for p in ["P1", "P2"] {
                    folder.pages.push(Page::new(name(&format!("{s}{f}{p}"))));
                }
                section.folders.push(folder);
            }
            fb.sections.push(section);
        }
        fb
    }

    fn page_titles(folder: &Folder) -> Vec<&str> {
        folder.pages.iter().map(|p| p.title.as_str()).collect()
    }

    #[test]
    fn empty_names_are_rejected() {
        assert_eq!(Name::new(""), Err(Error::EmptyName));
        assert_eq!(Name::new("  \t"), Err(Error::EmptyName));
        assert_eq!(Name::new("  Notes ").unwrap().as_str(), "Notes");
    }

    #[test]
    fn empty_name_is_rejected_when_loading_json() {
        let json = r#"{"id":"00000000-0000-0000-0000-000000000000","name":" ","sections":[]}"#;
        assert!(serde_json::from_str::<Filebox>(json).is_err());
    }

    #[test]
    fn rename_changes_only_target() {
        let mut fb = sample();
        let expected_other = fb.sections[1].clone();
        let id = fb.sections[0].folders[1].id;
        find_mut(&mut fb.sections[0].folders, id).unwrap().name = name("Renamed");
        assert_eq!(fb.sections[0].folders[0].name.as_str(), "S1F1");
        assert_eq!(fb.sections[0].folders[1].name.as_str(), "Renamed");
        assert_eq!(fb.sections[1], expected_other);
    }

    #[test]
    fn remove_page_keeps_siblings_in_order() {
        let mut fb = sample();
        let folder = &mut fb.sections[0].folders[0];
        folder.pages.push(Page::new(name("S1F1P3")));
        let id = folder.pages[1].id;
        let removed = remove(&mut folder.pages, id).unwrap();
        assert_eq!(removed.title.as_str(), "S1F1P2");
        assert_eq!(page_titles(folder), ["S1F1P1", "S1F1P3"]);
    }

    #[test]
    fn remove_section_drops_its_contents_only() {
        let mut fb = sample();
        let kept = fb.sections[1].clone();
        let id = fb.sections[0].id;
        remove(&mut fb.sections, id).unwrap();
        assert_eq!(fb.sections, [kept]);
    }

    #[test]
    fn missing_ids_are_not_found() {
        let mut fb = sample();
        let before = fb.clone();
        let missing = Uuid::new_v4();
        assert_eq!(remove(&mut fb.sections, missing), Err(Error::NotFound));
        assert!(!move_by(&mut fb.sections, missing, 1));
        assert_eq!(find_mut(&mut fb.sections, missing), Err(Error::NotFound));
        assert_eq!(fb, before);
    }

    fn names(fb: &Filebox) -> Vec<String> {
        let mut names = Vec::new();
        for s in &fb.sections {
            names.push(s.name.to_string());
            for f in &s.folders {
                names.push(f.name.to_string());
                names.extend(f.pages.iter().map(|p| p.title.to_string()));
            }
        }
        names
    }

    #[test]
    fn items_move_both_ways_with_their_contents() {
        let mut fb = sample();
        let section = fb.sections[0].clone();
        let folder = fb.sections[1].folders[1].clone();
        let page = fb.sections[1].folders[0].pages[0].clone();
        let before = names(&fb);

        assert!(fb.move_item(Item::Section(section.id), 1));
        assert_eq!(fb.sections[1], section);
        assert_eq!(fb.sections[0].name.as_str(), "S2");

        assert!(fb.move_item(Item::Folder(folder.id), -1));
        assert_eq!(fb.sections[0].folders[0], folder);

        assert!(fb.move_item(Item::Page(page.id), 1));
        assert_eq!(fb.sections[0].folders[1].pages[1], page);

        for (item, by) in [
            (Item::Page(page.id), -1),
            (Item::Folder(folder.id), 1),
            (Item::Section(section.id), -1),
        ] {
            assert!(fb.move_item(item, by));
        }
        assert_eq!(names(&fb), before);
    }

    #[test]
    fn moves_past_either_end_change_nothing() {
        let mut fb = sample();
        let before = fb.clone();
        let folders = &fb.sections[0].folders;
        for (item, by) in [
            (Item::Section(fb.sections[0].id), -1),
            (Item::Section(fb.sections[1].id), 1),
            (Item::Folder(folders[0].id), -1),
            (Item::Folder(folders[1].id), 1),
            (Item::Page(folders[0].pages[0].id), -1),
            (Item::Page(folders[0].pages[1].id), 1),
            (Item::Page(Uuid::new_v4()), 1),
        ] {
            assert!(!fb.can_move(item, by), "{item:?} {by}");
            assert!(!fb.clone().move_item(item, by), "{item:?} {by}");
        }
        assert!(fb.can_move(Item::Page(folders[0].pages[0].id), 1));
        assert!(fb.can_move(Item::Section(fb.sections[1].id), -1));
        assert!(!fb.move_item(Item::Section(Uuid::new_v4()), 1));
        assert_eq!(fb, before);
    }

    #[test]
    fn ids_are_unique() {
        let fb = sample();
        let mut ids = HashSet::from([fb.id]);
        for s in &fb.sections {
            assert!(ids.insert(s.id));
            for f in &s.folders {
                assert!(ids.insert(f.id));
                for p in &f.pages {
                    assert!(ids.insert(p.id));
                }
            }
        }
        assert_eq!(ids.len(), 1 + 2 + 4 + 8);
    }

    #[test]
    fn json_keeps_structure_and_reads_old_blocks() {
        let mut fb = sample();
        let mut half = Block::new(Content::Code {
            text: "fn main() {\n    println!(\"hi\");\n}".into(),
        });
        half.half_width = true;
        fb.sections[0].folders[0].pages[0].blocks = vec![
            Block::new(Content::Text {
                html: "<p><b>Bold</b> and <i>italic</i></p>".into(),
            }),
            Block::new(Content::Table(Table {
                cells: vec![
                    vec!["<b>a</b>".into(), "b".into()],
                    vec!["c".into(), "d".into()],
                ],
            })),
            Block::new(Content::Image {
                attachment: Uuid::new_v4(),
                caption: "A picture".into(),
            }),
            Block::new(Content::File {
                attachment: Uuid::new_v4(),
                file_name: "report.pdf".into(),
            }),
            half,
        ];
        // Blocks are stored as Markdown, so JSON keeps only the structure...
        let json = serde_json::to_string(&fb).unwrap();
        assert!(!json.contains("blocks"));
        let mut structure = fb.clone();
        structure.pages_mut().for_each(|p| p.blocks.clear());
        assert_eq!(serde_json::from_str::<Filebox>(&json).unwrap(), structure);

        // ...but older files with blocks in the JSON still load them.
        let mut old = serde_json::to_value(&fb).unwrap();
        let blocks = serde_json::to_value(&fb.sections[0].folders[0].pages[0].blocks).unwrap();
        old["sections"][0]["folders"][0]["pages"][0]["blocks"] = blocks;
        assert_eq!(serde_json::from_value::<Filebox>(old).unwrap(), fb);
    }

    #[test]
    fn rename_item_at_every_level() {
        let mut fb = sample();
        let before = fb.clone();
        let section = Item::Section(fb.sections[1].id);
        let folder = Item::Folder(fb.sections[1].folders[0].id);
        let page = Item::Page(fb.sections[1].folders[0].pages[1].id);
        for item in [section, folder, page] {
            fb.rename(item, name("New")).unwrap();
            assert_eq!(fb.name_of(item).unwrap().as_str(), "New");
        }
        assert_eq!(fb.sections[0], before.sections[0]);
        assert_eq!(fb.sections[1].folders[1], before.sections[1].folders[1]);
        assert_eq!(
            fb.sections[1].folders[0].pages[0],
            before.sections[1].folders[0].pages[0]
        );
    }

    #[test]
    fn delete_item_at_every_level() {
        let mut fb = sample();
        let page = fb.sections[1].folders[1].pages[0].id;
        let folder = fb.sections[1].folders[0].id;
        let section = fb.sections[0].id;
        fb.delete(Item::Page(page)).unwrap();
        assert_eq!(page_titles(&fb.sections[1].folders[1]), ["S2F2P2"]);
        fb.delete(Item::Folder(folder)).unwrap();
        assert_eq!(fb.sections[1].folders.len(), 1);
        fb.delete(Item::Section(section)).unwrap();
        assert_eq!(fb.sections.len(), 1);
        assert_eq!(fb.sections[0].name.as_str(), "S2");
    }

    #[test]
    fn missing_items_are_not_found() {
        let mut fb = sample();
        let before = fb.clone();
        let id = Uuid::new_v4();
        for item in [Item::Section(id), Item::Folder(id), Item::Page(id)] {
            assert_eq!(fb.name_of(item), None);
            assert_eq!(fb.rename(item, name("x")), Err(Error::NotFound));
            assert_eq!(fb.delete(item), Err(Error::NotFound));
        }
        assert_eq!(fb, before);
    }

    fn assert_rectangular(table: &Table, rows: usize, columns: usize) {
        assert_eq!(table.cells.len(), rows);
        assert!(table.cells.iter().all(|r| r.len() == columns));
    }

    #[test]
    fn table_edits_keep_grid_rectangular() {
        let mut table = Table::default();
        assert_rectangular(&table, 2, 2);
        table.add_row();
        assert_rectangular(&table, 3, 2);
        table.add_column();
        table.add_column();
        assert_rectangular(&table, 3, 4);
        table.remove_row();
        table.remove_column();
        assert_rectangular(&table, 2, 3);
    }

    #[test]
    fn table_keeps_at_least_one_cell_and_existing_text() {
        let mut table = Table::default();
        table.set(0, 0, "kept");
        for _ in 0..3 {
            table.remove_row();
            table.remove_column();
        }
        assert_rectangular(&table, 1, 1);
        table.add_row();
        table.add_column();
        assert_rectangular(&table, 2, 2);
        assert_eq!(table.cells[0][0], "kept");
    }

    #[test]
    fn page_mut_finds_pages_in_any_section() {
        let mut fb = sample();
        let id = fb.sections[1].folders[1].pages[1].id;
        assert_eq!(fb.page_mut(id).unwrap().title.as_str(), "S2F2P2");
        assert_eq!(fb.page_mut(Uuid::new_v4()), Err(Error::NotFound));
    }

    #[test]
    fn table_json_shape_is_flat() {
        let block = Content::Table(Table::default());
        assert_eq!(
            serde_json::to_string(&block).unwrap(),
            r#"{"type":"table","cells":[["",""],["",""]]}"#
        );
    }

    #[test]
    fn table_set_sanitizes_cell_html() {
        let mut table = Table::default();
        table.set(1, 1, "<i>ok</i><script>alert(1)</script>");
        assert_eq!(table.cells[1][1], "<i>ok</i>");
    }

    #[test]
    fn old_plain_text_table_cells_load_escaped() {
        let json = r#"{"type":"table","rows":[["a < b & c","<b>not bold</b>"]]}"#;
        let Content::Table(table) = serde_json::from_str(json).unwrap() else {
            panic!("not a table");
        };
        assert_eq!(
            table.cells,
            [["a &lt; b &amp; c", "&lt;b&gt;not bold&lt;/b&gt;"]]
        );
    }

    #[test]
    fn attachments_collects_image_and_file_blocks_on_every_page() {
        let mut fb = sample();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        fb.sections[0].folders[0].pages[0].blocks = vec![
            Block::new(Content::Image {
                attachment: a,
                caption: String::new(),
            }),
            Block::new(Content::Code {
                text: String::new(),
            }),
        ];
        fb.sections[1].folders[1].pages[1].blocks = vec![Block::new(Content::File {
            attachment: b,
            file_name: "x.txt".into(),
        })];
        assert_eq!(fb.attachments(), HashSet::from([a, b]));
    }
}
