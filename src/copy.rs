//! Copying pages, folders, and sections within a filebox or to another one.

use std::collections::HashSet;
use std::io;

use crate::model::{Error, Filebox, Folder, Id, Item, Name, Page, Section, attachments, find_mut};
use crate::store::Store;

/// Somewhere copies can go: a filebox, a section, or a folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub filebox: Id,
    /// The filebox, section, or folder itself.
    pub id: Id,
    /// Such as `Filebox > Section > Folder`.
    pub path: String,
}

/// The places in `filebox` that can hold copies of items like `item`.
pub fn places(filebox: &Filebox, item: Item) -> Vec<Place> {
    let place = |id, path| Place {
        filebox: filebox.id,
        id,
        path,
    };
    if let Item::Section(_) = item {
        return vec![place(filebox.id, filebox.name.to_string())];
    }
    let mut places = Vec::new();
    for section in &filebox.sections {
        let path = format!("{} > {}", filebox.name, section.name);
        if let Item::Folder(_) = item {
            places.push(place(section.id, path));
            continue;
        }
        for folder in &section.folders {
            places.push(place(folder.id, format!("{path} > {}", folder.name)));
        }
    }
    places
}

/// Items to copy, all of one kind.
pub enum Copied {
    Sections(Vec<Section>),
    Folders(Vec<Folder>),
    Pages(Vec<Page>),
}

/// Picks items, all of one kind, out of `filebox` in the order they appear there.
pub fn pick(filebox: &Filebox, items: &[Item]) -> Copied {
    let sections = filebox.sections.iter();
    let folders = sections.clone().flat_map(|s| &s.folders);
    match items.first() {
        Some(Item::Page(_)) => Copied::Pages(
            filebox
                .pages()
                .filter(|p| items.contains(&Item::Page(p.id)))
                .cloned()
                .collect(),
        ),
        Some(Item::Folder(_)) => Copied::Folders(
            folders
                .filter(|f| items.contains(&Item::Folder(f.id)))
                .cloned()
                .collect(),
        ),
        _ => Copied::Sections(
            sections
                .filter(|s| items.contains(&Item::Section(s.id)))
                .cloned()
                .collect(),
        ),
    }
}

impl Copied {
    fn attachments(&self) -> HashSet<Id> {
        match self {
            Copied::Sections(sections) => attachments(
                sections
                    .iter()
                    .flat_map(|s| &s.folders)
                    .flat_map(|f| &f.pages),
            ),
            Copied::Folders(folders) => attachments(folders.iter().flat_map(|f| &f.pages)),
            Copied::Pages(pages) => attachments(pages.iter()),
        }
    }

    /// Adds copies to the end of the place `into`. Attachments must already be there.
    pub fn paste(&self, filebox: &mut Filebox, into: Id) -> Result<(), Error> {
        match self {
            Copied::Sections(sections) => {
                for section in sections {
                    let mut copy = section.duplicate();
                    copy.name = unused(copy.name, filebox.sections.iter().map(|s| &s.name));
                    filebox.sections.push(copy);
                }
            }
            Copied::Folders(folders) => {
                let section = find_mut(&mut filebox.sections, into)?;
                for folder in folders {
                    let mut copy = folder.duplicate();
                    copy.name = unused(copy.name, section.folders.iter().map(|f| &f.name));
                    section.folders.push(copy);
                }
            }
            Copied::Pages(pages) => {
                let folder = filebox.folder_mut(into)?;
                for page in pages {
                    let mut copy = page.duplicate();
                    copy.title = unused(copy.title, folder.pages.iter().map(|p| &p.title));
                    folder.pages.push(copy);
                }
            }
        }
        Ok(())
    }
}

/// `name`, with ` (copy)` added until it is not one of `used`.
fn unused<'a>(mut name: Name, used: impl Iterator<Item = &'a Name> + Clone) -> Name {
    while used.clone().any(|u| *u == name) {
        name = Name::new(&format!("{name} (copy)")).expect("name is not empty");
    }
    name
}

/// Copies items from the filebox `from` into a place in another stored filebox, with
/// their attachments. Nothing is copied if any of it cannot be read.
pub async fn copy_to(
    store: &impl Store,
    copied: &Copied,
    from: Id,
    place: &Place,
) -> io::Result<()> {
    let mut target = store.load(place.filebox).await?;
    copied
        .paste(&mut target, place.id)
        .map_err(|e| io::Error::other(e.to_string()))?;
    let mut files = Vec::new();
    for id in copied.attachments() {
        files.push((id, store.get_attachment(from, id).await?));
    }
    for (id, bytes) in files {
        store.put_attachment(target.id, id, &bytes).await?;
    }
    store.save(&target).await
}

#[cfg(test)]
mod tests {
    use pollster::block_on;
    use uuid::Uuid;

    use super::*;
    use crate::model::{Block, Content};
    use crate::store::fs::FsStore;

    fn name(s: &str) -> Name {
        Name::new(s).unwrap()
    }

    /// Sections A and B, each with folders 1 and 2, each with pages X, Y, and Z.
    fn filebox(title: &str) -> Filebox {
        let mut fb = Filebox::new(name(title));
        for s in ["A", "B"] {
            let mut section = Section::new(name(s));
            for f in ["1", "2"] {
                let mut folder = Folder::new(name(f));
                for p in ["X", "Y", "Z"] {
                    let mut page = Page::new(name(p));
                    page.blocks.push(Block::new(Content::Text {
                        html: format!("<p>{s}{f}{p}</p>"),
                    }));
                    folder.pages.push(page);
                }
                section.folders.push(folder);
            }
            fb.sections.push(section);
        }
        fb
    }

    fn titles(folder: &Folder) -> Vec<&str> {
        folder.pages.iter().map(|p| p.title.as_str()).collect()
    }

    fn ids(fb: &Filebox) -> Vec<Id> {
        let mut ids = Vec::new();
        for s in &fb.sections {
            ids.push(s.id);
            for f in &s.folders {
                ids.push(f.id);
                for p in &f.pages {
                    ids.push(p.id);
                    ids.extend(p.blocks.iter().map(|b| b.id));
                }
            }
        }
        ids
    }

    fn all_different(fb: &Filebox) -> bool {
        let ids = ids(fb);
        ids.iter().collect::<HashSet<_>>().len() == ids.len()
    }

    #[test]
    fn pages_copy_in_order_with_new_ids_and_unused_names() {
        let mut fb = filebox("Box");
        let pages = &fb.sections[0].folders[0].pages;
        // Picked out of order, as by Ctrl+click.
        let items = [Item::Page(pages[2].id), Item::Page(pages[0].id)];
        let into = fb.sections[1].folders[1].id;
        for _ in 0..2 {
            pick(&fb, &items).paste(&mut fb, into).unwrap();
        }
        let folder = &fb.sections[1].folders[1];
        assert_eq!(
            titles(folder),
            [
                "X",
                "Y",
                "Z",
                "X (copy)",
                "Z (copy)",
                "X (copy) (copy)",
                "Z (copy) (copy)"
            ]
        );
        assert_eq!(
            folder.pages[3].blocks,
            fb.sections[0].folders[0].pages[0].blocks
        );
        assert_eq!(titles(&fb.sections[0].folders[0]), ["X", "Y", "Z"]);
        assert!(all_different(&fb));
    }

    #[test]
    fn folders_and_sections_copy_with_everything_inside() {
        let mut fb = filebox("Box");
        let folder = Item::Folder(fb.sections[0].folders[1].id);
        let into = fb.sections[1].id;
        pick(&fb, &[folder]).paste(&mut fb, into).unwrap();
        let copy = fb.sections[1].folders.last().unwrap();
        assert_eq!(copy.name.as_str(), "2 (copy)");
        assert_eq!(titles(copy), ["X", "Y", "Z"]);

        let sections = [0, 1].map(|i| Item::Section(fb.sections[i].id));
        let into = fb.id;
        pick(&fb, &sections).paste(&mut fb, into).unwrap();
        let names: Vec<&str> = fb.sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["A", "B", "A (copy)", "B (copy)"]);
        assert_eq!(fb.sections[3].folders.len(), 3);
        assert_eq!(
            fb.sections[2].folders[1].pages[2].blocks,
            fb.sections[0].folders[1].pages[2].blocks
        );
        assert!(all_different(&fb));
    }

    #[test]
    fn copying_into_a_place_that_is_gone_is_an_error() {
        let mut fb = filebox("Box");
        let before = fb.clone();
        let page = Item::Page(fb.sections[0].folders[0].pages[0].id);
        let copied = pick(&fb, &[page]);
        assert!(copied.paste(&mut fb, Uuid::new_v4()).is_err());
        assert_eq!(fb, before);
    }

    #[test]
    fn places_depend_on_what_is_copied() {
        let fb = filebox("Box");
        let paths =
            |item| -> Vec<String> { places(&fb, item).into_iter().map(|p| p.path).collect() };
        let id = Uuid::new_v4();
        assert_eq!(paths(Item::Section(id)), ["Box"]);
        assert_eq!(paths(Item::Folder(id)), ["Box > A", "Box > B"]);
        assert_eq!(
            paths(Item::Page(id)),
            ["Box > A > 1", "Box > A > 2", "Box > B > 1", "Box > B > 2"]
        );
        assert_eq!(
            places(&fb, Item::Page(id))[3].id,
            fb.sections[1].folders[1].id
        );
    }

    /// Two stored fileboxes; the first page of the first has an image and a file.
    fn stored(store: &FsStore) -> (Filebox, Filebox, [Id; 2]) {
        let (mut from, to) = (filebox("From"), filebox("To"));
        let files = [Uuid::new_v4(), Uuid::new_v4()];
        for id in files {
            block_on(store.put_attachment(from.id, id, id.as_bytes())).unwrap();
        }
        from.sections[0].folders[0].pages[0].blocks.extend([
            Block::new(Content::Image {
                attachment: files[0],
                caption: "Photo".into(),
            }),
            Block::new(Content::File {
                attachment: files[1],
                file_name: "a.pdf".into(),
            }),
        ]);
        block_on(store.save(&from)).unwrap();
        block_on(store.save(&to)).unwrap();
        (from, to, files)
    }

    #[test]
    fn copies_to_another_filebox_bring_attachments_and_outlive_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let store = FsStore::open(dir.path()).unwrap();
        let (from, to, files) = stored(&store);
        let section = &from.sections[0];
        for (item, into) in [
            (
                Item::Page(section.folders[0].pages[0].id),
                to.sections[0].folders[0].id,
            ),
            (Item::Folder(section.folders[0].id), to.sections[0].id),
            (Item::Section(section.id), to.id),
        ] {
            let place = Place {
                filebox: to.id,
                id: into,
                path: String::new(),
            };
            block_on(copy_to(&store, &pick(&from, &[item]), from.id, &place)).unwrap();
        }
        block_on(store.delete(from.id)).unwrap();

        let to = block_on(store.load(to.id)).unwrap();
        let photos: Vec<_> = to.pages().filter(|p| p.blocks.len() == 3).collect();
        assert_eq!(photos.len(), 3);
        for page in photos {
            assert_eq!(page.blocks, from.sections[0].folders[0].pages[0].blocks);
        }
        for id in files {
            let bytes = block_on(store.get_attachment(to.id, id)).unwrap();
            assert_eq!(bytes, id.as_bytes());
        }
    }

    #[test]
    fn a_missing_attachment_copies_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let store = FsStore::open(dir.path()).unwrap();
        let (from, to, files) = stored(&store);
        let file = format!("{}/attachments/{}", from.id, files[1]);
        std::fs::remove_file(dir.path().join(file)).unwrap();

        let page = Item::Page(from.sections[0].folders[0].pages[0].id);
        let place = &places(&to, page)[0];
        assert!(block_on(copy_to(&store, &pick(&from, &[page]), from.id, place)).is_err());
        assert_eq!(block_on(store.load(to.id)).unwrap().pages().count(), 12);
        assert!(block_on(store.get_attachment(to.id, files[0])).is_err());
    }
}
