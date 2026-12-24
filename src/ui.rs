mod blocks;
mod copy;
pub mod display;
mod files;
pub mod menu;
mod paste;
mod search;
mod state;

use dioxus::html::HasFileData;
use dioxus::prelude::*;

use crate::model::Item;
use state::{AppState, Menu, NEW_FILEBOX, NEW_FOLDER, NEW_PAGE, NEW_SECTION, Target, resolve};

const MAIN_CSS: Asset = asset!("/assets/main.css");

#[component]
pub fn App() -> Element {
    let state = use_context_provider(|| AppState::new(state::open_store()));
    state::use_autosave(state);
    state::use_remember_last(state);
    paste::use_paste(state);
    use_undo_keys(state);
    use_future(move || state.start());
    display::use_display(state);
    #[cfg(feature = "desktop")]
    {
        save_on_close(state);
        menu::use_menu_bar(state);
    }
    rsx! {
        document::Title { "Fileboxes" }
        document::Stylesheet { href: MAIN_CSS }
        Shell {}
    }
}

/// Saves right away when the window closes, so the last second of edits is not lost.
#[cfg(feature = "desktop")]
fn save_on_close(mut state: AppState) {
    use dioxus::desktop::{WindowEvent, tao::event::Event};
    dioxus::desktop::use_wry_event_handler(move |event, _| {
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            state.flush_blocking();
        }
    });
}

#[component]
fn Shell() -> Element {
    let mut state = use_context::<AppState>();
    let sel = state.selection();
    let filebox = state.filebox.read();
    // A file is being dragged over the open page.
    let mut dropping = use_signal(|| false);
    let (section, folder, page) = match filebox.as_ref() {
        Some(fb) => resolve(fb, &sel),
        None => (None, None, None),
    };
    let has_page = page.is_some();

    rsx! {
        header { class: "topbar",
            menu::FileboxMenu {}
            menu::EditMenu {}
            menu::ViewMenu {}
            FileboxPicker {}
            nav { class: "sections",
                if let Some(fb) = filebox.as_ref() {
                    for s in &fb.sections {
                        Tab {
                            key: "{s.id}",
                            target: Target::Item(Item::Section(s.id)),
                            name: s.name.to_string(),
                            selected: section.is_some_and(|c| c.id == s.id),
                            onselect: {
                                let id = s.id;
                                move |_| state.select(|sel| sel.section = Some(id))
                            },
                        }
                    }
                    button { class: "add", title: "New section", onclick: move |_| state.add_section(), "+" }
                }
            }
            if let Some(error) = state.error.read().as_ref() {
                span { class: "error", title: "Dismiss", onclick: move |_| state.error.set(None), "{error}" }
            }
            search::Search {}
        }
        main { class: "body",
            nav { class: "folders",
                if let Some(section) = section {
                    for f in &section.folders {
                        Tab {
                            key: "{f.id}",
                            target: Target::Item(Item::Folder(f.id)),
                            name: f.name.to_string(),
                            selected: folder.is_some_and(|c| c.id == f.id),
                            onselect: {
                                let id = f.id;
                                move |_| state.select(|sel| sel.folder = Some(id))
                            },
                        }
                    }
                    button { class: "add", title: "New folder", onclick: move |_| state.add_folder(), "+" }
                }
            }
            Resizer { column: "folders" }
            div { class: "pages-panel",
                ul { class: "pages",
                    if let Some(folder) = folder {
                        for p in &folder.pages {
                            li { key: "{p.id}", class: "page-item",
                                Tab {
                                    target: Target::Item(Item::Page(p.id)),
                                    name: p.title.to_string(),
                                    selected: page.is_some_and(|c| c.id == p.id),
                                    onselect: {
                                        let id = p.id;
                                        move |_| state.select(|sel| sel.page = Some(id))
                                    },
                                }
                            }
                        }
                    }
                }
                if folder.is_some() {
                    button { class: "add", title: "New page", onclick: move |_| state.add_page(), "+" }
                }
            }
            Resizer { column: "pages-panel" }
            article {
                class: if dropping() { "page dropping" } else { "page" },
                ondragover: move |e| {
                    e.prevent_default();
                    dropping.set(has_page);
                },
                ondragleave: move |_| dropping.set(false),
                ondrop: move |e| {
                    e.prevent_default();
                    dropping.set(false);
                    if has_page {
                        spawn(state.drop_files(e.files()));
                    }
                },
                if let (Some(fb), Some(page)) = (filebox.as_ref(), page) {
                    // Copies of a filebox have the same page ids.
                    blocks::PageView { key: "{fb.id}{page.id}{state.restored}", page: page.clone() }
                } else if filebox.is_none() {
                    p { class: "hint", "Choose New in the Filebox menu to get started." }
                }
            }
        }
        ContextMenu {}
        ConfirmDelete {}
        ConfirmDeleteBlock {}
        copy::CopyDialog {}
    }
}

/// The edge of a column, dragged to resize it. The width is a CSS variable, kept in the
/// browser's storage so it outlasts a restart. The dragging runs in the page itself:
/// on desktop, sending each mouse move to Rust and back would lag.
#[component]
fn Resizer(column: &'static str) -> Element {
    let width = format!("--{column}-width");
    let restore = format!(
        "const width = localStorage.getItem('{width}'); \
         if (width) document.documentElement.style.setProperty('{width}', width);"
    );
    let drag = format!(
        "const column = document.querySelector('.{column}'); \
         const move = e => {{ \
             if (!e.buttons) return stop(); \
             const left = column.getBoundingClientRect().left; \
             const max = window.innerWidth * 0.4; \
             const width = Math.max(80, Math.min(max, e.clientX - left)) + 'px'; \
             document.documentElement.style.setProperty('{width}', width); \
             localStorage.setItem('{width}', width); \
         }}; \
         const stop = () => {{ \
             window.removeEventListener('mousemove', move); \
             window.removeEventListener('mouseup', stop); \
         }}; \
         window.addEventListener('mousemove', move); \
         window.addEventListener('mouseup', stop);"
    );
    rsx! {
        div {
            class: "resizer",
            title: "Drag to resize",
            onmounted: move |_| _ = document::eval(&restore),
            onmousedown: move |e| {
                // Keeps the drag from selecting text.
                e.prevent_default();
                document::eval(&drag);
            },
        }
    }
}

#[component]
fn FileboxPicker() -> Element {
    let state = use_context::<AppState>();
    let current = state.filebox.read().as_ref().map(|fb| fb.id);
    let renaming = *state.renaming.read() == Some(Target::Filebox);

    rsx! {
        if renaming {
            RenameInput {
                target: Target::Filebox,
                name: state.filebox.read().as_ref().map(|fb| fb.name.to_string()).unwrap_or_default(),
            }
        } else {
            select {
                class: "filebox-select",
                onchange: move |e| {
                    if let Ok(id) = e.value().parse() {
                        spawn(state.open(id));
                    }
                },
                for b in state.boxes.read().iter() {
                    option { key: "{b.id}", value: "{b.id}", selected: current == Some(b.id), "{b.name}" }
                }
            }
        }
    }
}

#[component]
fn Tab(target: Target, name: String, selected: bool, onselect: EventHandler) -> Element {
    let mut state = use_context::<AppState>();
    if *state.renaming.read() == Some(target) {
        return rsx! { RenameInput { target, name } };
    }
    let picked = matches!(target, Target::Item(item) if state.picked.read().contains(&item));
    let class = match (selected, picked) {
        (_, true) => "tab picked",
        (true, _) => "tab selected",
        _ => "tab",
    };
    let several = |m: Modifiers| m.ctrl() || m.meta();
    rsx! {
        button {
            class,
            onclick: move |e| match target {
                Target::Item(item) if several(e.modifiers()) => state.toggle_picked(item),
                _ => onselect.call(()),
            },
            ondoubleclick: move |e| {
                if !several(e.modifiers()) {
                    state.renaming.set(Some(target));
                }
            },
            oncontextmenu: move |e| {
                e.prevent_default();
                let p = e.client_coordinates();
                state.menu.set(Some(Menu { target, x: p.x, y: p.y }));
            },
            "{name}"
        }
    }
}

/// Edits a name. An item not named yet starts empty, with its default name greyed out;
/// leaving it empty keeps the default.
#[component]
fn RenameInput(target: Target, name: String) -> Element {
    let mut state = use_context::<AppState>();
    let unnamed = [NEW_FILEBOX, NEW_SECTION, NEW_FOLDER, NEW_PAGE].contains(&name.as_str());
    let placeholder = name.clone();
    let mut value = use_signal(|| if unnamed { String::new() } else { name });
    rsx! {
        input {
            class: "rename",
            placeholder,
            value: "{value}",
            onmounted: move |e| async move {
                _ = e.set_focus(true).await;
            },
            oninput: move |e| value.set(e.value()),
            onkeydown: move |e| match e.key() {
                Key::Enter => state.rename(target, &value.peek()),
                Key::Escape => state.renaming.set(None),
                _ => {}
            },
            onblur: move |_| state.rename(target, &value.peek()),
        }
    }
}

#[component]
fn ContextMenu() -> Element {
    let mut state = use_context::<AppState>();
    let Some(Menu { target, x, y }) = *state.menu.read() else {
        return rsx! {};
    };
    rsx! {
        div {
            class: "overlay",
            onclick: move |_| state.menu.set(None),
            oncontextmenu: move |e| {
                e.prevent_default();
                state.menu.set(None);
            },
        }
        div { class: "menu", style: "left: {x}px; top: {y}px;",
            button {
                onclick: move |_| {
                    state.menu.set(None);
                    state.renaming.set(Some(target));
                },
                "Rename"
            }
            if let Target::Item(item) = target {
                for (by, label) in move_labels(item) {
                    button {
                        disabled: !state.filebox.read().as_ref().is_some_and(|fb| fb.can_move(item, by)),
                        onclick: move |_| {
                            state.menu.set(None);
                            state.move_item(item, by);
                        },
                        "{label}"
                    }
                }
                button {
                    onclick: move |_| {
                        state.menu.set(None);
                        state.start_copying(item);
                    },
                    "Copy to..."
                }
            }
            button {
                onclick: move |_| {
                    state.menu.set(None);
                    state.deleting.set(Some(target));
                },
                "Delete"
            }
        }
    }
}

/// The menu's moves for an item: sections are tabs across, folders and pages are lists down.
fn move_labels(item: Item) -> [(isize, &'static str); 2] {
    match item {
        Item::Section(_) => [(-1, "Move left"), (1, "Move right")],
        Item::Folder(_) | Item::Page(_) => [(-1, "Move up"), (1, "Move down")],
    }
}

#[component]
fn ConfirmDelete() -> Element {
    let mut state = use_context::<AppState>();
    let Some(target) = *state.deleting.read() else {
        return rsx! {};
    };
    let name = state
        .filebox
        .read()
        .as_ref()
        .and_then(|fb| match target {
            Target::Filebox => Some(fb.name.to_string()),
            Target::Item(item) => fb.name_of(item).map(|n| n.to_string()),
        })
        .unwrap_or_default();
    rsx! {
        div { class: "overlay dim", onclick: move |_| state.deleting.set(None) }
        div { class: "dialog",
            p { "Delete \"{name}\" and everything in it?" }
            button { class: "danger", onclick: move |_| state.delete(target), "Delete" }
            button { onclick: move |_| state.deleting.set(None), "Cancel" }
        }
    }
}

/// Asks before a block is deleted.
#[component]
fn ConfirmDeleteBlock() -> Element {
    let mut state = use_context::<AppState>();
    let Some(id) = *state.deleting_block.read() else {
        return rsx! {};
    };
    rsx! {
        div { class: "overlay dim", onclick: move |_| state.deleting_block.set(None) }
        div {
            class: "dialog",
            tabindex: "-1",
            onmounted: move |e| async move {
                _ = e.set_focus(true).await;
            },
            onkeydown: move |e| {
                if e.key() == Key::Escape {
                    state.deleting_block.set(None);
                }
            },
            p { "Delete this block?" }
            button { class: "danger", onclick: move |_| state.delete_block(id), "Delete" }
            button { onclick: move |_| state.deleting_block.set(None), "Cancel" }
        }
    }
}

/// Ctrl+Z undoes and Ctrl+Y or Ctrl+Shift+Z redoes (Cmd on a Mac), except in boxes
/// whose own text they undo: names, search, and the Markdown view.
const UNDO_KEYS: &str = r#"
document.addEventListener('keydown', e => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
    const key = e.key.toLowerCase();
    const redo = key === 'y' || (key === 'z' && e.shiftKey);
    if (key !== 'z' && !redo) return;
    if (e.target instanceof Element && e.target.closest('.rename, .search, .markdown')) return;
    e.preventDefault();
    dioxus.send(redo);
}, true);
await new Promise(() => {});
"#;

fn use_undo_keys(mut state: AppState) {
    use_future(move || async move {
        let mut keys = document::eval(UNDO_KEYS);
        while let Ok(redo) = keys.recv::<bool>().await {
            if redo { state.redo() } else { state.undo() }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Block, Content, Filebox, Folder, Name, Page, Section, Table};
    use crate::store::Summary;
    use crate::store::fs::FsStore;
    use state::Selection;

    fn name(s: &str) -> Name {
        Name::new(s).unwrap()
    }

    fn sample() -> Filebox {
        let mut fb = Filebox::new(name("Work"));
        for (s, folders) in [("Projects", vec!["Alpha", "Beta"]), ("Admin", vec!["HR"])] {
            let mut section = Section::new(name(s));
            for f in folders {
                let mut folder = Folder::new(name(f));
                for p in ["One", "Two", "Three"] {
                    folder.pages.push(Page::new(name(&format!("{f} {p}"))));
                }
                section.folders.push(folder);
            }
            fb.sections.push(section);
        }
        fb
    }

    #[derive(Props, Clone, PartialEq)]
    struct RootProps {
        filebox: Filebox,
        selection: Selection,
        markdown: bool,
        renaming: Option<Target>,
        picked: Vec<Item>,
        menu: Option<Menu>,
        copying: Vec<Item>,
    }

    #[allow(non_snake_case)]
    fn Root(props: RootProps) -> Element {
        use_context_provider(|| {
            let state = AppState::new(FsStore::open(std::env::temp_dir()).unwrap());
            let mut boxes = state.boxes;
            boxes.set(vec![
                Summary {
                    id: props.filebox.id,
                    name: props.filebox.name.clone(),
                },
                Summary {
                    id: uuid::Uuid::new_v4(),
                    name: name("Zeta"),
                },
            ]);
            let mut selections = state.selections;
            selections.write().insert(props.filebox.id, props.selection);
            let mut filebox = state.filebox;
            filebox.set(Some(props.filebox.clone()));
            let mut markdown = state.markdown;
            markdown.set(props.markdown);
            let mut renaming = state.renaming;
            renaming.set(props.renaming);
            let mut picked = state.picked;
            picked.set(props.picked.clone());
            let mut menu = state.menu;
            menu.set(props.menu);
            let mut copying = state.copying;
            copying.set(props.copying.clone());
            state
        });
        rsx! { Shell {} }
    }

    fn render(filebox: Filebox, selection: Selection) -> String {
        render_mode(filebox, selection, false)
    }

    fn render_mode(filebox: Filebox, selection: Selection, markdown: bool) -> String {
        let mut dom = VirtualDom::new_with_props(
            Root,
            RootProps {
                filebox,
                selection,
                markdown,
                renaming: None,
                picked: Vec::new(),
                menu: None,
                copying: Vec::new(),
            },
        );
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    }

    fn render_renaming(filebox: Filebox, target: Target) -> String {
        let mut dom = VirtualDom::new_with_props(
            Root,
            RootProps {
                filebox,
                selection: Selection::default(),
                markdown: false,
                renaming: Some(target),
                picked: Vec::new(),
                menu: None,
                copying: Vec::new(),
            },
        );
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    }

    /// Asserts each needle appears exactly once, in the given order.
    fn assert_in_order(html: &str, needles: &[&str]) {
        let mut last = 0;
        for needle in needles {
            assert_eq!(html.matches(needle).count(), 1, "{needle} in {html}");
            let at = html.find(needle).unwrap();
            assert!(at > last, "{needle} out of order");
            last = at;
        }
    }

    #[test]
    fn shell_renders_layout_regions() {
        let html = render(sample(), Selection::default());
        for class in ["filebox-select", "sections", "folders", "pages", "page"] {
            assert!(
                html.contains(&format!("class=\"{class}\"")),
                "missing {class}"
            );
        }
        // Each column is followed by the edge that resizes it.
        assert_eq!(html.matches("class=\"resizer\"").count(), 2);
        assert!(html.contains("</nav><div class=\"resizer\""));
        assert!(html.contains("<div class=\"resizer\" title=\"Drag to resize\"></div><article"));
    }

    #[test]
    fn shell_lists_fileboxes_sections_folders_and_pages_in_order() {
        let html = render(sample(), Selection::default());
        assert_in_order(
            &html,
            &[
                ">Work</option>",
                ">Zeta</option>",
                ">Projects</button>",
                ">Admin</button>",
                ">Alpha</button>",
                ">Beta</button>",
                ">Alpha One</button>",
                ">Alpha Two</button>",
                ">Alpha Three</button>",
            ],
        );
        assert_eq!(html.matches("class=\"page-item\"").count(), 3);
        assert_eq!(html.matches("class=\"tab selected\"").count(), 3);
        assert!(html.contains("<h1>Alpha One</h1>"));
    }

    #[test]
    fn shell_shows_only_the_selected_section_and_folder() {
        let fb = sample();
        let selection = Selection {
            section: Some(fb.sections[0].id),
            folder: Some(fb.sections[0].folders[1].id),
            page: Some(fb.sections[0].folders[1].pages[2].id),
        };
        let html = render(fb, selection);
        assert!(!html.contains(">HR</button>"));
        assert!(!html.contains(">Alpha One</button>"));
        assert_in_order(&html, &[">Beta One</button>", ">Beta Three</button>"]);
        assert!(html.contains("<h1>Beta Three</h1>"));
    }

    #[test]
    fn page_renders_every_block_type() {
        let mut fb = sample();
        let mut table = Table::default();
        table.add_column();
        table.set(1, 2, "<b>cell</b> text");
        let mut code = Block::new(Content::Code {
            text: "let x = 1;".into(),
        });
        code.half_width = true;
        fb.sections[0].folders[0].pages[0].blocks = vec![
            Block::new(Content::Text {
                html: "<p><b>Bold</b> words</p>".into(),
            }),
            Block::new(Content::Table(table)),
            Block::new(Content::Image {
                attachment: uuid::Uuid::new_v4(),
                caption: "A caption".into(),
            }),
            Block::new(Content::File {
                attachment: uuid::Uuid::new_v4(),
                file_name: "report.pdf".into(),
            }),
            code,
        ];
        let html = render(fb, Selection::default());
        assert_in_order(
            &html,
            &[
                "<p><b>Bold</b> words</p>",
                "<b>cell</b> text</div>",
                "value=\"A caption\"",
                ">report.pdf</button>",
                "value=\"let x = 1;\"></textarea>",
            ],
        );
        assert_eq!(html.matches("contenteditable=\"true\"").count(), 1 + 6);
        assert_eq!(html.matches("<td>").count(), 6);
        assert_eq!(html.matches("class=\"block half\"").count(), 1);
        assert_eq!(html.matches("class=\"block\"").count(), 4);
    }

    #[test]
    fn page_has_a_print_button_next_to_markdown() {
        let html = render(sample(), Selection::default());
        assert!(
            html.contains(
                ">Markdown</button><button title=\"Print the page, or save it as a PDF\">Print</button>"
            ),
            "{html}"
        );
    }

    #[test]
    fn markdown_mode_shows_the_source_instead_of_the_blocks() {
        let mut fb = sample();
        fb.sections[0].folders[0].pages[0].blocks = vec![Block::new(Content::Text {
            html: "<p><b>Bold</b> words</p>".into(),
        })];
        let html = render_mode(fb, Selection::default(), true);
        assert!(html.contains("class=\"code markdown\""));
        assert!(html.contains("value=\"&#60;!-- block --&#62;\n**Bold** words"));
        assert!(!html.contains("contenteditable"));
        assert!(!html.contains("class=\"toolbar\""));
    }

    #[test]
    fn toolbar_has_icons_and_closed_dropdowns() {
        let html = render(sample(), Selection::default());
        for title in [
            "Bold",
            "Italic",
            "Underline",
            "Strikethrough",
            "Increase font size",
            "Decrease font size",
            "Text color",
            "Highlight",
            "Align left",
            "Align center",
            "Align right",
            "Bulleted list",
            "Numbered list",
            "Link",
            "Add text",
            "Add table",
            "Add image",
            "Add file",
            "Add code",
        ] {
            let button = format!("title=\"{title}\"");
            assert_eq!(html.matches(&button).count(), 1, "{title}");
        }
        assert_eq!(html.matches("<svg").count(), 15);
        assert_eq!(html.matches("aria-expanded=\"false\"").count(), 2);
        assert!(!html.contains("class=\"swatch\""));
    }

    #[test]
    fn top_bar_has_no_filebox_buttons() {
        let html = render(sample(), Selection::default());
        let start = html.find("<header").unwrap();
        let header = &html[start..html.find("</header>").unwrap()];
        // The section tabs, the new-section button, and search are all that is left.
        assert_eq!(header.matches("<select").count(), 1);
        assert_eq!(header.matches("<button").count(), 3);
        assert!(header.contains("title=\"New section\""));
        assert_eq!(header.matches("<input").count(), 1);
        assert!(header.contains("placeholder=\"Search all fileboxes\""));
    }

    #[test]
    fn new_items_are_named_from_empty_and_named_ones_keep_their_name() {
        let mut fb = sample();
        let named = Target::Item(Item::Section(fb.sections[0].id));
        let html = render_renaming(fb.clone(), named);
        assert!(html.contains("placeholder=\"Projects\" value=\"Projects\""));

        for new in [NEW_FILEBOX, NEW_SECTION, NEW_FOLDER, NEW_PAGE] {
            fb.sections[0].name = name(new);
            let html = render_renaming(fb.clone(), named);
            assert!(html.contains(&format!("placeholder=\"{new}\" value=\"\"")));
        }
    }

    fn render_copying(filebox: Filebox, menu: Option<Menu>, items: Vec<Item>) -> String {
        let mut dom = VirtualDom::new_with_props(
            Root,
            RootProps {
                filebox,
                selection: Selection::default(),
                markdown: false,
                renaming: None,
                picked: items.clone(),
                menu,
                copying: items,
            },
        );
        dom.rebuild_in_place();
        dioxus_ssr::render(&dom)
    }

    #[test]
    fn copying_is_offered_for_tabs_and_says_what_is_copied() {
        let fb = sample();
        let section = Item::Section(fb.sections[0].id);
        let folder = &fb.sections[0].folders[0];
        let menu = Menu {
            target: Target::Item(section),
            x: 0.0,
            y: 0.0,
        };
        let html = render_copying(fb.clone(), Some(menu), Vec::new());
        assert_in_order(
            &html,
            &[
                ">Rename<",
                ">Move left<",
                ">Move right<",
                ">Copy to...<",
                ">Delete<",
            ],
        );
        assert!(!html.contains("dialog") && !html.contains("picked"));

        let pages = [0, 1].map(|i| Item::Page(folder.pages[i].id)).to_vec();
        for (items, what) in [
            (vec![section], "Copy section &#34;Projects&#34; to:"),
            (
                vec![Item::Folder(folder.id)],
                "Copy folder &#34;Alpha&#34; to:",
            ),
            (vec![pages[0]], "Copy page &#34;Alpha One&#34; to:"),
            (pages, "Copy 2 pages to:"),
        ] {
            let picked = items.len();
            let html = render_copying(fb.clone(), None, items);
            assert!(html.contains(what), "{what} in {html}");
            assert_eq!(html.matches("picked").count(), picked);
        }
    }

    #[test]
    fn menu_offers_moves_and_greys_out_impossible_ones() {
        let fb = sample();
        let folders = &fb.sections[0].folders;
        let menu = |item| {
            Some(Menu {
                target: Target::Item(item),
                x: 0.0,
                y: 0.0,
            })
        };
        let first = |label: &str| format!("<button disabled=true>{label}</button>");
        for (item, up, down, greyed) in [
            (
                Item::Section(fb.sections[0].id),
                "Move left",
                "Move right",
                "Move left",
            ),
            (
                Item::Section(fb.sections[1].id),
                "Move left",
                "Move right",
                "Move right",
            ),
            (
                Item::Folder(folders[0].id),
                "Move up",
                "Move down",
                "Move up",
            ),
            (
                Item::Page(folders[0].pages[2].id),
                "Move up",
                "Move down",
                "Move down",
            ),
        ] {
            let html = render_copying(fb.clone(), menu(item), Vec::new());
            assert_in_order(&html, &[">Rename<", up, down, ">Copy to...<"]);
            assert_eq!(html.matches("disabled").count(), 1, "{html}");
            assert!(html.contains(&first(greyed)), "{greyed} in {html}");
        }
        let html = render_copying(
            fb.clone(),
            menu(Item::Page(folders[0].pages[1].id)),
            Vec::new(),
        );
        assert!(!html.contains("disabled"));
    }

    #[test]
    fn deleting_a_block_asks_first() {
        let mut fb = sample();
        let block = Block::new(Content::Text {
            html: "<p>Keep me</p>".into(),
        });
        let id = block.id;
        fb.sections[0].folders[0].pages[0].blocks = vec![block];

        #[allow(non_snake_case)]
        fn Asking(props: AskingProps) -> Element {
            use_context_provider(|| {
                let state = AppState::new(FsStore::open(std::env::temp_dir()).unwrap());
                let (mut filebox, mut deleting) = (state.filebox, state.deleting_block);
                filebox.set(Some(props.filebox.clone()));
                deleting.set(Some(props.block));
                state
            });
            rsx! { Shell {} }
        }
        #[derive(Props, Clone, PartialEq)]
        struct AskingProps {
            filebox: Filebox,
            block: uuid::Uuid,
        }
        let mut dom = VirtualDom::new_with_props(
            Asking,
            AskingProps {
                filebox: fb,
                block: id,
            },
        );
        dom.rebuild_in_place();
        let html = dioxus_ssr::render(&dom);
        assert_in_order(
            &html,
            &[
                "Keep me",
                "Delete this block?",
                "class=\"danger\">Delete<",
                ">Cancel<",
            ],
        );
    }
}
