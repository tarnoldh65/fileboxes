# Fileboxes - Implementation Plan

Status: COMPLETE (approved 2026-11-08).

## Stack

- Rust 1.98, edition 2024, one crate.
- Dioxus 0.7.10 (latest stable; 0.8 is still alpha), with `desktop` and `web` features
  built from the same code. Desktop runs in a native webview; web is WASM.
- `serde` / `serde_json` for storage, `uuid` for ids, `zip` for export/import,
  `ammonia` to sanitize rich-text HTML, `rfd` for native file dialogs (desktop only),
  `web-sys` for browser storage and file upload/download (web only).
- Dev only: `tempfile` for filesystem tests.

## Data Model

```
Filebox  { id, name, sections: Vec<Section> }
Section  { id, name, folders: Vec<Folder> }
Folder   { id, name, pages: Vec<Page> }
Page     { id, title, blocks: Vec<Block> }
Block    { id, half_width, content: Content }
Content  = Text { html } | Table { rows: Vec<Vec<String>> }
         | Image { attachment, caption } | File { attachment, file_name }
         | Code { text }
```

- Text blocks hold sanitized HTML: bold, italic, underline, size, color, alignment,
  bullets and numbered lists, and links. Code is its own block type (monospace,
  whitespace preserved).
- Pages are a vertical list of blocks. Blocks can be added, deleted, and moved up or
  down, and each block can be full or half width, so two blocks can sit side by side.
- Attachments (images and files) are stored by id beside the filebox JSON, not inline.

## Storage

One `Store` trait with two backends that use the same layout:

```
<root>/<filebox-id>/filebox.json
<root>/<filebox-id>/attachments/<attachment-id>
```

- Desktop: a folder on disk (default `Documents/Fileboxes`, changeable). Pointing it at a
  OneDrive or Google Drive sync folder provides cloud storage with no API code.
- Web: the browser's Origin Private File System (OPFS).
- Export: one `.filebox` zip holding `filebox.json` plus `attachments/`. Import unzips it
  into the store; if that id already exists, it is imported as a copy with a new id.
- Saves happen automatically 1 second after the last edit.

## UI Layout

```
+------------------------------------------------------------+
| [Filebox v]  | Section A | Section B | + |                 |
+------+-------+---------------------------------------------+
|Folder| Pages | Page title                                  |
| tab  | list  | [B][I][U][size][color][align][list][link]   |
|Folder|       | blocks...                                   |
| tab  |       |                                             |
|  +   |   +   |                                             |
+------+-------+---------------------------------------------+
```

- Filebox dropdown includes New, Rename, Delete, Export, and Import.
- Sections, folders, and pages are created with `+`, renamed by double-click, and
  deleted from a right-click menu after a confirmation.

## Testing

- All model operations, serialization, sanitization, storage layout, and export/import
  live in plain Rust modules with no UI code and are unit tested.
- The filesystem backend is tested against `tempfile` directories.
- The UI is tested by rendering components to HTML with `dioxus-ssr` and checking
  structure (tabs, list, dropdown present with the right names).
- CPU limit: `.cargo/config.toml` sets `[build] jobs = 2` and
  `[env] RUST_TEST_THREADS = "2"`, so builds and tests use at most 2 cores. CI uses the
  same file.

## Phases

Every phase ends with `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
and `cargo test` (both feature sets) passing, plus one commit.

### Phase 1 - Scaffolding

- [x] Crate with Dioxus 0.7.10, `desktop` (default) and `web` features, `Dioxus.toml`.
- [x] `.gitignore`: keep the existing Rust entries and add `dist/` and `.dioxus/`.
- [x] `.cargo/config.toml` with the CPU limits above.
- [x] Module skeleton: `model`, `store` (`fs`, `opfs`), `archive`, `sanitize`, `ui`.
- [x] GitHub Actions `ci.yml`: fmt, clippy, and tests on push and pull request.
- [x] README: one line on what it is, plus build, run, and test commands.

Success criteria:
- [x] `dx serve --platform desktop` and `dx serve --platform web` both show an empty shell.
- [x] `cargo test` runs a placeholder test with 2 test threads.
- [x] CI passes on GitHub.

### Phase 2 - Data model

- [x] Structs and `Block` enum per the Data Model section.
- [x] Operations: create, rename, delete, and reorder at every level. (Moving pages
      and folders between parents was built here and removed in Phase 8: no UI used it.)

Success criteria (unit tests):
- [x] Each operation changes only its target (siblings and order are preserved).
- [x] Deleting a section removes its folders and pages; ids stay unique.
- [x] JSON round-trip of a filebox with every block type is lossless.
- [x] Empty names are rejected; nothing else is validated.

### Phase 3 - Storage

- [x] `Store` trait: list, load, save, delete filebox; put and get attachment.
- [x] Filesystem backend, plus a small config file that remembers the root folder.
- [x] Saving deletes attachments no block references, so deleting a block frees its
      attachment.

Success criteria (unit tests):
- [x] Save, then load, returns an equal filebox; on-disk layout matches the spec.
- [x] Attachments round-trip byte for byte; unused ones are removed on save.
- [x] Listing returns every filebox in the root folder by name.

### Phase 4 - Navigation UI

- [x] Filebox dropdown, section tabs on top, folder tabs on the side, page list panel.
- [x] Create, rename, and delete at every level from the UI; selection persists while
      switching between fileboxes.
- [x] Debounced autosave (1 second after the last edit).
- [x] Desktop: choose the storage folder with a folder picker, saved to the config file.

Success criteria:
- [x] SSR tests: the rendered shell has the dropdown with all filebox names, one tab per
      section and folder, and one list item per page, in order.
- [x] Manual: create a filebox with 2 sections, 3 folders, and 5 pages; restart; all of
      it is still there.

### Phase 5 - Page editing

- [x] Text block: `contenteditable` with a toolbar (bold, italic, underline, size, color,
      alignment, bullets, numbered list, link). HTML is sanitized with
      `ammonia` on save.
- [x] Table block: add/remove rows and columns, edit cells.
- [x] Image block: pick a file, display it inline, edit the caption.
- [x] File block: pick any file; click to open (desktop) or download (web).
- [x] Code block: monospace text area that preserves whitespace.
- [x] Add, delete, and move blocks up and down; toggle full or half width.
- [x] Desktop: save immediately when the window closes, so recent edits are not lost.

Success criteria:
- [x] Unit tests: the sanitizer keeps every supported format and strips `<script>`,
      event handlers, and `javascript:` links; table row/column edits keep the grid
      rectangular.
- [x] Manual: a page with every block type and every text format survives a restart
      unchanged.

### Phase 6 - Export and import

- [x] Export a filebox to `.filebox` (zip); import from `.filebox`.

Success criteria (unit tests):
- [x] Export, then import into an empty store, gives an equal filebox and identical
      attachment bytes.
- [x] Importing over an existing id creates a copy with a new id and the same content.
- [x] Manual (desktop): export a filebox with attachments, import it back, and the copy
      opens with the same pages, images, and files.

### Phase 7 - Web build and GitHub Pages

- [x] OPFS backend implementing `Store`.
- [x] Browser export (download) and import (file upload).
- [x] `deploy.yml`: on push to `main`, build with `dx bundle --platform web --release`
      using base path `/fileboxes`, then deploy to GitHub Pages.

Success criteria:
- [x] Pushing to `main` publishes the app at `https://tarnoldh65.github.io/fileboxes/`.
- [x] Manual: in Chrome, Edge, and Firefox, data persists across reloads, and
      export/import works.
- [x] Manual: an export from desktop imports on web, and the reverse.
- [x] The OPFS backend passes the same storage test suite (run with
      `wasm-bindgen-test` in headless Chrome in CI).

### Phase 8 - Finish

- [x] Final README pass (build, run, test, deploy, where data is stored).
- [x] Remove anything unused.

Success criteria:
- [x] Every checkbox above is checked, and CI and deploy are green on `main`.

## Enhancements

Status: COMPLETE (approved 2026-11-14).

Decisions (2026-11-14): pages become Markdown files at `pages/<page-id>.md`; editing
stays WYSIWYG, plus a Markdown source view; color, size, alignment, and underline are
stored as inline HTML inside the Markdown.

New libraries: `pulldown-cmark` 0.13.6 (Markdown to HTML, with tables) and `htmd` 0.5.6
(HTML to Markdown). Both are pure Rust and build for the web.

### Page Markdown format

~~~
<!-- block -->
Some **bold** and <span style="color:#c00000">red</span> text.

- a bullet

<!-- block half -->
| Name | Notes |
| --- | --- |
| **Alpha** | first<br>second |

<!-- block -->
![A caption](../attachments/5d1e...aa)

<!-- block -->
[report.pdf](../attachments/9b7c...04)

<!-- block half -->
```rust
let x = 1;
```
~~~

- A `<!-- block -->` or `<!-- block half -->` comment starts each block, so block
  boundaries and widths survive. Viewers do not show the comments.
- Text blocks are Markdown, with inline HTML only for color, size, alignment, and underline.
- Tables are pipe tables. Markdown tables need a header row, so the first row becomes the
  header (shown bold in the app too). Line breaks inside a cell become `<br>`.
- Images and files link to `../attachments/<id>`, so the links work relative to the page file.
- Code blocks are fenced blocks.
- A file with no block comments (for example, written by another tool) loads as one
  text block.

### Phase 9 - Formatting in table cells

- [x] Each table cell becomes a small rich-text area. The existing toolbar formats
      whichever cell has the cursor, with the same buttons as text blocks.
- [x] Cell HTML is sanitized the same way as text blocks.
- [x] Existing plain-text cells are escaped as HTML on load, so `<` and `&` stay as typed.

Success criteria:
- [x] Unit tests: cell HTML is sanitized; old plain-text cells load escaped; table
      row/column edits still keep the grid rectangular.
- [x] SSR test: cells render as editable areas containing their formatted HTML.
- [x] Manual: format cell text with every toolbar button; restart; the formatting is kept.

### Phase 10 - Markdown page storage

- [x] `markdown` module: page blocks to Markdown and back, per the format above. Text
      from the Markdown side is sanitized like editor input.
- [x] `filebox.json` keeps only structure (ids, names, order); page content moves to
      `pages/<page-id>.md` in both stores. Only pages that changed are rewritten, and
      saving deletes the files of deleted pages.
- [x] Old `filebox.json` files with blocks inside still load; the next save moves the
      blocks to `.md` files.
- [x] `.filebox` export and import include `pages/`.

Success criteria:
- [x] Unit tests: every block type and every text format survives page -> Markdown ->
      page; converting twice gives the same Markdown; a file without block comments
      loads as one text block; `<script>` and `javascript:` links in Markdown are stripped.
- [x] Shared storage suite (desktop and browser): pages survive a reload from a second
      store on the same storage, including edits and deleted pages. Browser suite
      passes in CI.
- [x] Desktop store tests: page files land at `pages/<id>.md`; unchanged pages are not
      rewritten; deleting a page removes its file; an old-format `filebox.json` loads
      and is migrated on save. An old-format `.filebox` archive imports.
- [x] Manual: a page opened in VS Code or on GitHub reads as normal Markdown, with
      images and file links pointing at the attachments.

### Phase 11 - Markdown source view

- [x] A "Markdown" toggle on each page swaps the blocks for a text area holding the
      page's Markdown. Edits there update the page; toggling back shows the result in
      the normal editor.

Success criteria:
- [x] Unit test: editing the Markdown (adding a block, changing a table cell, changing
      text formatting) produces the expected blocks.
- [x] SSR test: with the toggle on, the page shows the Markdown text area instead of
      the blocks.
- [x] Manual: switch back and forth while editing; nothing is lost, and the result
      survives a restart.

## OneNote import

Status: COMPLETE (approved 2026-11-23).

Decisions (2026-11-23): the mapping below is approved; `.one` section files are imported
too; OneNote files stay out of the repo and are tested locally.

Import a OneNote notebook exported as a `.onepkg` file (OneNote desktop: File > Export >
Notebook > OneNote Package), or a single `.one` section file, as a new filebox with its
attachments. Import only; there is no export back to OneNote.

New library: `onenote_parser` 2.1.0 (MPL-2.0, pure Rust) with the `onepkg` feature and
default features off. It reads the OneNote desktop file format inside the package,
including text formatting, tables, images, and attached files. Checked against
`Notebook_Export.onepkg`: it reads both sections and every page, including bold
runs, links, the image, and the 5x5 table. It also builds for the web.

### Mapping

| OneNote | Fileboxes |
| --- | --- |
| Notebook (`.onepkg`) | New filebox, named after the file |
| Section group | Section (nested groups are flattened, named `Group / Subgroup`) |
| Section outside any group | Folder inside a section named after the notebook |
| Section inside a group | Folder in that group's section |
| Single section (`.one`) | New filebox named after the file, with one section and one folder, both named after the OneNote section |
| Page and subpage | Page, in OneNote order (subpage nesting is lost) |
| Page text container | Text block. Containers are ordered top to bottom, then left to right |
| Bold, italic, underline, strikethrough, font color, font size, alignment | The same formatting in the text block |
| Heading styles (Heading 1-6) | Headings |
| Bulleted and numbered lists, with nesting | Lists |
| Links | Links |
| Table | Table block, with formatted cells |
| Image | Image block. The attachment holds the image; its alt text becomes the caption |
| Attached file | File block. The attachment holds the file |
| Highlight color | The same highlight in the text block (added in Phase 14) |
| Ink, page position and size | Not imported |

Empty paragraphs are dropped (paragraphs are already separated). Leading spaces are
kept, so indented lines keep their indent. Text that only looks like code (for example,
pasted commands) stays text.

### Testing without OneNote files in the repo

The parser's types can only be built by reading a real OneNote file, so the module is
split in two:
- A thin walk over the parsed notebook that produces simple values: a tree of
  groups, sections, and pages, and per page a list of paragraphs (text runs with their
  formatting, list level, heading level, alignment), tables, images, and files.
- Pure functions that turn those values into the filebox, blocks, and HTML. These hold
  all the mapping rules and are unit tested in CI with hand-built values.

The walk is tested locally against your own files: ignored tests read
`Notebook_Export.onepkg` and `.one` files from the repo root and run with
`cargo test -- --ignored`. CI skips them. `.gitignore` excludes `*.onepkg`, `*.one`, and
`*.onetoc2`.

### Phase 12 - OneNote import

- [x] `onenote` module: turns `.onepkg` or `.one` bytes into a filebox plus its
      attachment bytes, per the mapping above, split as described under Testing. All
      converted text is sanitized like editor input.
- [x] Import accepts `.filebox`, `.onepkg`, and `.one` files, chosen by file extension. A
      OneNote import stores the attachments, saves the filebox, and opens it, like
      a `.filebox` import.
- [x] `.gitignore` excludes OneNote files.
- [x] Found while testing: paragraph text of only dashes (`---`) or starting with `1)`
      was saved unescaped and came back as a rule or a numbered list. The Markdown
      writer now escapes both.

Success criteria:
- [x] Unit tests (CI, hand-built values): groups, sections, and pages land in the
      sections, folders, and pages the mapping gives, in order, including nested groups
      and a single `.one` section; each formatting type, heading, nested list, and link
      becomes the expected HTML; tables keep their cells; images and files become blocks
      pointing at attachments with the original bytes; text containers are ordered by
      position.
- [x] Unit tests: a file that is not OneNote gives an error; importing the same notebook
      twice gives two separate fileboxes.
- [x] Local tests (ignored in CI) on `Notebook_Export.onepkg` and a `.one` file
      extracted from it: section, folder, and page names match; the Weather image bytes
      and the 5x5 table come through; an imported notebook reloads from the store with
      the same pages and Markdown.
- [x] Desktop and web builds succeed, and clippy is clean for both.
- [x] Manual: import `Notebook_Export.onepkg` and a `.one` file on desktop and on the web.
      All sections and pages appear, including the Weather image and table, and they
      survive a restart.

### Phase 13 - Import an open OneNote notebook folder

Status: COMPLETE (approved 2026-12-07).

A notebook that OneNote desktop keeps open on disk is a folder: `Open Notebook.onetoc2`
(the table of contents, which sets the section order), one `.one` file per section,
a subfolder with its own `.onetoc2` per section group, and `OneNote_RecycleBin`. It
imports as a new filebox named after the folder, with the same mapping as a `.onepkg`.
The parser already reads this layout, including section groups, and skips the recycle
bin.

- [x] `onenote` reads a notebook from a list of `(relative path, bytes)` files: an
      in-memory file system serves them to the parser, which starts from the top-level
      `.onetoc2`. A folder with no `.onetoc2` gives an error.
- [x] Desktop: an "Import OneNote folder" button opens a folder picker (as Storage
      folder does) and reads every file under the chosen folder.
- [x] Web: an "Import OneNote folder" button uses the browser's folder picker, which
      gives every file with its path inside the folder.
- [x] Sections the parser cannot read are skipped, and the import reports how many
      were skipped instead of failing. The parser only reports this for sections at
      the top of the notebook; a bad section inside a section group is left out
      without a count. `.onepkg` imports report skipped sections the same way.

Success criteria:
- [x] Unit tests (CI): the in-memory file system lists folders and files and reads
      files by relative path, including in subfolders; a folder without a `.onetoc2`
      gives an error; the filebox is named after the folder.
- [x] Local test (ignored in CI) on a notebook folder in the project folder
      (git-ignored): section, folder, and page names and order match the `.onepkg`
      import of the same notebook. The test folder is `Notebook_Export`, the
      extracted package; it has no section group, so section groups are covered by
      the unit tests and the manual check.
- [x] Desktop and web builds succeed, and clippy is clean for both.
- [x] Manual: import an open notebook folder on desktop and on the web; all sections
      (and section groups) and pages appear and survive a restart.

## Toolbar

### Phase 14 - Better formatting toolbar

Status: COMPLETE (approved 2026-12-09).

Toolbar order: **B** *I* U S | A+ A- | text color, highlight | left, center, right |
bullets, numbers | link. Icons are inline SVG, so there is no new library, and every
button keeps its tooltip.

- [x] Icons replace the words for alignment, lists, and link. B, I, and U stay letters.
- [x] Increase and decrease font size icons replace Small, Normal, Large, and Huge. Each
      click moves the selection one step through the browser's seven sizes.
- [x] Strikethrough button. The saved Markdown already keeps it.
- [x] Text color dropdown: one button opens the six existing colors.
- [x] Highlight dropdown: yellow, green, blue, pink, and None. The sanitizer now keeps
      `background-color`, which it strips today.
- [x] OneNote imports keep highlighting (Phase 12 dropped it).
- [x] Dropdowns keep the text selection, and close after a choice or a click elsewhere.

Success criteria:
- [x] Unit tests: highlight and strikethrough survive sanitizing and the page -> Markdown
      -> page round trip, in text and in table cells; other style properties are still
      stripped.
- [x] SSR test: the toolbar has every button with its tooltip, icons instead of words,
      and both dropdowns start closed.
- [x] Desktop and web builds succeed, and clippy is clean for both.
- [x] Manual, desktop and web: every button works on selected text in a text block and in
      a table cell; a dropdown does not lose the selection; formatting survives a restart.

### Phase 15 - Filebox menu

Status: COMPLETE.

A Filebox menu replaces the filebox buttons in the top bar, which keeps only the filebox
dropdown, the section tabs, and their `+`.

| Menu item | Desktop | Web |
| --- | --- | --- |
| New, Rename, Export, Delete | Yes | Yes |
| Import... (`.filebox`, `.onepkg`, `.one`) | Yes | Yes |
| Import OneNote Folder... | Yes | Yes |
| Storage Folder... | Yes | No (as today) |

- [x] Desktop: Filebox is a native menu to the left of Window. Dioxus cannot add to its
      default menu bar, so the app builds the whole bar, with Window, Edit, and (in
      development) Help unchanged.
- [x] Web: there is no native menu bar, so a Filebox dropdown sits to the left of the
      filebox dropdown.
- [x] Desktop import uses the system file dialog, since a native menu cannot hold the
      browser's file input.
- [x] Rename, Export, and Delete do nothing when no filebox is open. Delete still asks for
      confirmation.
- [x] The top bar's filebox buttons and the filebox `...` menu are removed. Right-click
      menus on sections, folders, and pages stay.

Success criteria:
- [x] SSR test: the top bar has the filebox dropdown, section tabs, and new-section `+`,
      and none of the old filebox buttons.
- [x] Unit test: every menu item maps to its action.
- [x] Browser check: each web menu item works, and the menu closes after a choice or a
      click elsewhere.
- [x] Desktop and web builds succeed, and clippy is clean for both.
- [x] Manual, desktop: Filebox is left of Window, every item works, and the Window and Edit
      menus still work.

## Search

### Phase 16 - Search all fileboxes

Status: COMPLETE (approved 2026-12-10).

A search box at the right end of the top bar. Pressing Enter lists the matching pages in
every filebox; clicking a result opens that page. No new library and no stored index:
each search reads the saved fileboxes, so results are never out of date.

- [x] Matches the typed word or phrase exactly as typed, ignoring case. It also matches
      inside words, so `plan` finds `planning`.
- [x] Searches page titles, text, tables, code, image captions, and attached file names.
      It does not look inside attached files.
- [x] A phrase matches even when part of it is bold, colored, or linked, but not across
      separate paragraphs or table cells.
- [x] One result per matching page: `Filebox > Section > Folder > Page`, and the text
      around the first match with the match highlighted. Says so when nothing matches.
- [x] Clicking a result saves the current filebox, then opens the result's filebox,
      section, folder, and page, and closes the list. Escape or a click elsewhere also
      closes it.
- [x] A filebox that cannot be read shows an error, and the rest are still searched.
- [x] Found while testing: on desktop, a page file that could not be read loaded as an
      empty page, which the next save wrote over it. Opening that filebox now fails with
      an error instead.

Success criteria:
- [x] Unit tests: matches ignore case; every kind of content is found; a phrase is found
      across formatting but not across paragraphs or cells; HTML tags and style names are
      never matched; `&`, `<`, and accented letters work; a page with several matches gives
      one result; long text is cut around the match.
- [x] Unit test: searching two stored fileboxes finds pages in both, with the right paths.
- [x] Browser check: a result in another filebox opens the right page; edits made just
      before searching are found; no match, Escape, and clicking elsewhere work.
- [x] Desktop and web builds succeed, and clippy is clean for both.
- [x] Manual, desktop and web: search your own fileboxes and open some results.

## Copying

### Phase 17 - Copy pages, folders, and sections

Status: COMPLETE.

Right-click a page, folder, or section and choose Copy to. A dialog lists the places it
can go, in every filebox; clicking one makes the copy there.

| Copying | Goes into | Listed as |
| --- | --- | --- |
| Pages | A folder | `Filebox > Section > Folder` |
| Folders, with their pages | A section | `Filebox > Section` |
| Sections, with their folders and pages | A filebox | `Filebox` |

- [x] Ctrl+click (Cmd+click on a Mac) selects several pages of a folder, folders of a
      section, or sections of a filebox. Selected tabs are highlighted. Copy to on a
      selected tab copies all of them, in the order they appear; on any other tab it
      copies just that one. A plain click or opening another page clears the selection.
- [x] Right-click menu: Rename, Copy to..., Delete. Rename and Delete still act on the one
      item clicked.
- [x] The dialog says what is being copied and stays open after a copy, showing where it
      went, so the same items can go to several places. Close, Escape, or a click outside
      ends it. You stay on the page you were on.
- [x] Copies go at the end of the destination and are independent: editing or deleting
      one does not change the other. Images and attached files are copied too.
- [x] A copy whose name is already used there gets ` (copy)` added.
- [x] If an attachment cannot be read, nothing is copied and an error is shown.

Success criteria:
- [x] Unit tests: pages, folders, and sections copy with all their contents and new ids;
      several copy in order; names in use get ` (copy)`.
- [x] Unit tests on two stored fileboxes: a copy arrives with its attachments; deleting
      the original leaves the copy whole; a missing attachment leaves the destination
      unchanged; copying within one filebox works.
- [x] SSR test: the menu offers Copy to, and the dialog lists the right places for a page,
      a folder, and a section.
- [x] Browser check: select several, copy within a filebox and to another, reload, and
      find the copies with their images.
- [x] Desktop and web builds succeed, and clippy is clean for both.
- [x] Manual, desktop and web: copy your own pages, folders, and sections.

## Display

### Phase 18 - Light, dark, and system display modes

Status: COMPLETE.

A View menu with Light, Dark, and System, the current one checked. System follows the
computer's setting, as it changes, and is the default.

- [x] Desktop: View is a native menu between Filebox and Window. Web: a View dropdown next
      to Filebox.
- [x] The choice is remembered on each device, for all fileboxes.
- [x] Everything in the window has a dark look: tabs, pages, toolbar, tables, code,
      menus, dialogs, and search results. On desktop, the title bar too. The Windows menu
      bar keeps the Windows look.
- [x] Colored text stays readable in dark mode: it is shown lighter, keeping its hue, and
      highlighted text is shown dark on its highlight. This is only how it is drawn; the
      saved page does not change.
- [x] Images keep their own colors.

Success criteria:
- [x] Unit test: each View item maps to its mode.
- [x] Browser check, light and dark: plain text, all six text colors, and text on all four
      highlights reach a contrast of at least 4.5 to 1 in dark mode; System follows a
      change of the computer's setting; the choice survives a reload; pages are saved the
      same in both modes.
- [x] Desktop check: the View menu switches modes and the choice survives a restart.
- [x] Desktop and web builds succeed, and clippy is clean for both.
- [x] Manual, desktop and web: look through your own pages in both modes.

## Order and reopening

### Phase 19 - Move sections, folders, and pages

Status: COMPLETE.

The right-click menu moves the item one place at a time, within the list it is in.

| Right-click on | Menu adds |
| --- | --- |
| A section tab | Move left, Move right |
| A folder tab | Move up, Move down |
| A page | Move up, Move down |

- [x] The menu becomes: Rename, Move up/left, Move down/right, Copy to..., Delete.
- [x] A move that is not possible, such as moving the first folder up, is greyed out.
- [x] Moving acts on the one item clicked, like Rename, and does not change which page is
      open. The new order is saved like any other edit.
- [x] Block moves (the arrows on a block) use the same code.

Success criteria:
- [x] Unit tests: a section, folder, and page each move both ways and keep everything
      inside them; a move past either end changes nothing; other items keep their order.
- [x] SSR test: the menu offers the right move names for a section, a folder, and a page,
      with the impossible one greyed out.
- [x] Browser check: reorder sections, folders, and pages, reload, and the order stays.
- [x] Desktop and web builds succeed, and clippy is clean for both.
- [x] Manual, desktop and web: reorder your own sections, folders, and pages.

### Phase 20 - Reopen the last page

Status: COMPLETE.

The app opens on the page that was showing when it was last closed: the same filebox,
section, folder, and page.

- [x] Each change of filebox or page is remembered on the device, in the browser's
      storage, like the display mode and column widths.
- [x] If the remembered page was deleted, the app falls back as it does now within the
      filebox: the first section, folder, or page. If the filebox is gone, it opens the
      first filebox, as it does today.

Success criteria:
- [x] Unit test: the remembered ids are read back the same; text that is missing or not
      valid gives nothing.
- [x] Browser check: open a page in a second filebox, reload, and land on it; delete it,
      reload, and land on the first page of its folder.
- [x] Desktop check: close on a page and reopen on it.
- [x] Desktop and web builds succeed, and clippy is clean for both.

## Dropping documents

### Phase 21 - Drop documents, spreadsheets, and PDFs onto a page

Status: COMPLETE.

Drag a file from the computer onto the open page, and its contents become blocks on that
page that can be edited like any other. The Image and File buttons stay as they are.

| Dropped file | Becomes |
| --- | --- |
| Word (`.docx`), OpenDocument text (`.odt`) | Text blocks, keeping formatting; a table block for each table; an image block for each picture, where it sits in the text |
| Excel (`.xlsx`), OpenDocument spreadsheet (`.ods`) | For each sheet with data, a heading with the sheet's name and a table block; then image blocks for its pictures |
| CSV (`.csv`) | One table block |
| PDF (`.pdf`) | For each page, a text block of its text, then image blocks for its pictures |

Google Docs and Sheets come in the same way after File > Download as `.docx`, `.odt`,
`.xlsx`, `.ods`, or `.csv`. The shortcut files Google Drive for desktop shows (`.gdoc`,
`.gsheet`) hold only a link, not the document, so dropping one gives an error saying to
download it first.

- [x] While a file is dragged over the page, the page is outlined. Dropping adds the
      blocks at the end of the page, like the Add buttons. Several files dropped together
      are added in the order given.
- [x] Word and OpenDocument text: bold, italic, underline, strikethrough, color,
      highlight, size, links, Heading 1 to 6, alignment, and bulleted and numbered lists
      with their nesting. Text between two tables or pictures goes in one text block.
      Headers and footers, footnotes, and comments are not brought over.
- [x] Spreadsheets: cells show their values as last calculated; formulas and cell
      formatting are not brought over. Empty sheets are skipped. An `.ods` file's
      pictures come after all its sheets, since the file does not say which sheet holds
      them.
- [x] PDF: text, page by page. A table in a PDF comes in as lines of text. A PDF with
      neither text nor pictures gives an error saying so.
- [x] Pictures: PNG, JPEG, GIF, BMP, WebP, and SVG are brought over as they are. PDF
      pictures stored as plain RGB or grayscale pixels are saved as PNG. Pictures the
      browser cannot show (such as EMF, WMF, TIFF, CMYK, or JPEG 2000) are left out,
      and a message says how many were left out of which file.
- [x] Any other file type, or a file that cannot be read, shows an error naming the file;
      the page is not changed.
- [x] The OneNote importer's paragraph, run, and table conversion moves to its own module
      and is shared with Word and OpenDocument text, so formatting comes in the same way
      from all three.
- [x] New crates: `roxmltree` 0.21.3 (reads Word and OpenDocument XML, with the `zip`
      already used), `calamine` 0.40.0 with its `picture` and `dates` features (dates show as dates, not serial numbers) (Excel and
      OpenDocument spreadsheets), `csv` 1.4.0, `pdf-extract` 0.12.1 (PDF text), `lopdf`
      0.42 (PDF pictures; the version `pdf-extract` uses, so there is one copy, not the
      newest 0.48), and `png` 0.18.1 (saving PDF pixels as PNG). All build for the web.
- [x] README: one line on dropping files.

Success criteria (test files are built in the tests, none are added to the repository):
- [x] Unit tests, Word and OpenDocument text: formatting, headings, alignment, nested
      bullets and numbers, links, a table, and a picture between paragraphs come out as
      the expected blocks, with the picture's bytes attached.
- [x] Unit tests, spreadsheets: an `.xlsx` with two sheets and a picture gives two headed
      tables with their values and the picture after its sheet; an empty sheet is
      skipped; an `.ods` gives its tables.
- [x] Unit tests, CSV: quoted fields with commas, quotes, and line breaks come out as the
      right cells; short rows are padded.
- [x] Unit tests, PDF: two pages give their text in order; a JPEG picture is kept as is
      and an RGB picture becomes a PNG; a PDF with nothing in it gives an error.
- [x] Unit tests: an unknown extension and a damaged file each give an error naming the
      file; a picture the browser cannot show is left out and counted; the OneNote tests
      still pass unchanged.
- [x] Browser check: drop one file of each kind on a page; the blocks and pictures
      appear, and they are still there after a reload.
- [x] Desktop check: drop each kind of file on a page.
- [x] Desktop and web builds succeed, and clippy is clean for both.
- [x] Manual, desktop and web: drop your own documents, including ones downloaded from
      Google Docs and Sheets.

## Pasting

### Phase 22 - Paste web pages and formatted documents as blocks

Status: COMPLETE.

Pasting formatted content (copied from a web page, Word, Google Docs, or anything else
that puts HTML on the clipboard) turns it into Markdown, the format pages are saved in,
and then into blocks: text, tables, code, and pictures, with its links kept.

| Pasted | Becomes |
| --- | --- |
| Paragraphs, headings, lists, quotes, links, bold, italic, and the like | Text blocks |
| A table | A table block |
| Preformatted code | A code block |
| A picture | An image block, its alt text as the caption |

- [x] Where it goes: with the cursor in a text block, content that is only text goes in
      at the cursor, cleaned up. Content with tables, pictures, or code becomes new
      blocks right after the block the cursor is in, or at the end of the page when the
      cursor is in no block. Text between them becomes text blocks.
- [x] Unchanged: pasting plain text, and pasting into a table cell, code block,
      caption, page title, name box, search box, or the Markdown view.
- [x] Clean-up: scripts, styles, forms, and inline SVG icons are dropped. Google Docs'
      wrapper that marks everything bold, Word's hidden markup, and empty paragraphs are
      dropped. Bold, italic, and underline set by style (as Google Docs and Word do)
      are kept as bold, italic, and underline. Color, highlight, size, and alignment
      are kept as typed pages keep them.
- [x] Pictures are stored with the page like any other image:
      - pictures inside the pasted content (`data:` addresses) are used as they are;
      - desktop: web pictures are downloaded by the app on a background thread, so
        the window does not freeze; local pictures (`file:` addresses, as Word puts in
        what it copies) are read from disk;
      - web: pictures are downloaded through the browser, which only works for sites
        that allow it; local pictures cannot be read.
      A picture that cannot be had, or that the browser cannot show, becomes a link to
      it, and a message says how many pictures became links.
- [x] HTML-to-Markdown uses `htmd` and Markdown-to-blocks uses `pulldown-cmark`, both
      already used for saving pages. New crate, desktop only: `ureq` 3.6.0 (downloads). Also named directly, already built
      as part of other crates: `markup5ever_rcdom` 0.38 (`htmd`'s page tree, for tables)
      and `futures-channel` 0.3 (handing a download back from its thread).
- [x] README: one line on pasting.

Success criteria:
- [x] Unit tests, conversion: a sample web page with headings, nested lists, a link, a
      table, code, and pictures gives the expected blocks in order; Google Docs and Word
      samples keep bold, italic, underline, and links without everything turning bold;
      scripts, styles, and icons are dropped.
- [x] Unit tests, pictures: `data:` pictures are decoded; addresses are sorted into web,
      local, and unusable; a picture that cannot be had becomes a link and is counted.
- [x] Unit test: content that is only text is told apart from content with tables,
      pictures, or code.
- [x] Browser check: paste a sample page with text, a table, code, and a picture after a
      block, and text alone at the cursor; the blocks appear and survive a reload.
- [x] Desktop check: paste part of a real web page, and something copied from Word.
- [x] Desktop and web builds succeed, and clippy is clean for both.
- [x] Manual, desktop and web: paste from your own web pages and documents.

## Printing

### Phase 23 - Print a page or save it as PDF

Status: APPROVED.

Print the open page, or save it as a PDF file, from the system's print dialog. The
dialog lists the printers and a PDF choice ("Save as PDF" or "Microsoft Print to PDF"),
so one Print command covers both. The desktop window and the browser both use the same
print dialog, so desktop and web work the same way.

- [x] A Print button next to the Markdown button on the page, and Print Page... in the
      Filebox menu (the native menu on desktop, the dropdown on the web). Ctrl+P (Cmd+P
      on a Mac) prints the same way.
- [x] Printing is only the page: its title, then its blocks, laid out as on screen
      (half-width blocks side by side). The top bar, the folder and page columns, the
      toolbar, block and table buttons, and the Markdown and Print buttons are left out.
- [x] Always light: dark text on white, even in dark mode. Colored text and highlights
      print in their saved colors.
- [x] Long pages run over several sheets. A picture, a table row, or a short block is
      not split across two sheets where it fits on one.
- [x] Code blocks wrap long lines and print in full. Captions print as plain text; empty
      captions are left out.
- [x] If the Markdown view is on, printing switches back to the page first, so the
      formatted page is printed.
- [x] No new crates: the layout is a print stylesheet, and Print opens the dialog.
- [x] README: one line on printing.

Success criteria:
- [x] Unit test: Print Page... is in the Filebox menu and runs the print action.
- [x] SSR test: the page has a Print button next to the Markdown button.
- [x] Browser check: print a page with text, a table, a picture, half-width blocks, and a
      long code line to PDF, in light and dark mode; the PDF has only the page, in light
      colors, with nothing cut off.
- [x] Desktop check: Print opens the dialog; print to a printer and to PDF.
- [x] Desktop and web builds succeed, and clippy is clean for both.
- [x] Manual, desktop and web: print your own pages.

## Undo and menus

### Phase 24 - Undo history, block delete warning, and menu order

Status: APPROVED.

Undo and Redo work on everything done to the open filebox, not just the text being
typed: deleted, added, and moved blocks, pages, folders, and sections come back, as do
renames, pastes, dropped files, and copies made within the filebox.

- [x] History: each change to the open filebox is a step, kept in memory, up to 100
      steps. Typing in one block is one step until you pause for a second or move to
      another block. A new change after an undo drops the steps that were undone.
- [x] Undo goes back one step and Redo forward one, showing the page the step changed,
      so you see what came back. Each step is saved like any other edit.
- [x] Ctrl+Z undoes, and Ctrl+Y or Ctrl+Shift+Z redoes (Cmd on a Mac), anywhere on the
      page, including while typing in a block, table cell, caption, or code. Inside a
      name box, the search box, and the Markdown view, they undo that box's text as now.
- [x] Not in the history, as each has its own confirmation or is outside the filebox:
      deleting, creating, or importing a whole filebox, switching fileboxes, and copies
      sent to another filebox. Switching fileboxes starts a new history.
- [x] Pictures come back with their blocks: attachments no longer used are kept on disk
      until the filebox is next opened, then removed, instead of on every save.
- [x] Deleting a block asks first, like deleting a page: "Delete this block?" with Delete
      and Cancel. Escape or a click outside cancels.
- [x] Menus, desktop: Filebox, Edit, View, Window. Edit has Undo and Redo, then Cut,
      Copy, Paste, and Select All. Exit is the last Filebox item; it saves and closes the
      app like closing the window. Window keeps Close and drops Quit.
- [x] Menus, web: an Edit dropdown with Undo and Redo between Filebox and View.
- [x] No new crates. README: one line on undo.

Success criteria:
- [x] Unit tests, history: steps undo and redo in order; typing in one block coalesces
      into one step, and a pause or another block starts a new one; a change after undo
      drops the redo steps; the history stops at 100 steps; undo with nothing to undo
      changes nothing.
- [x] Unit test, storage: saving keeps unused attachments; opening the filebox removes
      them.
- [x] Unit tests, menus: the desktop menu order is Filebox, Edit, View, Window, Help;
      Exit ends the Filebox items; Window has no Quit; Edit starts with Undo and Redo.
      (Checked by menu ids: Windows cannot read a menu's text back without a window.)
- [x] SSR test: deleting a block shows the confirmation, and the block stays until Delete.
- [x] Browser check: delete a block with a picture, a page, and a folder, then undo each
      and redo it; type, undo, and redo text; reload after an undo, and the undone state
      is what was saved.
- [ ] Desktop check: the menu order, Exit saves and closes, Edit > Undo and Ctrl+Z bring
      back a deleted block.
- [x] Desktop and web builds succeed, and clippy is clean for both.
- [ ] Manual, desktop and web: undo and redo your own changes.
