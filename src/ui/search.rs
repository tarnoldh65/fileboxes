//! The search box and its list of results.

use dioxus::prelude::*;

use super::state::AppState;
use crate::search::Hit;

#[component]
pub fn Search() -> Element {
    let state = use_context::<AppState>();
    let mut phrase = use_signal(String::new);
    let mut hits = use_signal(|| None::<Vec<Hit>>);
    rsx! {
        div {
            class: "search",
            onkeydown: move |e| {
                if e.key() == Key::Escape {
                    hits.set(None);
                }
            },
            input {
                r#type: "search",
                placeholder: "Search all fileboxes",
                value: "{phrase}",
                oninput: move |e| phrase.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Enter {
                        spawn(async move { hits.set(state.search(phrase()).await) });
                    }
                },
            }
            if let Some(found) = hits.read().as_ref() {
                div { class: "overlay", onclick: move |_| hits.set(None) }
                div { class: "menu results",
                    if found.is_empty() {
                        div { class: "hint", "No matches" }
                    }
                    for hit in found.iter().cloned() {
                        button {
                            key: "{hit.filebox}{hit.page}",
                            onclick: {
                                let hit = hit.clone();
                                move |_| {
                                    hits.set(None);
                                    spawn(state.go_to(hit.clone()));
                                }
                            },
                            div { class: "path", "{hit.path}" }
                            div {
                                "{hit.before}"
                                mark { "{hit.found}" }
                                "{hit.after}"
                            }
                        }
                    }
                }
            }
        }
    }
}
