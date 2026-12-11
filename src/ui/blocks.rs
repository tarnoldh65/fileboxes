//! Page editor: the formatting toolbar and one component per block type.

use base64::{Engine, engine::general_purpose::STANDARD};
use dioxus::prelude::*;

use super::files::open_file;
use super::state::AppState;
use crate::markdown::{from_markdown, to_markdown};
use crate::model::{Block, Content, Id, Page, Table};
use crate::sanitize::sanitize;

#[component]
pub fn PageView(page: Page) -> Element {
    let mut state = use_context::<AppState>();
    let markdown = state.markdown;
    rsx! {
        div { class: "page-head",
            h1 { "{page.title}" }
            button {
                class: if markdown() { "selected" } else { "" },
                title: "Show the page's Markdown source",
                onclick: move |_| state.markdown.toggle(),
                "Markdown"
            }
        }
        if markdown() {
            MarkdownSource { blocks: page.blocks }
        } else {
            Toolbar {}
            div { class: "blocks",
                for block in page.blocks {
                    BlockView { key: "{block.id}", block }
                }
            }
        }
    }
}

/// The page as editable Markdown. Each edit replaces the page's blocks.
#[component]
fn MarkdownSource(blocks: Vec<Block>) -> Element {
    let mut state = use_context::<AppState>();
    // Keep the typed text: rebuilding it from the blocks would move the cursor.
    let mut text = use_signal(|| to_markdown(&blocks));
    rsx! {
        textarea {
            class: "code markdown",
            spellcheck: "false",
            value: "{text}",
            oninput: move |e| {
                let md = e.value();
                state.edit_page(|p| p.blocks = from_markdown(&md));
                text.set(md);
            },
        }
    }
}

/// Builds a script that runs a browser editing command on the current selection.
fn exec(command: &str, arg: &str, css: bool) -> String {
    format!(
        "document.execCommand('styleWithCSS', false, {css}); \
         document.execCommand('{command}', false, '{arg}');"
    )
}

type Colors = [(&'static str, &'static str)];

const TEXT_COLORS: &Colors = &[
    ("Black", "#222222"),
    ("Red", "#c00000"),
    ("Orange", "#d06000"),
    ("Green", "#008000"),
    ("Blue", "#0050c0"),
    ("Purple", "#8000a0"),
];

const HIGHLIGHTS: &Colors = &[
    ("Yellow", "#fff176"),
    ("Green", "#b9f6ca"),
    ("Blue", "#b3e5fc"),
    ("Pink", "#f8bbd0"),
    ("None", "transparent"),
];

/// Builds a script that moves the selection's font size by `step` through the
/// browser's sizes, 1 to 7.
fn resize(step: i8) -> String {
    format!(
        "const size = (Number(document.queryCommandValue('fontSize')) || 3) + {step}; \
         document.execCommand('styleWithCSS', false, true); \
         document.execCommand('fontSize', false, Math.min(7, Math.max(1, size)));"
    )
}

const LARGER: &str = "M3 19 9 5l6 14M5 14.5h8M16 8h6M19 5v6";
const SMALLER: &str = "M3 19 9 5l6 14M5 14.5h8M16 8h6";
const TEXT_COLOR: &str = "M6 18 12 4l6 14M8 13.5h8";
const HIGHLIGHT: &str =
    "m9 11-6 6v3h9l3-3M22 12l-4.6 4.6a2 2 0 0 1-2.8 0l-5.2-5.2a2 2 0 0 1 0-2.8L14 4";
const LEFT: &str = "M4 5h16M4 10h10M4 15h16M4 20h10";
const CENTER: &str = "M4 5h16M7 10h10M4 15h16M7 20h10";
const RIGHT: &str = "M4 5h16M10 10h10M4 15h16M10 20h10";
const BULLETS: &str = "M9 6h12M9 12h12M9 18h12M3.5 6h1M3.5 12h1M3.5 18h1";
const NUMBERS: &str = "M10 6h11M10 12h11M10 18h11M4 4h1v5M4 9h2M6 20H4c0-1 2-2 2-3s-1-1.5-2-1";
const LINK: &str = "M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.8 1.7M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.8-1.7";
const TEXT: &str = "M5 8V5h14v3M12 5v14M9 19h6";
const TABLE: &str = "M3 5h18v14H3zM3 10h18M3 14.5h18M12 5v14";
const IMAGE: &str = "M3 4h18v16H3zM3 17l5-5 4 4 3-3 6 5M15.5 8.5h.01";
const FILE: &str = "M14 3H6v18h12V7zM14 3v4h4M9 12h6M9 16h6";
const CODE: &str = "m8 6-6 6 6 6M16 6l6 6-6 6";

/// A line icon drawn from SVG path data on a 24 by 24 grid.
#[component]
fn Icon(d: &'static str) -> Element {
    rsx! {
        svg {
            width: "18",
            height: "18",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "2",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            path { d }
        }
    }
}

/// Formatting buttons for whichever text block has the cursor, then buttons that add a
/// block to the page.
#[component]
fn Toolbar() -> Element {
    let mut state = use_context::<AppState>();
    let link = "const url = prompt('Link URL'); \
                if (url) { document.execCommand('styleWithCSS', false, false); \
                document.execCommand('createLink', false, url); }";
    rsx! {
        div { class: "toolbar",
            Cmd { title: "Bold", script: exec("bold", "", false), b { "B" } }
            Cmd { title: "Italic", script: exec("italic", "", false), i { "I" } }
            Cmd { title: "Underline", script: exec("underline", "", false), u { "U" } }
            Cmd { title: "Strikethrough", script: exec("strikeThrough", "", false), s { "S" } }
            span { class: "sep" }
            Cmd { title: "Increase font size", script: resize(1), Icon { d: LARGER } }
            Cmd { title: "Decrease font size", script: resize(-1), Icon { d: SMALLER } }
            span { class: "sep" }
            ColorMenu { title: "Text color", command: "foreColor", colors: TEXT_COLORS, bar: "#c00000", d: TEXT_COLOR }
            ColorMenu { title: "Highlight", command: "hiliteColor", colors: HIGHLIGHTS, bar: "#fff176", d: HIGHLIGHT }
            span { class: "sep" }
            Cmd { title: "Align left", script: exec("justifyLeft", "", true), Icon { d: LEFT } }
            Cmd { title: "Align center", script: exec("justifyCenter", "", true), Icon { d: CENTER } }
            Cmd { title: "Align right", script: exec("justifyRight", "", true), Icon { d: RIGHT } }
            span { class: "sep" }
            Cmd { title: "Bulleted list", script: exec("insertUnorderedList", "", false), Icon { d: BULLETS } }
            Cmd { title: "Numbered list", script: exec("insertOrderedList", "", false), Icon { d: NUMBERS } }
            Cmd { title: "Link", script: link, Icon { d: LINK } }
            span { class: "sep" }
            button {
                title: "Add text",
                onclick: move |_| state.add_block(Content::Text { html: String::new() }),
                Icon { d: TEXT }
            }
            button {
                title: "Add table",
                onclick: move |_| state.add_block(Content::Table(Table::default())),
                Icon { d: TABLE }
            }
            label { title: "Add image",
                Icon { d: IMAGE }
                input {
                    r#type: "file",
                    accept: "image/*",
                    hidden: true,
                    onchange: move |e| {
                        for file in e.files() {
                            spawn(state.add_attachment(file, true));
                        }
                    },
                }
            }
            label { title: "Add file",
                Icon { d: FILE }
                input {
                    r#type: "file",
                    hidden: true,
                    onchange: move |e| {
                        for file in e.files() {
                            spawn(state.add_attachment(file, false));
                        }
                    },
                }
            }
            button {
                title: "Add code",
                onclick: move |_| state.add_block(Content::Code { text: String::new() }),
                Icon { d: CODE }
            }
        }
    }
}

/// A toolbar dropdown that applies a color. Like `Cmd`, every mouse down cancels the
/// default so the text block keeps its selection.
#[component]
fn ColorMenu(
    title: &'static str,
    command: &'static str,
    colors: &'static Colors,
    bar: &'static str,
    d: &'static str,
) -> Element {
    let mut open = use_signal(|| false);
    rsx! {
        div { class: "dropdown", onmousedown: move |e| e.prevent_default(),
            button { title, "aria-expanded": "{open}", onmousedown: move |_| open.toggle(),
                span { class: "color-icon", style: "border-color: {bar};", Icon { d } }
                "▾"
            }
            if open() {
                div { class: "overlay", onmousedown: move |_| open.set(false) }
                div { class: "menu",
                    for (name, color) in colors.iter().copied() {
                        button {
                            onmousedown: move |_| {
                                open.set(false);
                                document::eval(&exec(command, color, true));
                            },
                            span { class: "swatch", style: "background: {color};" }
                            "{name}"
                        }
                    }
                }
            }
        }
    }
}

/// A toolbar button. It acts on mouse down and cancels the default so the text block
/// keeps its focus and selection.
#[component]
fn Cmd(title: &'static str, script: String, children: Element) -> Element {
    rsx! {
        button {
            title,
            onmousedown: move |e| {
                e.prevent_default();
                document::eval(&script);
            },
            {children}
        }
    }
}

#[component]
fn BlockView(block: Block) -> Element {
    let mut state = use_context::<AppState>();
    let id = block.id;
    let half = block.half_width;
    rsx! {
        div { class: if half { "block half" } else { "block" },
            div { class: "block-tools",
                button { title: "Move up", onclick: move |_| state.move_block(id, -1), "↑" }
                button { title: "Move down", onclick: move |_| state.move_block(id, 1), "↓" }
                button {
                    onclick: move |_| state.edit_block(id, |b| b.half_width = !b.half_width),
                    if half { "Full width" } else { "Half width" }
                }
                button { title: "Delete block", onclick: move |_| state.delete_block(id), "Delete" }
            }
            match block.content {
                Content::Text { html } => rsx! { TextBlock { id, html } },
                Content::Table(table) => rsx! { TableBlock { id, table } },
                Content::Image { attachment, caption } => rsx! { ImageBlock { id, attachment, caption } },
                Content::File { attachment, file_name } => rsx! { FileBlock { attachment, file_name } },
                Content::Code { text } => rsx! { CodeBlock { id, text } },
            }
        }
    }
}

/// An editable rich-text area that the toolbar formats. Reports each change as
/// unsanitized HTML; callers sanitize before storing.
#[component]
fn RichText(
    dom_id: String,
    class: &'static str,
    html: String,
    onchange: EventHandler<String>,
) -> Element {
    // Set the HTML only once: replacing it while typing would move the cursor.
    let initial = use_hook(|| html);
    let script = format!("return document.getElementById('{dom_id}').innerHTML;");
    rsx! {
        div {
            id: "{dom_id}",
            class,
            contenteditable: "true",
            dangerous_inner_html: "{initial}",
            oninput: move |_| {
                let script = script.clone();
                async move {
                    if let Ok(html) = document::eval(&script).join::<String>().await {
                        onchange.call(html);
                    }
                }
            },
        }
    }
}

#[component]
fn TextBlock(id: Id, html: String) -> Element {
    let mut state = use_context::<AppState>();
    rsx! {
        RichText {
            dom_id: "block-{id}",
            class: "text",
            html,
            onchange: move |html: String| {
                let html = sanitize(&html);
                state.edit_block(id, |b| b.content = Content::Text { html });
            },
        }
    }
}

fn edit_table(mut state: AppState, id: Id, change: impl FnOnce(&mut Table)) {
    state.edit_block(id, |b| {
        if let Content::Table(table) = &mut b.content {
            change(table);
        }
    });
}

#[component]
fn TableBlock(id: Id, table: Table) -> Element {
    let state = use_context::<AppState>();
    rsx! {
        table { class: "grid",
            for (r, row) in table.cells.iter().enumerate() {
                tr {
                    for (c, cell) in row.iter().enumerate() {
                        td {
                            RichText {
                                dom_id: "cell-{id}-{r}-{c}",
                                class: "cell",
                                html: cell.clone(),
                                onchange: move |html: String| edit_table(state, id, |t| t.set(r, c, &html)),
                            }
                        }
                    }
                }
            }
        }
        div { class: "table-tools",
            button { onclick: move |_| edit_table(state, id, Table::add_row), "+ Row" }
            button { onclick: move |_| edit_table(state, id, Table::remove_row), "- Row" }
            button { onclick: move |_| edit_table(state, id, Table::add_column), "+ Column" }
            button { onclick: move |_| edit_table(state, id, Table::remove_column), "- Column" }
        }
    }
}

/// The MIME type of an image, from its first bytes. SVG has no magic number, so it is
/// the fallback.
fn image_mime(bytes: &[u8]) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "image/webp",
        [b'B', b'M', ..] => "image/bmp",
        _ => "image/svg+xml",
    }
}

fn image_url(bytes: &[u8]) -> String {
    format!(
        "data:{};base64,{}",
        image_mime(bytes),
        STANDARD.encode(bytes)
    )
}

#[component]
fn ImageBlock(id: Id, attachment: Id, caption: String) -> Element {
    let mut state = use_context::<AppState>();
    let src = use_resource(move || {
        let saving = state.saving.read().contains(&attachment);
        async move {
            if saving {
                return None;
            }
            state
                .get_attachment(attachment)
                .await
                .map(|b| image_url(&b))
        }
    });
    rsx! {
        figure { class: "image",
            if let Some(Some(url)) = &*src.read() {
                img { src: "{url}" }
            } else {
                div { class: "hint", "Loading image..." }
            }
            input {
                class: "caption",
                placeholder: "Caption",
                value: "{caption}",
                oninput: move |e| {
                    let value = e.value();
                    state.edit_block(id, |b| {
                        if let Content::Image { caption, .. } = &mut b.content {
                            *caption = value;
                        }
                    });
                },
            }
        }
    }
}

#[component]
fn FileBlock(attachment: Id, file_name: String) -> Element {
    let mut state = use_context::<AppState>();
    let name = file_name.clone();
    rsx! {
        button {
            class: "file",
            title: if cfg!(target_arch = "wasm32") { "Download" } else { "Open" },
            onclick: move |_| {
                let name = name.clone();
                spawn(async move {
                    if let Some(bytes) = state.get_attachment(attachment).await {
                        state.report(open_file(attachment, &name, &bytes));
                    }
                });
            },
            "{file_name}"
        }
    }
}

#[component]
fn CodeBlock(id: Id, text: String) -> Element {
    let mut state = use_context::<AppState>();
    let rows = text.lines().count().max(3) + 1;
    rsx! {
        textarea {
            class: "code",
            spellcheck: "false",
            rows: "{rows}",
            value: "{text}",
            oninput: move |e| {
                let text = e.value();
                state.edit_block(id, |b| b.content = Content::Code { text });
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_mime_detects_common_formats() {
        assert_eq!(image_mime(b"\x89PNG\r\n\x1a\n"), "image/png");
        assert_eq!(image_mime(b"\xFF\xD8\xFF\xE0"), "image/jpeg");
        assert_eq!(image_mime(b"GIF89a"), "image/gif");
        assert_eq!(image_mime(b"RIFF\0\0\0\0WEBPVP8 "), "image/webp");
        assert_eq!(image_mime(b"BM\0\0"), "image/bmp");
        assert_eq!(image_mime(b"<svg xmlns="), "image/svg+xml");
    }

    #[test]
    fn image_url_is_base64_data_url() {
        assert_eq!(image_url(b"GIF8"), "data:image/gif;base64,R0lGOA==");
    }

    #[test]
    fn resize_steps_the_font_size() {
        assert!(resize(1).contains("|| 3) + 1;"));
        assert!(resize(-1).contains("|| 3) + -1;"));
    }

    #[test]
    fn exec_builds_editing_script() {
        assert_eq!(
            exec("foreColor", "#c00000", true),
            "document.execCommand('styleWithCSS', false, true); \
             document.execCommand('foreColor', false, '#c00000');"
        );
    }
}
