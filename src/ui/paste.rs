//! Pasting HTML onto the page: the browser hands over the clipboard's HTML, and pasted
//! pictures are fetched so they can be stored with the page.

use dioxus::prelude::*;
use serde::Deserialize;

use super::state::AppState;
use crate::paste::{Source, source};

/// Catches pastes of HTML on the open page, except into table cells, code, captions,
/// and other plain-text boxes, and hands them to [`AppState::paste`].
const LISTENER: &str = r#"
document.addEventListener('paste', e => {
    const target = e.target instanceof Element ? e.target : e.target.parentElement;
    if (!document.querySelector('article.page .blocks')) return;
    if (target !== document.body && !target.closest('article.page')) return;
    if (target.closest('input, textarea, .grid, .code, .caption, .markdown')) return;
    const html = e.clipboardData?.getData('text/html');
    if (!html) return;
    e.preventDefault();
    const text = target.closest('.text');
    const block = text?.id?.startsWith('block-') ? text.id.slice(6) : '';
    dioxus.send({ html, block, in_text: !!text });
});
await new Promise(() => {});
"#;

#[derive(Deserialize)]
struct Pasted {
    html: String,
    /// The text block with the cursor, or empty.
    block: String,
    in_text: bool,
}

pub fn use_paste(state: AppState) {
    use_future(move || async move {
        let mut listener = document::eval(LISTENER);
        while let Ok(pasted) = listener.recv::<Pasted>().await {
            spawn(state.paste(pasted.html, pasted.block.parse().ok(), pasted.in_text));
        }
    });
}

/// A pasted picture's bytes, or `None` if it cannot be had.
pub async fn picture(url: &str) -> Option<Vec<u8>> {
    match source(url) {
        Source::Data(bytes) => Some(bytes),
        Source::Web(url) => download(url).await,
        Source::Local(path) => local(&path),
        Source::Unusable => None,
    }
}

/// Desktop: the app downloads the picture itself, on a thread of its own so the window
/// does not freeze.
#[cfg(not(target_arch = "wasm32"))]
async fn download(url: String) -> Option<Vec<u8>> {
    let (sender, receiver) = futures_channel::oneshot::channel();
    std::thread::spawn(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(30)))
            .build()
            .into();
        let bytes = agent
            .get(&url)
            .call()
            .ok()
            .and_then(|mut response| response.body_mut().read_to_vec().ok());
        _ = sender.send(bytes);
    });
    receiver.await.ok().flatten()
}

#[cfg(not(target_arch = "wasm32"))]
fn local(path: &str) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

/// Web: the browser downloads the picture, which works only for sites that allow it.
#[cfg(target_arch = "wasm32")]
async fn download(url: String) -> Option<Vec<u8>> {
    use base64::Engine;
    let fetch = document::eval(
        "const url = await dioxus.recv(); \
         const response = await fetch(url); \
         if (!response.ok) return ''; \
         const bytes = new Uint8Array(await response.arrayBuffer()); \
         let text = ''; \
         for (let i = 0; i < bytes.length; i += 32768) \
             text += String.fromCharCode(...bytes.subarray(i, i + 32768)); \
         return btoa(text);",
    );
    fetch.send(url).ok()?;
    let encoded = fetch.join::<String>().await.ok()?;
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()
        .filter(|b| !b.is_empty())
}

/// Web: the browser cannot read files on the computer.
#[cfg(target_arch = "wasm32")]
fn local(_: &str) -> Option<Vec<u8>> {
    None
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest of a png";

    #[test]
    fn desktop_downloads_web_pictures_and_reads_local_ones() {
        // One request, answered by a server on this computer.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            _ = stream.read(&mut request).unwrap();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                PNG.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(PNG).unwrap();
        });
        let url = format!("http://{address}/a.png");
        assert_eq!(pollster::block_on(picture(&url)), Some(PNG.to_vec()));
        server.join().unwrap();

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip image.png");
        std::fs::write(&path, PNG).unwrap();
        let url = format!("file:///{}", path.display().to_string().replace(' ', "%20"));
        assert_eq!(pollster::block_on(picture(&url)), Some(PNG.to_vec()));

        assert_eq!(
            pollster::block_on(picture("http://127.0.0.1:1/none.png")),
            None
        );
        assert_eq!(
            pollster::block_on(picture("file:///no/such/file.png")),
            None
        );
    }
}
