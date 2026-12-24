//! The Filebox and View menus: in the native menu bar on desktop, dropdowns on the web.

use dioxus::prelude::*;

#[cfg(any(feature = "desktop", target_arch = "wasm32"))]
use super::display::{self, MODES};
use super::state::{AppState, Target};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    New,
    Rename,
    Import,
    ImportFolder,
    Export,
    Print,
    Delete,
    #[cfg(not(target_arch = "wasm32"))]
    StorageFolder,
    #[cfg(feature = "desktop")]
    Exit,
}

/// The menu's items in order, each with its label.
pub const ITEMS: &[(&str, Action)] = &[
    ("New", Action::New),
    ("Rename", Action::Rename),
    ("Import...", Action::Import),
    ("Import OneNote Folder...", Action::ImportFolder),
    ("Export", Action::Export),
    ("Print Page...", Action::Print),
    ("Delete", Action::Delete),
    #[cfg(not(target_arch = "wasm32"))]
    ("Storage Folder...", Action::StorageFolder),
    #[cfg(feature = "desktop")]
    ("Exit", Action::Exit),
];

/// The Edit menu's own items; on desktop, Cut, Copy, Paste, and Select All follow.
pub const EDIT: [&str; 2] = ["Undo", "Redo"];

pub fn edit(mut state: AppState, label: &str) {
    match label {
        "Undo" => state.undo(),
        _ => state.redo(),
    }
}

pub fn run(mut state: AppState, action: Action) {
    let open = state.filebox.peek().is_some();
    match action {
        Action::New => _ = spawn(state.new_filebox()),
        Action::Rename if open => state.renaming.set(Some(Target::Filebox)),
        Action::Delete if open => state.deleting.set(Some(Target::Filebox)),
        // Rename and Delete need an open filebox.
        Action::Rename | Action::Delete => {}
        Action::Export => _ = spawn(state.export_filebox()),
        Action::Print => state.print(),
        #[cfg(not(target_arch = "wasm32"))]
        Action::Import => _ = spawn(state.import_filebox()),
        #[cfg(not(target_arch = "wasm32"))]
        Action::ImportFolder => _ = spawn(state.import_onenote_folder()),
        #[cfg(not(target_arch = "wasm32"))]
        Action::StorageFolder => _ = spawn(state.choose_folder()),
        // Saves first, as closing the window does.
        #[cfg(feature = "desktop")]
        Action::Exit => {
            state.flush_blocking();
            dioxus::desktop::window().close();
        }
        #[cfg(target_arch = "wasm32")]
        Action::Import => pick("import-file"),
        #[cfg(target_arch = "wasm32")]
        Action::ImportFolder => pick("import-folder"),
    }
}

#[cfg(feature = "desktop")]
thread_local! {
    /// Desktop: the View menu's items, in the order of `MODES`.
    static VIEW: std::cell::RefCell<Vec<dioxus::desktop::muda::CheckMenuItem>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Desktop: checks one View item and unchecks the others.
#[cfg(feature = "desktop")]
pub fn check(current: display::Mode) {
    VIEW.with_borrow(|items| {
        for (item, (_, mode)) in items.iter().zip(MODES) {
            item.set_checked(mode == current);
        }
    });
}

/// Desktop: the whole menu bar. Dioxus cannot add to its default one, so this repeats
/// its Window, Edit, and Help menus after Filebox and View.
#[cfg(feature = "desktop")]
pub fn menu_bar() -> dioxus::desktop::muda::Menu {
    use dioxus::desktop::muda::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};

    let filebox = Submenu::with_id("Filebox", "Filebox", true);
    for (label, action) in ITEMS {
        #[cfg(feature = "desktop")]
        if *action == Action::Exit {
            filebox
                .append(&PredefinedMenuItem::separator())
                .expect("menu items can be added");
        }
        let shortcut =
            (*action == Action::Print).then(|| "CmdOrCtrl+P".parse().expect("shortcut parses"));
        filebox
            .append(&MenuItem::with_id(*label, label, true, shortcut))
            .expect("menu items can be added");
    }
    let view = Submenu::with_id("View", "View", true);
    for (label, _) in MODES {
        let item = CheckMenuItem::with_id(label, label, true, false, None);
        view.append(&item).expect("menu items can be added");
        VIEW.with_borrow_mut(|items| items.push(item));
    }
    let window = Submenu::with_id_and_items(
        "Window",
        "Window",
        true,
        &[
            &PredefinedMenuItem::fullscreen(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(None),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &PredefinedMenuItem::maximize(None),
            &PredefinedMenuItem::minimize(None),
            &PredefinedMenuItem::close_window(None),
        ],
    )
    .expect("menu items can be added");
    let [undo, redo] = EDIT.map(|label| MenuItem::with_id(label, label, true, None));
    let edit = Submenu::with_id_and_items(
        "Edit",
        "Edit",
        true,
        &[
            &undo,
            &redo,
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::select_all(None),
        ],
    )
    .expect("menu items can be added");
    let menu = Menu::with_items(&[&filebox, &edit, &view, &window]).expect("menus can be added");
    if cfg!(debug_assertions) {
        // Dioxus handles these two by id.
        let help = Submenu::with_items(
            "Help",
            true,
            &[
                &MenuItem::with_id(
                    "dioxus-toggle-dev-tools",
                    "Toggle Developer Tools",
                    true,
                    None,
                ),
                &MenuItem::with_id(
                    "dioxus-float-top",
                    "Float on Top (dev mode only)",
                    true,
                    None,
                ),
            ],
        )
        .expect("menu items can be added");
        menu.append(&help).expect("menus can be added");
    }
    menu
}

/// Desktop: runs the Filebox or View item picked in the menu bar.
#[cfg(feature = "desktop")]
pub fn use_menu_bar(state: AppState) {
    dioxus::desktop::use_muda_event_handler(move |event| {
        if let Some((_, action)) = ITEMS.iter().find(|(label, _)| event.id() == label) {
            run(state, *action);
        }
        if let Some(label) = EDIT.iter().find(|label| event.id() == *label) {
            edit(state, label);
        }
        if let Some(mode) = display::mode(&event.id().0) {
            display::choose(state, mode);
            // Clicking a checked item unchecks it, even when the mode stays the same.
            check(mode);
        }
    });
}

/// Desktop: the menus are in the menu bar instead.
#[cfg(not(target_arch = "wasm32"))]
#[component]
pub fn FileboxMenu() -> Element {
    rsx! {}
}

#[cfg(not(target_arch = "wasm32"))]
#[component]
pub fn EditMenu() -> Element {
    rsx! {}
}

/// Web: Undo and Redo.
#[cfg(target_arch = "wasm32")]
#[component]
pub fn EditMenu() -> Element {
    let state = use_context::<AppState>();
    rsx! {
        Dropdown {
            label: "Edit",
            items: EDIT.map(String::from).to_vec(),
            onpick: move |i: usize| edit(state, EDIT[i]),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[component]
pub fn ViewMenu() -> Element {
    rsx! {}
}

/// Web: a menu that calls `onpick` with the position of the item picked.
#[cfg(target_arch = "wasm32")]
#[component]
fn Dropdown(label: &'static str, items: Vec<String>, onpick: EventHandler<usize>) -> Element {
    let mut open = use_signal(|| false);
    rsx! {
        div { class: "dropdown",
            button { "aria-expanded": "{open}", onclick: move |_| open.toggle(), "{label} ▾" }
            if open() {
                div { class: "overlay", onclick: move |_| open.set(false) }
                div { class: "menu",
                    for (i, item) in items.into_iter().enumerate() {
                        button {
                            onclick: move |_| {
                                open.set(false);
                                onpick.call(i);
                            },
                            "{item}"
                        }
                    }
                }
            }
        }
    }
}

/// Web: the View menu, with the current mode checked.
#[cfg(target_arch = "wasm32")]
#[component]
pub fn ViewMenu() -> Element {
    let state = use_context::<AppState>();
    let current = (state.mode)();
    let items = MODES.map(|(label, mode)| {
        let mark = if mode == current { "✓" } else { "\u{2003}" };
        format!("{mark} {label}")
    });
    rsx! {
        Dropdown {
            label: "View",
            items: items.to_vec(),
            onpick: move |i: usize| display::choose(state, MODES[i].1),
        }
    }
}

/// Web: opens one of the file pickers. Clearing it first lets the same file be picked
/// again.
#[cfg(target_arch = "wasm32")]
fn pick(id: &str) {
    document::eval(&format!(
        "const input = document.getElementById('{id}'); input.value = ''; input.click();"
    ));
}

/// Web: the Filebox menu. The file pickers stay outside the dropdown, so closing it does
/// not remove them before a file is chosen.
#[cfg(target_arch = "wasm32")]
#[component]
pub fn FileboxMenu() -> Element {
    let state = use_context::<AppState>();
    rsx! {
        Dropdown {
            label: "Filebox",
            items: ITEMS.iter().map(|(label, _)| label.to_string()).collect::<Vec<_>>(),
            onpick: move |i: usize| run(state, ITEMS[i].1),
        }
        input {
            id: "import-file",
            r#type: "file",
            accept: ".filebox,.onepkg,.one",
            hidden: true,
            onchange: move |e| {
                for file in e.files() {
                    spawn(state.import_filebox(file));
                }
            },
        }
        input {
            id: "import-folder",
            r#type: "file",
            directory: true,
            hidden: true,
            onchange: move |e| { spawn(state.import_onenote_folder(e.files())); },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_items_map_to_their_actions() {
        assert_eq!(
            ITEMS,
            [
                ("New", Action::New),
                ("Rename", Action::Rename),
                ("Import...", Action::Import),
                ("Import OneNote Folder...", Action::ImportFolder),
                ("Export", Action::Export),
                ("Print Page...", Action::Print),
                ("Delete", Action::Delete),
                ("Storage Folder...", Action::StorageFolder),
                ("Exit", Action::Exit),
            ]
        );
    }

    /// By id: a menu's text cannot be read back on Windows without a window.
    #[test]
    fn menu_bar_order_and_items() {
        use dioxus::desktop::muda::MenuItemKind;
        let menus = menu_bar().items();
        let ids: Vec<String> = menus.iter().map(|m| m.id().0.clone()).collect();
        assert_eq!(ids[..4], ["Filebox", "Edit", "View", "Window"]);
        let items = |i: usize| match &menus[i] {
            MenuItemKind::Submenu(m) => m
                .items()
                .iter()
                .map(|m| m.id().0.clone())
                .collect::<Vec<_>>(),
            _ => panic!("not a menu"),
        };
        assert_eq!(items(0).last().map(String::as_str), Some("Exit"));
        assert_eq!(items(1)[..2], EDIT);
        // Full screen, a separator, Hide, Hide Others, Show All, Maximize, Minimize, Close.
        assert_eq!(items(3).len(), 8);
    }
}
