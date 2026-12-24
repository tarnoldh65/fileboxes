//! App state shared by all components, and the actions that change it.

use std::collections::{HashMap, HashSet};
use std::io;
use std::rc::Rc;
use std::time::Duration;

use dioxus::html::FileData;
use dioxus::prelude::*;
use futures_timer::Delay;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::display::Mode;
use crate::copy::{self, Place};
use crate::documents;
use crate::history::History;
use crate::model::{
    Block, Content, Filebox, Folder, Id, Item, Name, Page, Section, find_mut, move_by, remove,
};
use crate::onenote;
use crate::paste::{self, Piece};
use crate::search::{self, Hit};
use crate::store::{Store, Summary};

#[cfg(not(target_arch = "wasm32"))]
pub type AppStore = crate::store::fs::FsStore;
#[cfg(target_arch = "wasm32")]
pub type AppStore = crate::store::opfs::OpfsStore;

#[cfg(not(target_arch = "wasm32"))]
pub fn open_store() -> AppStore {
    use crate::store::fs::{Config, FsStore};
    let root = Config::load(&Config::default_path()).root;
    FsStore::open(&root).unwrap_or_else(|e| panic!("cannot open {}: {e}", root.display()))
}

#[cfg(target_arch = "wasm32")]
pub fn open_store() -> AppStore {
    crate::store::opfs::OpfsStore::new("fileboxes")
}

/// The names new items start with, until the user names them.
pub const NEW_FILEBOX: &str = "New filebox";
pub const NEW_SECTION: &str = "New section";
pub const NEW_FOLDER: &str = "New folder";
pub const NEW_PAGE: &str = "New page";

/// What a rename, menu, or delete applies to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    Filebox,
    Item(Item),
}

/// The selected section, folder, and page of one filebox. Ids may be stale; see [`resolve`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Selection {
    pub section: Option<Id>,
    pub folder: Option<Id>,
    pub page: Option<Id>,
}

/// The selected items that exist, falling back to the first item at each level.
pub fn resolve<'a>(
    fb: &'a Filebox,
    sel: &Selection,
) -> (Option<&'a Section>, Option<&'a Folder>, Option<&'a Page>) {
    fn pick<T>(items: &[T], id: Option<Id>, id_of: impl Fn(&T) -> Id) -> Option<&T> {
        id.and_then(|id| items.iter().find(|i| id_of(i) == id))
            .or(items.first())
    }
    let section = pick(&fb.sections, sel.section, |s| s.id);
    let folder = section.and_then(|s| pick(&s.folders, sel.folder, |f| f.id));
    let page = folder.and_then(|f| pick(&f.pages, sel.page, |p| p.id));
    (section, folder, page)
}

/// The ids of the selected items that exist; see [`resolve`].
fn resolved(fb: &Filebox, sel: &Selection) -> Selection {
    let (s, f, p) = resolve(fb, sel);
    Selection {
        section: s.map(|s| s.id),
        folder: f.map(|f| f.id),
        page: p.map(|p| p.id),
    }
}

/// The filebox and page last shown, remembered in the browser's storage as JSON.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Last {
    pub filebox: Id,
    pub selection: Selection,
}

impl Last {
    fn parse(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Menu {
    pub target: Target,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy)]
pub struct AppState {
    pub store: Signal<Rc<AppStore>>,
    pub boxes: Signal<Vec<Summary>>,
    pub filebox: Signal<Option<Filebox>>,
    pub selections: Signal<HashMap<Id, Selection>>,
    pub renaming: Signal<Option<Target>>,
    pub menu: Signal<Option<Menu>>,
    pub deleting: Signal<Option<Target>>,
    /// Tabs picked with Ctrl+click, all of one kind.
    pub picked: Signal<Vec<Item>>,
    /// What the copy dialog is copying; empty when it is closed.
    pub copying: Signal<Vec<Item>>,
    pub error: Signal<Option<String>>,
    /// Attachments still being saved; image blocks wait for theirs before loading it.
    pub saving: Signal<HashSet<Id>>,
    /// Pages show their Markdown source instead of the block editor.
    pub markdown: Signal<bool>,
    pub mode: Signal<Mode>,
    /// Snapshots of the open filebox, and the page shown, for undo and redo.
    pub history: Signal<History<(Filebox, Selection)>>,
    /// Counts undos and redos; the page is drawn afresh after each, so its text boxes
    /// show the restored text.
    pub restored: Signal<u32>,
    /// The block waiting for its deletion to be confirmed.
    pub deleting_block: Signal<Option<Id>>,
}

fn name(s: &str) -> Name {
    Name::new(s).expect("default names are not empty")
}

impl AppState {
    pub fn new(store: AppStore) -> Self {
        Self {
            store: Signal::new(Rc::new(store)),
            boxes: Signal::new(Vec::new()),
            filebox: Signal::new(None),
            selections: Signal::new(HashMap::new()),
            renaming: Signal::new(None),
            menu: Signal::new(None),
            deleting: Signal::new(None),
            picked: Signal::new(Vec::new()),
            copying: Signal::new(Vec::new()),
            error: Signal::new(None),
            saving: Signal::new(HashSet::new()),
            markdown: Signal::new(false),
            mode: Signal::new(Mode::System),
            history: Signal::new(History::default()),
            restored: Signal::new(0),
            deleting_block: Signal::new(None),
        }
    }

    /// The current filebox's selection (subscribes the caller).
    pub fn selection(&self) -> Selection {
        let id = self.filebox.read().as_ref().map(|fb| fb.id);
        id.and_then(|id| self.selections.read().get(&id).copied())
            .unwrap_or_default()
    }

    /// Ids of the resolved selection, read without subscribing.
    fn current(&self) -> Selection {
        let fb = self.filebox.peek();
        let Some(fb) = fb.as_ref() else {
            return Selection::default();
        };
        let sel = self
            .selections
            .peek()
            .get(&fb.id)
            .copied()
            .unwrap_or_default();
        resolved(fb, &sel)
    }

    pub fn select(&mut self, change: impl FnOnce(&mut Selection)) {
        let Some(id) = self.filebox.peek().as_ref().map(|fb| fb.id) else {
            return;
        };
        self.picked.set(Vec::new());
        let current = self.current();
        let mut selections = self.selections.write();
        let sel = selections.entry(id).or_default();
        *sel = current;
        change(sel);
    }

    /// Shows a filebox, or none, with a new history.
    fn show(&mut self, filebox: Option<Filebox>) {
        self.picked.set(Vec::new());
        self.history.set(History::default());
        self.filebox.set(filebox);
    }

    /// Picks a tab, or drops it if it was picked. Picking another kind starts over.
    pub fn toggle_picked(&mut self, item: Item) {
        let mut picked = self.picked.write();
        if let Some(at) = picked.iter().position(|p| *p == item) {
            picked.remove(at);
            return;
        }
        let kind = std::mem::discriminant(&item);
        picked.retain(|p| std::mem::discriminant(p) == kind);
        picked.push(item);
    }

    /// Opens the copy dialog for the picked tabs, or for just `item` if it is not one.
    pub fn start_copying(&mut self, item: Item) {
        let picked = self.picked.peek().clone();
        self.copying.set(if picked.contains(&item) {
            picked
        } else {
            vec![item]
        });
    }

    /// The places in every filebox that can hold copies of items like `item`.
    pub async fn places(mut self, item: Item) -> Vec<Place> {
        self.flush().await;
        let store = self.store.peek().clone();
        let mut places = Vec::new();
        for summary in self.report(store.list().await).unwrap_or_default() {
            if let Some(fb) = self.report(store.load(summary.id).await) {
                places.extend(copy::places(&fb, item));
            }
        }
        places
    }

    /// Copies items of the current filebox. Returns whether it worked.
    pub async fn copy_to(mut self, items: &[Item], place: &Place) -> bool {
        let Some(fb) = self.filebox.peek().clone() else {
            return false;
        };
        let copied = copy::pick(&fb, items);
        if place.filebox != fb.id {
            let store = self.store.peek().clone();
            let result = copy::copy_to(&*store, &copied, fb.id, place).await;
            return self.report(result).is_some();
        }
        let mut result = Ok(());
        self.edit(|fb| result = copied.paste(fb, place.id));
        self.report(result.map_err(|e| io::Error::other(e.to_string())))
            .is_some()
    }

    fn edit(&mut self, change: impl FnOnce(&mut Filebox)) {
        self.change(None, change);
    }

    /// Changes the open filebox and records the step in the history. `typing` names the
    /// block or page typed in, so typing there without a pause is one step.
    fn change(&mut self, typing: Option<Id>, change: impl FnOnce(&mut Filebox)) {
        let selection = self.current();
        let mut filebox = self.filebox.write();
        let Some(fb) = filebox.as_mut() else {
            return;
        };
        let before = fb.clone();
        change(fb);
        if *fb != before {
            self.history
                .write()
                .record((before, selection), typing, now_ms());
        }
    }

    /// Typing in a block: text, a table cell, a caption, or code.
    pub fn type_in_block(&mut self, id: Id, change: impl FnOnce(&mut Block)) {
        let Some(page) = self.current().page else {
            return;
        };
        self.change(Some(id), |fb| {
            if let Ok(block) = find_mut(
                &mut fb.page_mut(page).expect("current page exists").blocks,
                id,
            ) {
                change(block);
            }
        });
    }

    /// Typing in the page's Markdown.
    pub fn type_in_page(&mut self, change: impl FnOnce(&mut Page)) {
        let Some(page) = self.current().page else {
            return;
        };
        self.change(Some(page), |fb| {
            change(fb.page_mut(page).expect("current page exists"))
        });
    }

    pub fn undo(&mut self) {
        self.restore(true);
    }

    pub fn redo(&mut self) {
        self.restore(false);
    }

    /// Goes back (or forward) one step, showing the page that was shown then.
    fn restore(&mut self, back: bool) {
        let Some(fb) = self.filebox.peek().clone() else {
            return;
        };
        let current = (fb, self.current());
        let step = match back {
            true => self.history.write().undo(current),
            false => self.history.write().redo(current),
        };
        let Some((fb, selection)) = step else {
            return;
        };
        self.picked.set(Vec::new());
        self.renaming.set(None);
        self.deleting.set(None);
        self.deleting_block.set(None);
        self.selections.write().insert(fb.id, selection);
        self.filebox.set(Some(fb));
        self.restored += 1;
    }

    pub fn report<T>(&mut self, result: io::Result<T>) -> Option<T> {
        result.map_err(|e| self.error.set(Some(e.to_string()))).ok()
    }

    /// Loads the filebox list and opens the page last shown, or else the first filebox.
    pub async fn start(mut self) {
        self.refresh().await;
        let text = document::eval("return localStorage.getItem('last') ?? '';")
            .join::<String>()
            .await
            .unwrap_or_default();
        let last = Last::parse(&text)
            .filter(|last| self.boxes.peek().iter().any(|b| b.id == last.filebox));
        if let Some(last) = last {
            self.selections.write().insert(last.filebox, last.selection);
        }
        let first = self.boxes.peek().first().map(|b| b.id);
        if let Some(id) = last.map(|last| last.filebox).or(first) {
            self.open(id).await;
        }
    }

    async fn refresh(mut self) {
        let store = self.store.peek().clone();
        if let Some(boxes) = self.report(store.list().await) {
            self.boxes.set(boxes);
        }
    }

    /// Desktop only: saves the current filebox right away, blocking. Used on window close.
    #[cfg(feature = "desktop")]
    pub fn flush_blocking(&mut self) {
        let fb = self.filebox.peek().clone();
        if let Some(fb) = fb {
            let store = self.store.peek().clone();
            // The filesystem store never waits, so this does not block the UI for long.
            self.report(pollster::block_on(store.save(&fb)));
        }
    }

    /// Saves the current filebox now instead of waiting for autosave.
    async fn flush(mut self) {
        let Some(fb) = self.filebox.peek().clone() else {
            return;
        };
        let store = self.store.peek().clone();
        self.report(store.save(&fb).await);
    }

    pub async fn open(mut self, id: Id) {
        if self.filebox.peek().as_ref().is_some_and(|fb| fb.id == id) {
            return;
        }
        self.flush().await;
        let store = self.store.peek().clone();
        if let Some(fb) = self.report(store.load(id).await) {
            // Before there is any history that could bring their blocks back.
            self.report(store.remove_unused_attachments(&fb).await);
            self.renaming.set(None);
            self.show(Some(fb));
        }
    }

    /// The pages in every filebox that contain `phrase`, or `None` for an empty phrase.
    pub async fn search(mut self, phrase: String) -> Option<Vec<Hit>> {
        if phrase.trim().is_empty() {
            return None;
        }
        self.flush().await;
        let store = self.store.peek().clone();
        let (hits, errors) = self.report(search::search(&*store, &phrase).await)?;
        if !errors.is_empty() {
            self.error.set(Some(errors.join("; ")));
        }
        Some(hits)
    }

    /// Opens the page of a search result.
    pub async fn go_to(mut self, hit: Hit) {
        self.open(hit.filebox).await;
        if self
            .filebox
            .peek()
            .as_ref()
            .is_some_and(|fb| fb.id == hit.filebox)
        {
            self.select(|s| {
                *s = Selection {
                    section: Some(hit.section),
                    folder: Some(hit.folder),
                    page: Some(hit.page),
                }
            });
        }
    }

    pub async fn new_filebox(mut self) {
        self.flush().await;
        let fb = Filebox::new(name(NEW_FILEBOX));
        let store = self.store.peek().clone();
        self.report(store.save(&fb).await);
        self.show(Some(fb));
        self.refresh().await;
        self.renaming.set(Some(Target::Filebox));
    }

    /// Saves the current filebox as a `.filebox` archive.
    pub async fn export_filebox(mut self) {
        let Some((id, name)) = self
            .filebox
            .peek()
            .as_ref()
            .map(|fb| (fb.id, fb.name.clone()))
        else {
            return;
        };
        self.flush().await;
        let store = self.store.peek().clone();
        if let Some(bytes) = self.report(crate::archive::export(&*store, id).await) {
            let file_name = format!("{name}.{}", crate::archive::EXTENSION);
            self.report(super::files::save_file(&file_name, &bytes).await);
        }
    }

    /// Desktop: asks for a `.filebox` archive or a OneNote file to import.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn import_filebox(mut self) {
        let mut extensions = vec![crate::archive::EXTENSION];
        extensions.extend(onenote::EXTENSIONS);
        let Some(file) = rfd::AsyncFileDialog::new()
            .add_filter("Fileboxes and OneNote files", &extensions)
            .pick_file()
            .await
        else {
            return;
        };
        if let Some(bytes) = self.report(std::fs::read(file.path())) {
            self.import(&file.file_name(), &bytes).await;
        }
    }

    /// Web: imports a chosen `.filebox` archive or OneNote file.
    #[cfg(target_arch = "wasm32")]
    pub async fn import_filebox(mut self, file: FileData) {
        let bytes = file.read_bytes().await;
        if let Some(bytes) = self.report(bytes.map_err(|e| io::Error::other(e.to_string()))) {
            self.import(&file.name(), &bytes).await;
        }
    }

    /// Adds a filebox from a `.filebox` archive or a OneNote file and opens it.
    async fn import(mut self, name: &str, bytes: &[u8]) {
        let onenote = name
            .rsplit_once('.')
            .is_some_and(|(_, e)| onenote::EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
        if onenote {
            return self.import_onenote(onenote::read(bytes, name)).await;
        }
        let store = self.store.peek().clone();
        if let Some(fb) = self.report(crate::archive::import(&*store, bytes).await) {
            self.refresh().await;
            self.open(fb.id).await;
        }
    }

    /// Desktop: adds a filebox from a notebook folder OneNote keeps open on disk.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn import_onenote_folder(self) {
        let Some(dir) = rfd::AsyncFileDialog::new()
            .set_title("OneNote notebook folder")
            .pick_folder()
            .await
        else {
            return;
        };
        let notebook = onenote::folder_files(dir.path()).and_then(onenote::read_folder);
        self.import_onenote(notebook).await;
    }

    /// Web: adds a filebox from the files of a notebook folder OneNote keeps open on disk.
    #[cfg(target_arch = "wasm32")]
    pub async fn import_onenote_folder(mut self, files: Vec<FileData>) {
        let mut read = Vec::new();
        for file in files {
            let Some(bytes) = self.report(
                file.read_bytes()
                    .await
                    .map_err(|e| io::Error::other(e.to_string())),
            ) else {
                return;
            };
            read.push((file.path().to_string_lossy().into_owned(), bytes.to_vec()));
        }
        self.import_onenote(onenote::read_folder(read)).await;
    }

    /// Adds a filebox from a OneNote notebook and opens it. Sections that could not be
    /// read are reported.
    async fn import_onenote(mut self, notebook: io::Result<onenote::Notebook>) {
        let Some(notebook) = self.report(notebook) else {
            return;
        };
        let skipped = notebook.skipped;
        let store = self.store.peek().clone();
        if let Some(fb) = self.report(onenote::import(&*store, notebook).await) {
            self.refresh().await;
            self.open(fb.id).await;
            if skipped > 0 {
                self.error.set(Some(format!(
                    "{skipped} OneNote section(s) could not be read and were left out"
                )));
            }
        }
    }

    async fn delete_filebox(mut self) {
        // Clearing the filebox first also cancels any pending autosave of it.
        let Some(fb) = self.filebox.take() else {
            return;
        };
        let store = self.store.peek().clone();
        self.report(store.delete(fb.id).await);
        self.selections.write().remove(&fb.id);
        self.start().await;
    }

    /// Desktop only: lets the user pick the storage folder and remembers it.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn choose_folder(mut self) {
        use crate::store::fs::{Config, FsStore};
        let Some(dir) = rfd::AsyncFileDialog::new().pick_folder().await else {
            return;
        };
        let config = Config {
            root: dir.path().to_path_buf(),
        };
        let Some(store) = self.report(FsStore::open(&config.root)) else {
            return;
        };
        self.flush().await;
        self.report(config.save(&Config::default_path()));
        self.show(None);
        self.store.set(Rc::new(store));
        self.start().await;
    }

    /// Applies a rename typed by the user; empty names are ignored.
    pub fn rename(&mut self, target: Target, value: &str) {
        if *self.renaming.peek() != Some(target) {
            return;
        }
        self.renaming.set(None);
        let Ok(new) = Name::new(value) else {
            return;
        };
        match target {
            Target::Filebox => {
                let mut id = None;
                self.edit(|fb| {
                    fb.name = new.clone();
                    id = Some(fb.id);
                });
                let mut boxes = self.boxes.write();
                if let Some(b) = boxes.iter_mut().find(|b| Some(b.id) == id) {
                    b.name = new;
                }
                boxes.sort_by(|a, b| a.name.as_str().cmp(b.name.as_str()));
            }
            Target::Item(item) => self.edit(|fb| _ = fb.rename(item, new)),
        }
    }

    pub fn delete(&mut self, target: Target) {
        self.deleting.set(None);
        self.picked.set(Vec::new());
        match target {
            Target::Filebox => _ = spawn(self.delete_filebox()),
            Target::Item(item) => self.edit(|fb| _ = fb.delete(item)),
        }
    }

    /// Moves a section, folder, or page by `by` places within its list.
    pub fn move_item(&mut self, item: Item, by: isize) {
        self.edit(|fb| _ = fb.move_item(item, by));
    }

    pub fn add_section(&mut self) {
        let section = Section::new(name(NEW_SECTION));
        let id = section.id;
        self.edit(|fb| fb.sections.push(section));
        self.select(|s| s.section = Some(id));
        self.renaming.set(Some(Target::Item(Item::Section(id))));
    }

    pub fn add_folder(&mut self) {
        let Some(section) = self.current().section else {
            return;
        };
        let folder = Folder::new(name(NEW_FOLDER));
        let id = folder.id;
        self.edit(|fb| {
            find_mut(&mut fb.sections, section)
                .expect("current section exists")
                .folders
                .push(folder)
        });
        self.select(|s| s.folder = Some(id));
        self.renaming.set(Some(Target::Item(Item::Folder(id))));
    }

    /// Changes the current page, if there is one.
    pub fn edit_page(&mut self, change: impl FnOnce(&mut Page)) {
        let Some(page) = self.current().page else {
            return;
        };
        self.edit(|fb| change(fb.page_mut(page).expect("current page exists")));
    }

    pub fn edit_block(&mut self, id: Id, change: impl FnOnce(&mut Block)) {
        self.edit_page(|p| {
            if let Ok(block) = find_mut(&mut p.blocks, id) {
                change(block);
            }
        });
    }

    /// Adds a block to the end of the page and, once it is drawn, scrolls to it.
    pub fn add_block(&mut self, content: Content) {
        self.edit_page(|p| p.blocks.push(Block::new(content)));
        document::eval(
            "setTimeout(() => document.querySelector('.blocks > :last-child')\
             ?.scrollIntoView({ block: 'nearest' }), 100);",
        );
    }

    pub fn delete_block(&mut self, id: Id) {
        self.deleting_block.set(None);
        self.edit_page(|p| _ = remove(&mut p.blocks, id));
    }

    /// Moves a block up (-1) or down (+1); does nothing at either end.
    pub fn move_block(&mut self, id: Id, by: isize) {
        self.edit_page(|p| _ = move_by(&mut p.blocks, id, by));
    }

    /// Adds an image or file block for an uploaded file, then stores its bytes.
    /// The block goes in first so autosave never deletes the new attachment as unused.
    pub async fn add_attachment(mut self, file: FileData, image: bool) {
        let Some(fb) = self.filebox.peek().as_ref().map(|fb| fb.id) else {
            return;
        };
        let Some(bytes) = self.report(
            file.read_bytes()
                .await
                .map_err(|e| io::Error::other(e.to_string())),
        ) else {
            return;
        };
        let attachment = Uuid::new_v4();
        self.saving.write().insert(attachment);
        self.add_block(if image {
            Content::Image {
                attachment,
                caption: String::new(),
            }
        } else {
            Content::File {
                attachment,
                file_name: file.name(),
            }
        });
        let store = self.store.peek().clone();
        self.report(store.put_attachment(fb, attachment, &bytes).await);
        self.saving.write().remove(&attachment);
    }

    /// Adds the contents of dropped files to the end of the page, one file after another.
    /// Blocks go in before their pictures are stored, as in [`Self::add_attachment`].
    pub async fn drop_files(mut self, files: Vec<FileData>) {
        for file in files {
            let name = file.name();
            let Some(bytes) = self.report(
                file.read_bytes()
                    .await
                    .map_err(|e| io::Error::other(e.to_string())),
            ) else {
                continue;
            };
            let Some(dropped) = self.report(documents::convert(&name, &bytes)) else {
                continue;
            };
            if dropped.skipped > 0 {
                self.error.set(Some(left_out(dropped.skipped, &name)));
            }
            self.insert_blocks(None, dropped.blocks, dropped.attachments)
                .await;
        }
    }

    /// Adds pasted HTML to the page. Text alone goes in at the cursor when `at_cursor`;
    /// anything else becomes blocks after the block `after`, or at the end of the page.
    pub async fn paste(mut self, html: String, after: Option<Id>, at_cursor: bool) {
        let pieces = paste::convert(&html);
        if at_cursor && let Some(text) = paste::only_text(&pieces) {
            let text = serde_json::to_string(text).expect("strings serialize");
            // A range, not `insertHTML`, which would copy the text color into the HTML.
            document::eval(&format!(
                "const range = getSelection().getRangeAt(0); \
                 const at = range.startContainer; \
                 const editable = (at.nodeType === 1 ? at : at.parentElement) \
                     .closest('[contenteditable]'); \
                 range.deleteContents(); \
                 const pasted = range.createContextualFragment({text}); \
                 const last = pasted.lastChild; \
                 range.insertNode(pasted); \
                 range.setStartAfter(last); \
                 range.collapse(true); \
                 getSelection().removeAllRanges(); \
                 getSelection().addRange(range); \
                 editable.dispatchEvent(new Event('input', {{ bubbles: true }}));"
            ));
            return;
        }
        let mut blocks = Vec::new();
        let mut attachments = Vec::new();
        let mut links = 0;
        for piece in pieces {
            let content = match piece {
                Piece::Block(content) => content,
                Piece::Picture { url, caption } => {
                    let bytes = super::paste::picture(&url).await;
                    match bytes.filter(|b| documents::picture_type(b).is_some()) {
                        Some(bytes) => {
                            let attachment = Uuid::new_v4();
                            attachments.push((attachment, bytes));
                            Content::Image {
                                attachment,
                                caption,
                            }
                        }
                        None => {
                            links += 1;
                            paste::link(&url, &caption)
                        }
                    }
                }
            };
            blocks.push(Block::new(content));
        }
        if links > 0 {
            self.error.set(Some(became_links(links)));
        }
        self.insert_blocks(after, blocks, attachments).await;
    }

    /// Adds blocks after the block `after`, or at the end of the page, then stores their
    /// attachments. The blocks go in first so autosave never deletes a new attachment as
    /// unused; their image blocks wait for it, as in [`Self::add_attachment`].
    async fn insert_blocks(
        mut self,
        after: Option<Id>,
        blocks: Vec<Block>,
        attachments: Vec<(Id, Vec<u8>)>,
    ) {
        let Some(fb) = self.filebox.peek().as_ref().map(|fb| fb.id) else {
            return;
        };
        let ids: Vec<Id> = attachments.iter().map(|(id, _)| *id).collect();
        self.saving.write().extend(ids.iter().copied());
        self.edit_page(|p| {
            let at = after
                .and_then(|id| p.blocks.iter().position(|b| b.id == id))
                .map_or(p.blocks.len(), |i| i + 1);
            p.blocks.splice(at..at, blocks);
        });
        let store = self.store.peek().clone();
        for (id, bytes) in &attachments {
            self.report(store.put_attachment(fb, *id, bytes).await);
        }
        self.saving.write().retain(|id| !ids.contains(id));
    }

    /// Opens the print dialog for the open page, showing the page itself first if its
    /// Markdown is shown. The dialog prints, or saves a PDF.
    pub fn print(&mut self) {
        if self.filebox.peek().is_none() || self.current().page.is_none() {
            return;
        }
        self.markdown.set(false);
        // Printing waits for the page to be drawn.
        document::eval("setTimeout(() => window.print(), 100);");
    }

    pub async fn get_attachment(mut self, attachment: Id) -> Option<Vec<u8>> {
        let fb = self.filebox.peek().as_ref().map(|fb| fb.id)?;
        let store = self.store.peek().clone();
        self.report(store.get_attachment(fb, attachment).await)
    }

    pub fn add_page(&mut self) {
        let Selection {
            section: Some(section),
            folder: Some(folder),
            ..
        } = self.current()
        else {
            return;
        };
        let page = Page::new(name(NEW_PAGE));
        let id = page.id;
        self.edit(|fb| {
            let section = find_mut(&mut fb.sections, section).expect("current section exists");
            find_mut(&mut section.folders, folder)
                .expect("current folder exists")
                .pages
                .push(page)
        });
        self.select(|s| s.page = Some(id));
        self.renaming.set(Some(Target::Item(Item::Page(id))));
    }
}

/// Says how many pictures of a dropped file were left out.
fn left_out(count: usize, file: &str) -> String {
    match count {
        1 => format!("1 picture in {file} could not be shown and was left out."),
        n => format!("{n} pictures in {file} could not be shown and were left out."),
    }
}

/// Milliseconds since 1970, for telling a pause in typing.
fn now_ms() -> u64 {
    #[cfg(target_arch = "wasm32")]
    return js_sys::Date::now() as u64;
    #[cfg(not(target_arch = "wasm32"))]
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Says how many pasted pictures became links.
fn became_links(count: usize) -> String {
    match count {
        1 => "1 pasted picture could not be had and became a link.".into(),
        n => format!("{n} pasted pictures could not be had and became links."),
    }
}

/// Remembers the filebox and page shown, each time either changes.
pub fn use_remember_last(state: AppState) {
    let last = use_memo(move || {
        let filebox = state.filebox.read();
        let fb = filebox.as_ref()?;
        let sel = state
            .selections
            .read()
            .get(&fb.id)
            .copied()
            .unwrap_or_default();
        Some(Last {
            filebox: fb.id,
            selection: resolved(fb, &sel),
        })
    });
    use_effect(move || {
        if let Some(last) = last() {
            let json = serde_json::to_string(&last).expect("ids serialize");
            document::eval(&format!("localStorage.setItem('last', '{json}');"));
        }
    });
}

/// Saves the filebox 1 second after the last change. A newer change restarts the wait.
pub fn use_autosave(state: AppState) {
    use_resource(move || {
        let fb = state.filebox.cloned();
        async move {
            let Some(fb) = fb else {
                return;
            };
            Delay::new(Duration::from_secs(1)).await;
            let store = state.store.peek().clone();
            let mut state = state;
            state.report(store.save(&fb).await);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Filebox {
        let mut fb = Filebox::new(name("Box"));
        for s in ["S1", "S2"] {
            let mut section = Section::new(name(s));
            for f in ["F1", "F2"] {
                let mut folder = Folder::new(name(&format!("{s}{f}")));
                folder.pages.push(Page::new(name(&format!("{s}{f}P1"))));
                folder.pages.push(Page::new(name(&format!("{s}{f}P2"))));
                section.folders.push(folder);
            }
            fb.sections.push(section);
        }
        fb
    }

    fn names(fb: &Filebox, sel: &Selection) -> (String, String, String) {
        let (s, f, p) = resolve(fb, sel);
        (
            s.unwrap().name.to_string(),
            f.unwrap().name.to_string(),
            p.unwrap().title.to_string(),
        )
    }

    #[test]
    fn last_reads_back_and_bad_text_gives_nothing() {
        let fb = sample();
        let last = Last {
            filebox: fb.id,
            selection: resolved(&fb, &Selection::default()),
        };
        assert!(last.selection.page.is_some());
        let text = serde_json::to_string(&last).unwrap();
        // Written into a single-quoted JavaScript string.
        assert!(!text.contains('\''));
        assert_eq!(Last::parse(&text), Some(last));
        for bad in ["", "null", "not json", r#"{"filebox":"x"}"#, &text[1..]] {
            assert_eq!(Last::parse(bad), None, "{bad}");
        }
        let empty = Last {
            filebox: fb.id,
            selection: Selection::default(),
        };
        assert_eq!(
            Last::parse(&serde_json::to_string(&empty).unwrap()),
            Some(empty)
        );
    }

    #[test]
    fn resolve_defaults_to_first_items() {
        let fb = sample();
        let expected = ("S1".into(), "S1F1".into(), "S1F1P1".into());
        assert_eq!(names(&fb, &Selection::default()), expected);
    }

    #[test]
    fn resolve_keeps_valid_selection() {
        let fb = sample();
        let sel = Selection {
            section: Some(fb.sections[1].id),
            folder: Some(fb.sections[1].folders[1].id),
            page: Some(fb.sections[1].folders[1].pages[1].id),
        };
        let expected = ("S2".into(), "S2F2".into(), "S2F2P2".into());
        assert_eq!(names(&fb, &sel), expected);
    }

    #[test]
    fn resolve_ignores_folder_from_another_section() {
        let fb = sample();
        let sel = Selection {
            section: Some(fb.sections[1].id),
            folder: Some(fb.sections[0].folders[1].id),
            page: None,
        };
        let expected = ("S2".into(), "S2F1".into(), "S2F1P1".into());
        assert_eq!(names(&fb, &sel), expected);
    }

    #[test]
    fn resolve_empty_levels_are_none() {
        let mut fb = sample();
        fb.sections[0].folders.clear();
        assert!(matches!(
            resolve(&fb, &Selection::default()),
            (Some(_), None, None)
        ));
        fb.sections.clear();
        assert!(matches!(
            resolve(&fb, &Selection::default()),
            (None, None, None)
        ));
    }
}
