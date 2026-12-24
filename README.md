# fileboxes

Organize notes into fileboxes, sections, folders, and pages. Runs on desktop and on the web at https://tarnoldh65.github.io/fileboxes/.

## Data

- Desktop: `Documents/Fileboxes` (or `~/Fileboxes` without a Documents folder). Change it with Filebox > Storage Folder; a OneDrive or Google Drive folder syncs your fileboxes.
- Web: the browser's private storage for the site.
- Drop a Word, OpenDocument, Excel, CSV, or PDF file (`.docx`, `.odt`, `.xlsx`, `.ods`, `.csv`, `.pdf`) onto a page to turn its text, tables, and pictures into blocks. Google Docs and Sheets work once downloaded in one of those formats.
- Paste from a web page, Word, or Google Docs to turn it into blocks: text at the cursor, and tables, code, and pictures as new blocks. The desktop app downloads pasted pictures; the web app can only download them from sites that allow it, and other pictures become links.
- Print a page, or save it as a PDF, with the Print button on the page, Filebox > Print Page..., or Ctrl+P.
- Edit > Undo and Redo (Ctrl+Z, Ctrl+Y) go back and forward through up to 100 changes to the open filebox, including deleted blocks, pages, folders, and sections.
- Each page is a Markdown file in `<filebox>/pages/`. The Markdown button on a page edits that source in the app.
- Move fileboxes between devices with Export and Import in the Filebox menu (`.filebox` files).
- Import also reads OneNote notebooks (`.onepkg`, from OneNote: File > Export > Notebook > OneNote Package) and sections (`.one`) as new fileboxes. Import OneNote Folder reads a notebook that OneNote desktop keeps open on this computer (the folder holding `Open Notebook.onetoc2`).

## Develop

Requires Rust and the Dioxus CLI (`cargo install dioxus-cli@0.7.10 --locked`).

```
dx serve --platform desktop
dx serve --platform web
dx bundle --platform desktop --release
cargo test
```

OneNote tests that need real files are ignored by default. Put `Notebook_Export.onepkg`, `Weather.one` (a section from it), and a `Notebook_Export` folder (the package's files, extracted) in the project folder and run `cargo test -- --ignored`. OneNote files are git-ignored.

`dx bundle` writes the desktop installer under `target/dx/fileboxes/bundle/`.

Browser storage tests need `wasm-bindgen-cli` (same version as `wasm-bindgen` in `Cargo.lock`) and chromedriver:

```
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner cargo test --target wasm32-unknown-unknown --no-default-features --features web --test opfs_store
```

Pushes to `main` deploy the web app to GitHub Pages.
