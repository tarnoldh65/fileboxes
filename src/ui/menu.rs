//! The Filebox menu: part of the native menu bar on desktop, a dropdown on the web.

use dioxus::prelude::*;

use super::state::{AppState, Target};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    New,
    Rename,
    Import,
    ImportFolder,
    Export,
    Delete,
    #[cfg(not(target_arch = "wasm32"))]
    StorageFolder,
}

/// The menu's items in order, each with its label.
pub const ITEMS: &[(&str, Action)] = &[
    ("New", Action::New),
    ("Rename", Action::Rename),
    ("Import...", Action::Import),
    ("Import OneNote Folder...", Action::ImportFolder),
    ("Export", Action::Export),
    ("Delete", Action::Delete),
    #[cfg(not(target_arch = "wasm32"))]
    ("Storage Folder...", Action::StorageFolder),
];

pub fn run(mut state: AppState, action: Action) {
    let open = state.filebox.peek().is_some();
    match action {
        Action::New => _ = spawn(state.new_filebox()),
        Action::Rename if open => state.renaming.set(Some(Target::Filebox)),
        Action::Delete if open => state.deleting.set(Some(Target::Filebox)),
        // Rename and Delete need an open filebox.
        Action::Rename | Action::Delete => {}
        Action::Export => _ = spawn(state.export_filebox()),
        #[cfg(not(target_arch = "wasm32"))]
        Action::Import => _ = spawn(state.import_filebox()),
        #[cfg(not(target_arch = "wasm32"))]
        Action::ImportFolder => _ = spawn(state.import_onenote_folder()),
        #[cfg(not(target_arch = "wasm32"))]
        Action::StorageFolder => _ = spawn(state.choose_folder()),
        #[cfg(target_arch = "wasm32")]
        Action::Import => pick("import-file"),
        #[cfg(target_arch = "wasm32")]
        Action::ImportFolder => pick("import-folder"),
    }
}

/// Desktop: the whole menu bar. Dioxus cannot add to its default one, so this repeats
/// its Window, Edit, and Help menus after Filebox.
#[cfg(feature = "desktop")]
pub fn menu_bar() -> dioxus::desktop::muda::Menu {
    use dioxus::desktop::muda::{Menu, MenuItem, PredefinedMenuItem, Submenu};

    let filebox = Submenu::new("Filebox", true);
    for (label, _) in ITEMS {
        filebox
            .append(&MenuItem::with_id(*label, label, true, None))
            .expect("menu items can be added");
    }
    let window = Submenu::with_items(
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
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::quit(None),
        ],
    )
    .expect("menu items can be added");
    let edit = Submenu::with_items(
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(None),
            &PredefinedMenuItem::redo(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::select_all(None),
        ],
    )
    .expect("menu items can be added");
    let menu = Menu::with_items(&[&filebox, &window, &edit]).expect("menus can be added");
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

/// Desktop: runs the Filebox item picked in the menu bar.
#[cfg(feature = "desktop")]
pub fn use_menu_bar(state: AppState) {
    dioxus::desktop::use_muda_event_handler(move |event| {
        if let Some((_, action)) = ITEMS.iter().find(|(label, _)| event.id() == label) {
            run(state, *action);
        }
    });
}

/// Desktop: the menu is in the menu bar instead.
#[cfg(not(target_arch = "wasm32"))]
#[component]
pub fn FileboxMenu() -> Element {
    rsx! {}
}

/// Web: opens one of the file pickers. Clearing it first lets the same file be picked
/// again.
#[cfg(target_arch = "wasm32")]
fn pick(id: &str) {
    document::eval(&format!(
        "const input = document.getElementById('{id}'); input.value = ''; input.click();"
    ));
}

/// Web: a dropdown. The file pickers stay outside it, so closing it does not remove them
/// before a file is chosen.
#[cfg(target_arch = "wasm32")]
#[component]
pub fn FileboxMenu() -> Element {
    let state = use_context::<AppState>();
    let mut open = use_signal(|| false);
    rsx! {
        div { class: "dropdown",
            button { "aria-expanded": "{open}", onclick: move |_| open.toggle(), "Filebox ▾" }
            if open() {
                div { class: "overlay", onclick: move |_| open.set(false) }
                div { class: "menu",
                    for (label, action) in ITEMS.iter().copied() {
                        button {
                            onclick: move |_| {
                                open.set(false);
                                run(state, action);
                            },
                            "{label}"
                        }
                    }
                }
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
                ("Delete", Action::Delete),
                ("Storage Folder...", Action::StorageFolder),
            ]
        );
    }
}
