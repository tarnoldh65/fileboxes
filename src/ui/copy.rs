//! The dialog that asks where to copy pages, folders, or sections.

use dioxus::prelude::*;

use super::state::AppState;
use crate::model::Item;

#[component]
pub fn CopyDialog() -> Element {
    let state = use_context::<AppState>();
    let items = state.copying.read().clone();
    rsx! {
        if !items.is_empty() {
            Places { items }
        }
    }
}

#[component]
fn Places(items: Vec<Item>) -> Element {
    let mut state = use_context::<AppState>();
    let first = items[0];
    let places = use_resource(move || state.places(first));
    let mut copied_to = use_signal(|| None::<String>);
    let kind = match first {
        Item::Section(_) => "section",
        Item::Folder(_) => "folder",
        Item::Page(_) => "page",
    };
    let what = if items.len() > 1 {
        format!("{} {kind}s", items.len())
    } else {
        let filebox = state.filebox.read();
        let name = filebox.as_ref().and_then(|fb| fb.name_of(first));
        format!(
            "{kind} \"{}\"",
            name.map(|n| n.as_str()).unwrap_or_default()
        )
    };
    rsx! {
        div { class: "overlay dim", onclick: move |_| state.copying.set(Vec::new()) }
        div {
            class: "dialog copy",
            tabindex: "-1",
            onmounted: move |e| async move {
                _ = e.set_focus(true).await;
            },
            onkeydown: move |e| {
                if e.key() == Key::Escape {
                    state.copying.set(Vec::new());
                }
            },
            p { "Copy {what} to:" }
            div { class: "places",
                match places.read().as_ref() {
                    None => rsx! { div { class: "hint", "Loading..." } },
                    Some(places) if places.is_empty() => rsx! { div { class: "hint", "There is nowhere to copy to yet." } },
                    Some(places) => rsx! {
                        for place in places.iter().cloned() {
                            button {
                                key: "{place.filebox}{place.id}",
                                onclick: {
                                    let (items, place) = (items.clone(), place.clone());
                                    move |_| {
                                        let (items, place) = (items.clone(), place.clone());
                                        async move {
                                            copied_to.set(None);
                                            if state.copy_to(&items, &place).await {
                                                copied_to.set(Some(place.path));
                                            }
                                        }
                                    }
                                },
                                "{place.path}"
                            }
                        }
                    },
                }
            }
            p {
                button { onclick: move |_| state.copying.set(Vec::new()), "Close" }
                if let Some(path) = copied_to.read().as_ref() {
                    "Copied to {path}"
                }
            }
        }
    }
}
