use super::*;

const PAGE: &str = r#"<html><head><style>p{color:red}</style><script>alert(1)</script></head><body><!--StartFragment--><nav class="menu"><svg><path d="M0"/></svg><button>Menu</button></nav><h1 class="title">Trip notes</h1><p class="lead">We went to <a href="https://example.com/park">the park</a> and saw <em>birds</em>.</p><ul><li>Bread<ul><li>Rye</li></ul></li><li>Milk</li></ul><p>Map: <img src="https://example.com/map.png" alt="The map"> here.</p><table><thead><tr><th>Day</th><th>Miles</th></tr></thead><tbody><tr><td>Mon</td><td>3 | 4</td></tr><tr><td>Tue<br>late</td></tr></tbody></table><pre><code>let x = 1;
let y = 2;</code></pre><p></p><form><input value="q"><label>Done</label></form><!--EndFragment--></body></html>"#;

const DOCS: &str = r#"<meta charset="utf-8"><b style="font-weight:normal;" id="docs-internal-guid-1234"><p dir="ltr" style="line-height:1.38;margin-top:0pt;text-align:center;"><span style="font-size:11pt;font-family:Arial;color:#000000;background-color:transparent;font-weight:700;font-style:normal;text-decoration:none;">Bold</span><span style="font-size:11pt;font-family:Arial;color:#000000;font-weight:400;"> plain </span><span style="font-size:11pt;color:#ff0000;font-weight:400;font-style:italic;text-decoration:underline;">red</span></p><p dir="ltr"><a href="https://docs.example.com" style="text-decoration:none;"><span style="font-size:11pt;color:#1155cc;font-weight:400;text-decoration:underline;">a link</span></a></p></b>"#;

const WORD: &str = r#"<html xmlns:o="urn:schemas-microsoft-com:office:office"><head><meta name=Generator content="Microsoft Word 15"><style><!-- p.MsoNormal {margin:0in;} --></style></head><body lang=EN-US><!--StartFragment--><p class=MsoNormal><b><span style='font-size:12.0pt;font-family:"Calibri",sans-serif'>Heading text</span></b><o:p></o:p></p><p class=MsoNormal><span style='mso-spacerun:yes'> </span>Normal <i>slanted</i> <u>under</u><o:p></o:p></p><p class=MsoNormal><img width=100 height=50 src="file:///C:/Users/me/AppData/Local/Temp/msohtmlclip1/01/clip_image001.png" alt="Logo"><o:p></o:p></p><!--EndFragment--></body></html>"#;

fn text(html: &str) -> Piece {
    Piece::Block(Content::Text { html: html.into() })
}

fn picture(url: &str, caption: &str) -> Piece {
    Piece::Picture {
        url: url.into(),
        caption: caption.into(),
    }
}

#[test]
fn web_page_becomes_text_picture_table_and_code_blocks_in_order() {
    assert_eq!(
        convert(PAGE),
        [
            text(
                "<h1>Trip notes</h1>\n\
                 <p>We went to <a href=\"https://example.com/park\">the park</a> and saw <em>birds</em>.</p>\n\
                 <ul>\n<li>Bread\n<ul>\n<li>Rye</li>\n</ul>\n</li>\n<li>Milk</li>\n</ul>\n\
                 <p>Map:  here.</p>"
            ),
            picture("https://example.com/map.png", "The map"),
            Piece::Block(Content::Table(crate::model::Table {
                cells: vec![
                    vec!["Day".into(), "Miles".into()],
                    vec!["Mon".into(), "3 | 4".into()],
                    vec!["Tue<br>late".into(), "".into()],
                ],
            })),
            Piece::Block(Content::Code {
                text: "let x = 1;\nlet y = 2;".into()
            }),
            text("<p>Done</p>"),
        ]
    );
}

#[test]
fn google_docs_keeps_its_formatting_without_turning_bold() {
    assert_eq!(
        convert(DOCS),
        [text(
            "<div style=\"text-align:center\">\n\
             <p><strong>Bold</strong> plain <span style=\"color:#ff0000\"><em><u>red</u></em></span></p>\n\
             </div>\n\
             <p><a href=\"https://docs.example.com\"><span style=\"color:#1155cc\"><u>a link</u></span></a></p>"
        )]
    );
}

#[test]
fn word_keeps_its_formatting_and_its_pictures() {
    assert_eq!(
        convert(WORD),
        [
            text(
                "<p><strong>Heading text</strong></p>\n\
                 <p>Normal <em>slanted</em> <u>under</u></p>"
            ),
            picture(
                "file:///C:/Users/me/AppData/Local/Temp/msohtmlclip1/01/clip_image001.png",
                "Logo"
            ),
        ]
    );
}

#[test]
fn only_text_is_told_apart_from_tables_pictures_and_code() {
    let pieces = convert("<p>Hello <b>you</b></p><ul><li>one</li></ul>");
    assert_eq!(
        only_text(&pieces),
        Some("<p>Hello <strong>you</strong></p>\n<ul>\n<li>one</li>\n</ul>")
    );
    assert_eq!(
        only_text(&convert(
            "<span style=\"font-weight:700\">Pasted</span> words"
        )),
        Some("<strong>Pasted</strong> words")
    );
    for html in [
        "<p>a</p><table><tr><td>b</td></tr></table>",
        "<p>a <img src=\"https://x.test/a.png\"></p>",
        "<pre><code>a</code></pre>",
    ] {
        assert_eq!(only_text(&convert(html)), None, "{html}");
    }
    assert!(convert("<p> </p><script>x</script>").is_empty());
}

#[test]
fn picture_addresses_are_sorted_by_where_they_are() {
    assert_eq!(
        source("data:image/png;base64,iVBO Rw=="),
        Source::Data(b"\x89PNG".to_vec())
    );
    assert_eq!(
        source("data:image/svg+xml,%3Csvg%3E%3C/svg%3E"),
        Source::Data(b"<svg></svg>".to_vec())
    );
    assert_eq!(
        source("HTTPS://x.test/a.png"),
        Source::Web("HTTPS://x.test/a.png".into())
    );
    assert_eq!(
        source("file:///C:/My%20Pictures/a.png"),
        Source::Local("C:/My Pictures/a.png".into())
    );
    assert_eq!(
        source("file:///home/me/a.png"),
        Source::Local("/home/me/a.png".into())
    );
    for unusable in [
        "images/a.png",
        "blob:https://x.test/1",
        "cid:image001",
        "data:nonsense",
    ] {
        assert_eq!(source(unusable), Source::Unusable, "{unusable}");
    }
}

#[test]
fn a_picture_that_cannot_be_had_becomes_a_link() {
    assert_eq!(
        link("https://x.test/a.png?w=1&h=2", "The map"),
        Content::Text {
            html: "<p><a href=\"https://x.test/a.png?w=1&amp;h=2\">The map</a></p>".into()
        }
    );
    assert_eq!(
        link("cid:image001", " "),
        Content::Text {
            html: "<p><a>Picture</a></p>".into()
        }
    );
}
