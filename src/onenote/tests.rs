use pollster::block_on;

use super::*;
use crate::model::Content;
use crate::store::fs::FsStore;

fn run(text: &str) -> Run {
    Run {
        text: text.into(),
        ..Run::default()
    }
}

fn para(runs: Vec<Run>) -> Paragraph {
    Paragraph {
        runs,
        ..Paragraph::default()
    }
}

fn text_item(text: &str) -> Item {
    Item::Paragraph(para(vec![run(text)]))
}

fn container(x: f32, y: f32, items: Vec<Item>) -> Container {
    Container { x, y, items }
}

fn section(name: &str, pages: &[&str]) -> Entry {
    Entry::Section {
        name: name.into(),
        pages: pages
            .iter()
            .map(|t| NotePage {
                title: t.to_string(),
                containers: vec![container(0.0, 0.0, vec![text_item(t)])],
            })
            .collect(),
    }
}

fn group(name: &str, entries: Vec<Entry>) -> Entry {
    Entry::Group {
        name: name.into(),
        entries,
    }
}

type Attachments = Vec<(Id, Vec<u8>)>;

/// The blocks and attachments of a single converted page.
fn blocks_of(containers: Vec<Container>) -> (Vec<Block>, Attachments) {
    let entries = vec![Entry::Section {
        name: "S".into(),
        pages: vec![NotePage {
            title: "P".into(),
            containers,
        }],
    }];
    let mut converted = convert("N", entries);
    let page = converted.filebox.sections[0].folders[0].pages.remove(0);
    (page.blocks, converted.attachments)
}

fn blocks(items: Vec<Item>) -> (Vec<Block>, Attachments) {
    blocks_of(vec![container(0.0, 0.0, items)])
}

fn html(block: &Block) -> &str {
    match &block.content {
        Content::Text { html } => html,
        other => panic!("not text: {other:?}"),
    }
}

/// Every page as `section > folder > page`.
fn paths(fb: &Filebox) -> Vec<String> {
    let mut paths = Vec::new();
    for s in &fb.sections {
        for f in &s.folders {
            for p in &f.pages {
                paths.push(format!("{} > {} > {}", s.name, f.name, p.title));
            }
        }
    }
    paths
}

#[test]
fn groups_sections_and_pages_follow_the_mapping() {
    let entries = vec![
        section("Loose A", &["A1", "A2"]),
        group(
            "Group",
            vec![
                section("Inner", &["I1"]),
                group("Sub", vec![section("Deep", &["D1"])]),
            ],
        ),
        section("Loose B", &["", "B2"]),
    ];
    let converted = convert("Notebook", entries);
    assert_eq!(converted.filebox.name.as_str(), "Notebook");
    assert_eq!(
        paths(&converted.filebox),
        [
            "Notebook > Loose A > A1",
            "Notebook > Loose A > A2",
            "Notebook > Loose B > Untitled page",
            "Notebook > Loose B > B2",
            "Group > Inner > I1",
            "Group / Sub > Deep > D1",
        ]
    );
}

#[test]
fn a_single_section_gets_one_section_and_one_folder() {
    let converted = convert("Weather", vec![section("Weather", &["Sunday"])]);
    assert_eq!(paths(&converted.filebox), ["Weather > Weather > Sunday"]);
}

#[test]
fn every_run_format_becomes_html() {
    let runs = vec![
        Run {
            bold: true,
            ..run("bold")
        },
        Run {
            italic: true,
            ..run(" italic")
        },
        Run {
            underline: true,
            ..run(" under")
        },
        Run {
            strike: true,
            ..run(" struck")
        },
        Run {
            color: Some([192, 0, 0]),
            ..run(" red")
        },
        Run {
            highlight: Some([255, 255, 0]),
            ..run(" lit")
        },
        Run {
            size: Some(16.0),
            ..run(" big")
        },
        Run {
            size: Some(11.0),
            ..run(" normal <&>")
        },
    ];
    let (blocks, _) = blocks(vec![Item::Paragraph(para(runs))]);
    assert_eq!(
        html(&blocks[0]),
        "<p><b>bold</b><i> italic</i><u> under</u><s> struck</s>\
         <span style=\"color:#c00000\"> red</span>\
         <span style=\"background-color:#ffff00\"> lit</span>\
         <span style=\"font-size:16pt\"> big</span> normal &lt;&amp;&gt;</p>"
    );
}

#[test]
fn headings_alignment_and_nested_lists_become_html() {
    let item = |text: &str, list, level| {
        Item::Paragraph(Paragraph {
            list: Some(list),
            level,
            ..para(vec![run(text)])
        })
    };
    let (blocks, _) = blocks(vec![
        Item::Paragraph(Paragraph {
            heading: Some(2),
            ..para(vec![run("Title")])
        }),
        Item::Paragraph(Paragraph {
            align: Some("center"),
            ..para(vec![run("middle")])
        }),
        item("one", List::Bullets, 0),
        item("one a", List::Numbers, 1),
        item("one b", List::Numbers, 1),
        item("two", List::Bullets, 0),
        item("first", List::Numbers, 0),
        text_item("after"),
    ]);
    assert_eq!(
        html(&blocks[0]),
        "<h2>Title</h2><div style=\"text-align:center\">middle</div>\
         <ul><li>one<ol><li>one a</li><li>one b</li></ol></li><li>two</li></ul>\
         <ol><li>first</li></ol><p>after</p>"
    );
}

#[test]
fn links_and_typed_urls_become_links() {
    let (blocks, _) = blocks(vec![
        Item::Paragraph(para(vec![
            run("see "),
            Run {
                link: Some("https://example.com/a?b=1&c=2".into()),
                ..run("this")
            },
        ])),
        Item::Paragraph(para(vec![
            run("From <"),
            run("https://example.com"),
            run(">"),
        ])),
    ]);
    assert_eq!(
        html(&blocks[0]),
        "<p>see <a href=\"https://example.com/a?b=1&amp;c=2\">this</a></p>\
         <p>From &lt;<a href=\"https://example.com\">https://example.com</a>&gt;</p>"
    );
}

#[test]
fn empty_paragraphs_are_dropped_and_indents_kept() {
    let (blocks, _) = blocks(vec![
        text_item(""),
        text_item("  mkdir -p x"),
        text_item(" "),
        text_item("line\u{b}break"),
        text_item(""),
    ]);
    assert_eq!(
        html(&blocks[0]),
        "<p>&nbsp;&nbsp;mkdir -p x</p><p>line<br>break</p>"
    );
    let (empty, _) = self::blocks(vec![text_item("")]);
    assert!(empty.is_empty());
}

#[test]
fn tables_keep_their_cells() {
    let cell = |texts: &[&str]| texts.iter().map(|t| para(vec![run(t)])).collect();
    let bold = vec![para(vec![Run {
        bold: true,
        ..run("Name")
    }])];
    let rows = vec![vec![bold, cell(&["Notes"])], vec![cell(&["a", "", "b"])]];
    let (blocks, _) = blocks(vec![
        text_item("before"),
        Item::Table(rows),
        text_item("after"),
    ]);
    assert_eq!(blocks.len(), 3);
    assert_eq!(html(&blocks[0]), "<p>before</p>");
    let Content::Table(table) = &blocks[1].content else {
        panic!("not a table");
    };
    assert_eq!(table.cells, [["<b>Name</b>", "Notes"], ["a<br>b", ""]]);
    assert_eq!(html(&blocks[2]), "<p>after</p>");
}

#[test]
fn images_and_files_become_attachments() {
    let (blocks, attachments) = blocks(vec![
        Item::Image {
            bytes: b"\x89PNG".to_vec(),
            caption: "A chart".into(),
        },
        Item::File {
            bytes: b"%PDF".to_vec(),
            name: "report.pdf".into(),
        },
    ]);
    let Content::Image {
        attachment: image,
        caption,
    } = &blocks[0].content
    else {
        panic!("not an image");
    };
    let Content::File {
        attachment: file,
        file_name,
    } = &blocks[1].content
    else {
        panic!("not a file");
    };
    assert_eq!(
        (caption.as_str(), file_name.as_str()),
        ("A chart", "report.pdf")
    );
    assert_eq!(
        attachments,
        [(*image, b"\x89PNG".to_vec()), (*file, b"%PDF".to_vec())]
    );
}

#[test]
fn containers_are_ordered_top_to_bottom_then_left_to_right() {
    let (blocks, _) = blocks_of(vec![
        container(5.0, 3.0, vec![text_item("bottom")]),
        container(4.0, 1.0, vec![text_item("top right")]),
        container(1.0, 1.0, vec![text_item("top left")]),
    ]);
    let texts: Vec<&str> = blocks.iter().map(html).collect();
    assert_eq!(
        texts,
        ["<p>top left</p>", "<p>top right</p>", "<p>bottom</p>"]
    );
}

#[test]
fn files_that_are_not_onenote_are_errors() {
    for name in ["x.onepkg", "x.one", "x.txt", "x"] {
        assert!(read(b"not onenote", name).is_err(), "{name}");
    }
}

#[test]
fn importing_twice_gives_two_fileboxes() {
    let dir = tempfile::tempdir().unwrap();
    let store = FsStore::open(dir.path()).unwrap();
    let entries = vec![section("S", &["P"])];
    let a = block_on(save(&store, convert("N", entries.clone()))).unwrap();
    let b = block_on(save(&store, convert("N", entries))).unwrap();
    assert_ne!(a.id, b.id);
    assert_eq!(block_on(store.list()).unwrap().len(), 2);
}

/// A notebook folder with a section group, as OneNote lays it out.
fn notebook_files() -> Files {
    [
        "N/Open Notebook.onetoc2",
        "N/A.one",
        "N/G/Open Notebook.onetoc2",
        "N/G/B.one",
    ]
    .into_iter()
    .map(|p| (TypedPathBuf::from_unix(p), p.as_bytes().to_vec()))
    .collect()
}

fn path(p: &str) -> TypedPathBuf {
    TypedPathBuf::from_unix(p)
}

#[test]
fn memory_fs_serves_files_and_folders() {
    let files = notebook_files();
    let fs = MemoryFs(&files);
    assert!(fs.is_directory(path("N").to_path()).unwrap());
    assert!(fs.is_directory(path("N/G").to_path()).unwrap());
    assert!(!fs.is_directory(path("N/A.one").to_path()).unwrap());
    assert_eq!(
        fs.read_dir(path("N").to_path()).unwrap(),
        [
            path("N/A.one"),
            path("N/G"),
            path("N/Open Notebook.onetoc2")
        ]
    );
    assert_eq!(
        fs.read_file(path("N/G/B.one").to_path()).unwrap(),
        b"N/G/B.one"
    );
    assert!(fs.read_file(path("N/C.one").to_path()).is_err());
    assert!(fs.exists(path("N/G").to_path()).unwrap());
    assert!(!fs.exists(path("N/C.one").to_path()).unwrap());
}

#[test]
fn the_top_table_of_contents_names_the_notebook() {
    let files = notebook_files();
    let (toc, name) = table_of_contents(&files).unwrap();
    assert_eq!(
        (toc, name.as_str()),
        (&path("N/Open Notebook.onetoc2"), "N")
    );

    let root = Files::from([(path("Open Notebook.onetoc2"), Vec::new())]);
    assert_eq!(table_of_contents(&root).unwrap().1, "OneNote");
}

#[test]
fn folders_without_a_readable_table_of_contents_are_errors() {
    let file = |p: &str| (p.to_string(), b"not onenote".to_vec());
    assert!(read_folder(vec![file("N/A.one")]).is_err());
    assert!(read_folder(vec![file("N/Open Notebook.onetoc2"), file("N/A.one")]).is_err());
}

#[test]
fn folder_files_reads_every_file_under_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let notebook = dir.path().join("N");
    std::fs::create_dir_all(notebook.join("G")).unwrap();
    std::fs::write(notebook.join("A.one"), b"a").unwrap();
    std::fs::write(notebook.join("G").join("B.one"), b"b").unwrap();
    let mut files = folder_files(&notebook).unwrap();
    files.sort();
    assert_eq!(
        files,
        [
            ("N/A.one".to_string(), b"a".to_vec()),
            ("N/G/B.one".to_string(), b"b".to_vec()),
        ]
    );
}

// Local tests on OneNote files that stay out of the repo. Put the files in the
// project folder and run `cargo test -- --ignored`.

fn local_path(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(name)
}

fn local(name: &str) -> Vec<u8> {
    std::fs::read(local_path(name)).expect("OneNote file in the project folder")
}

/// Each page as Markdown, with attachment ids (new on every conversion) blanked.
fn markdown(converted: &Converted) -> Vec<String> {
    converted
        .filebox
        .pages()
        .map(|p| {
            let mut md = crate::markdown::to_markdown(&p.blocks);
            for (id, _) in &converted.attachments {
                md = md.replace(&id.to_string(), "<id>");
            }
            md
        })
        .collect()
}

fn check_weather(converted: &Converted) {
    let weather = converted
        .filebox
        .sections
        .iter()
        .flat_map(|s| &s.folders)
        .find(|f| f.name.as_str() == "Weather")
        .expect("Weather folder");
    let titles: Vec<&str> = weather.pages.iter().map(|p| p.title.as_str()).collect();
    assert_eq!(
        titles[..5],
        ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday"]
    );
    let thursday = &weather.pages[4].blocks;
    let table = thursday
        .iter()
        .find_map(|b| match &b.content {
            Content::Table(t) => Some(t),
            _ => None,
        })
        .expect("table");
    assert_eq!((table.cells.len(), table.columns()), (5, 5));
    assert_eq!(table.cells[0][0], "Abc");
    let image = thursday
        .iter()
        .find_map(|b| match b.content {
            Content::Image { attachment, .. } => Some(attachment),
            _ => None,
        })
        .expect("image");
    let (_, bytes) = converted
        .attachments
        .iter()
        .find(|(id, _)| *id == image)
        .expect("image attachment");
    assert!(bytes.starts_with(b"\x89PNG"));
}

fn converted(notebook: Notebook) -> Converted {
    assert_eq!(notebook.skipped, 0);
    convert(&notebook.name, notebook.entries)
}

#[test]
#[ignore = "needs Notebook_Export.onepkg in the project folder"]
fn local_notebook_converts() {
    let package = read(&local("Notebook_Export.onepkg"), "Notebook_Export.onepkg").unwrap();
    let converted = converted(package);
    let fb = &converted.filebox;
    assert_eq!(fb.sections.len(), 1);
    assert_eq!(fb.sections[0].name.as_str(), "Notebook_Export");
    let folders: Vec<&str> = fb.sections[0]
        .folders
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(folders, ["Weather", "Odd Stuff"]);
    let odd: Vec<&str> = fb.sections[0].folders[1]
        .pages
        .iter()
        .map(|p| p.title.as_str())
        .collect();
    assert!(odd.contains(&"Kubernetes Build") && odd.contains(&"One Agent"));
    check_weather(&converted);
}

#[test]
#[ignore = "needs Weather.one in the project folder"]
fn local_section_converts() {
    let converted = converted(read(&local("Weather.one"), "Weather.one").unwrap());
    assert_eq!(converted.filebox.sections.len(), 1);
    check_weather(&converted);
}

#[test]
#[ignore = "needs Notebook_Export.onepkg and its Notebook_Export folder in the project folder"]
fn local_folder_matches_the_package() {
    let files = folder_files(&local_path("Notebook_Export")).unwrap();
    let folder = converted(read_folder(files).unwrap());
    let package =
        converted(read(&local("Notebook_Export.onepkg"), "Notebook_Export.onepkg").unwrap());
    assert_eq!(paths(&folder.filebox), paths(&package.filebox));
    assert_eq!(markdown(&folder), markdown(&package));
}

#[test]
#[ignore = "needs Notebook_Export.onepkg in the project folder"]
fn local_notebook_imports_into_a_store() {
    let dir = tempfile::tempdir().unwrap();
    let store = FsStore::open(dir.path()).unwrap();
    let package = read(&local("Notebook_Export.onepkg"), "Notebook_Export.onepkg").unwrap();
    let fb = block_on(import(&store, package)).unwrap();
    // A restart reads the pages back from Markdown; they must say the same thing.
    let loaded = block_on(FsStore::open(dir.path()).unwrap().load(fb.id)).unwrap();
    let pages = |fb: &Filebox| -> Vec<String> {
        fb.pages()
            .map(|p| crate::markdown::to_markdown(&p.blocks))
            .collect()
    };
    assert_eq!(paths(&loaded), paths(&fb));
    assert_eq!(pages(&loaded), pages(&fb));
    for attachment in fb.attachments() {
        assert!(block_on(store.get_attachment(fb.id, attachment)).is_ok());
    }
}
