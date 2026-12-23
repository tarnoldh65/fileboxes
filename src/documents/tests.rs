//! Each test builds its file in code, so no documents are kept in the repository.

use std::io::{Cursor, Write};

use lopdf::{Document, Object, Stream, dictionary};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::*;
use crate::model::{Content, Table};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest of a png";
const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0rest of a jpeg";
/// An EMF picture, which browsers cannot show.
const EMF: &[u8] = b"\x01\x00\x00\x00 EMF";

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (path, bytes) in files {
        zip.start_file(*path, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The blocks as short descriptions: text blocks by their HTML, tables by their cells,
/// and pictures by their bytes.
#[derive(Debug, PartialEq)]
enum Seen {
    Text(String),
    Table(Vec<Vec<String>>),
    Image(Vec<u8>),
}

fn seen(dropped: &Dropped) -> Vec<Seen> {
    dropped
        .blocks
        .iter()
        .map(|b| match &b.content {
            Content::Text { html } => Seen::Text(html.clone()),
            Content::Table(Table { cells }) => Seen::Table(cells.clone()),
            Content::Image { attachment, .. } => Seen::Image(
                dropped
                    .attachments
                    .iter()
                    .find(|(id, _)| id == attachment)
                    .map(|(_, bytes)| bytes.clone())
                    .expect("attachment for the image"),
            ),
            other => panic!("unexpected {other:?}"),
        })
        .collect()
}

fn cells(rows: &[&[&str]]) -> Seen {
    Seen::Table(
        rows.iter()
            .map(|row| row.iter().map(|c| c.to_string()).collect())
            .collect(),
    )
}

// ---- Word ----

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

fn docx(body: &str) -> Vec<u8> {
    let document =
        format!(r#"<?xml version="1.0"?><w:document {W}><w:body>{body}</w:body></w:document>"#);
    let styles = format!(
        r#"<w:styles {W}><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style><w:style w:type="paragraph" w:styleId="Normal"><w:name w:val="Normal"/></w:style></w:styles>"#
    );
    let numbering = format!(
        r#"<w:numbering {W}><w:abstractNum w:abstractNumId="7"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum><w:num w:numId="3"><w:abstractNumId w:val="7"/></w:num></w:numbering>"#
    );
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId5" Target="https://example.com/a?b=1&amp;c=2" TargetMode="External"/><Relationship Id="rId8" Target="media/image1.png"/><Relationship Id="rId9" Target="media/image2.emf"/></Relationships>"#;
    zip(&[
        ("word/document.xml", document.as_bytes()),
        ("word/styles.xml", styles.as_bytes()),
        ("word/numbering.xml", numbering.as_bytes()),
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/media/image1.png", PNG),
        ("word/media/image2.emf", EMF),
    ])
}

fn p(props: &str, runs: &str) -> String {
    format!("<w:p><w:pPr>{props}</w:pPr>{runs}</w:p>")
}

fn r(props: &str, text: &str) -> String {
    format!(r#"<w:r><w:rPr>{props}</w:rPr><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn item(num: u8, level: u8, text: &str) -> String {
    p(
        &format!(r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{num}"/></w:numPr>"#),
        &r("", text),
    )
}

fn drawing(id: &str) -> String {
    format!(
        r#"<w:r><w:drawing><a:graphic><a:graphicData><a:blip r:embed="{id}"/></a:graphicData></a:graphic></w:drawing></w:r>"#
    )
}

#[test]
fn word_keeps_formatting_lists_links_tables_and_pictures() {
    let body = [
        p(r#"<w:pStyle w:val="Heading1"/>"#, &r("", "Title")),
        p(
            r#"<w:jc w:val="center"/>"#,
            &[
                r("<w:b/>", "bold "),
                r(r#"<w:i/><w:b w:val="0"/>"#, "italic "),
                r(r#"<w:u w:val="single"/><w:strike/>"#, "lined "),
                r(
                    r#"<w:color w:val="FF0000"/><w:highlight w:val="yellow"/><w:sz w:val="28"/>"#,
                    "loud",
                ),
            ]
            .concat(),
        ),
        p(
            "",
            &format!(r#"<w:hyperlink r:id="rId5">{}</w:hyperlink>"#, r("", "a link")),
        ),
        item(3, 0, "one"),
        item(3, 1, "one a"),
        item(3, 0, "two"),
        r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>A1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B1</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>A2</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#.into(),
        p("", &[r("", "before"), drawing("rId8"), r("", "after")].concat()),
        p("", &drawing("rId9")),
    ]
    .concat();
    let dropped = convert("Report.docx", &docx(&body)).unwrap();
    assert_eq!(dropped.skipped, 1);
    assert_eq!(
        seen(&dropped),
        [
            Seen::Text(
                "<h1>Title</h1>\
                 <div style=\"text-align:center\"><b>bold </b><i>italic </i><s><u>lined </u></s>\
                 <span style=\"color:#ff0000;background-color:#ffff00;font-size:14pt\">loud</span></div>\
                 <p><a href=\"https://example.com/a?b=1&amp;c=2\">a link</a></p>\
                 <ul><li>one<ol><li>one a</li></ol></li><li>two</li></ul>"
                    .into()
            ),
            cells(&[&["A1", "B1"], &["A2", ""]]),
            Seen::Text("<p>before</p>".into()),
            Seen::Image(PNG.to_vec()),
            Seen::Text("<p>after</p>".into()),
        ]
    );
}

// ---- OpenDocument text ----

const ODF: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:xlink="http://www.w3.org/1999/xlink""#;

#[test]
fn opendocument_text_keeps_formatting_lists_links_tables_and_pictures() {
    let content = format!(
        r##"<?xml version="1.0"?><office:document-content {ODF}><office:automatic-styles>
<style:style style:name="P1" style:family="paragraph"><style:paragraph-properties fo:text-align="center"/></style:style>
<style:style style:name="T1" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>
<style:style style:name="T2" style:family="text" style:parent-style-name="T1"><style:text-properties fo:font-style="italic" fo:color="#0000ff" fo:font-size="14pt" style:text-underline-style="solid"/></style:style>
<text:list-style style:name="L1"><text:list-level-style-bullet text:level="1"/><text:list-level-style-number text:level="2"/></text:list-style>
</office:automatic-styles><office:body><office:text><text:h text:outline-level="2">Title</text:h><text:p text:style-name="P1">plain <text:span text:style-name="T1">bold</text:span> <text:span text:style-name="T2">both</text:span><text:s text:c="2"/>end<text:line-break/>next</text:p><text:p><text:a xlink:href="https://example.com">a link</text:a></text:p><text:list text:style-name="L1"><text:list-item><text:p>one</text:p><text:list><text:list-item><text:p>one a</text:p></text:list-item></text:list></text:list-item><text:list-item><text:p>two</text:p></text:list-item></text:list><table:table><table:table-header-rows><table:table-row><table:table-cell><text:p>A1</text:p></table:table-cell><table:table-cell><text:p>B1</text:p></table:table-cell></table:table-row></table:table-header-rows><table:table-row><table:table-cell><text:p>A2</text:p></table:table-cell><table:covered-table-cell/></table:table-row></table:table><text:p>before<draw:frame><draw:image xlink:href="Pictures/a.png"/></draw:frame>after</text:p><text:p><draw:frame><draw:image xlink:href="Pictures/b.emf"/></draw:frame></text:p></office:text></office:body></office:document-content>"##
    );
    let file = zip(&[
        ("mimetype", b"application/vnd.oasis.opendocument.text"),
        ("content.xml", content.as_bytes()),
        ("Pictures/a.png", PNG),
        ("Pictures/b.emf", EMF),
    ]);
    let dropped = convert("notes.ODT", &file).unwrap();
    assert_eq!(dropped.skipped, 1);
    assert_eq!(
        seen(&dropped),
        [
            Seen::Text(
                "<h2>Title</h2>\
                 <div style=\"text-align:center\">plain <b>bold</b> \
                 <u><i><b><span style=\"color:#0000ff;font-size:14pt\">both</span></b></i></u>\
                 &nbsp;&nbsp;end<br>next</div>\
                 <p><a href=\"https://example.com\">a link</a></p>\
                 <ul><li>one<ol><li>one a</li></ol></li><li>two</li></ul>"
                    .into()
            ),
            cells(&[&["A1", "B1"], &["A2", ""]]),
            Seen::Text("<p>before</p>".into()),
            Seen::Image(PNG.to_vec()),
            Seen::Text("<p>after</p>".into()),
        ]
    );
}

// ---- Spreadsheets ----

const SHEET: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const RELS: &str = r#"xmlns="http://schemas.openxmlformats.org/package/2006/relationships""#;

fn sheet_xml(rows: &str, drawing: bool) -> String {
    let drawing = if drawing {
        r#"<drawing r:id="rId1"/>"#
    } else {
        ""
    };
    format!(r#"<worksheet {SHEET}><sheetData>{rows}</sheetData>{drawing}</worksheet>"#)
}

fn inline(cell: &str, text: &str) -> String {
    format!(r#"<c r="{cell}" t="inlineStr"><is><t>{text}</t></is></c>"#)
}

#[test]
fn excel_gives_a_headed_table_per_sheet_with_its_pictures_and_dates() {
    let workbook = format!(
        r#"<workbook {SHEET}><sheets><sheet name="People" sheetId="1" r:id="rId1"/><sheet name="Empty" sheetId="2" r:id="rId2"/><sheet name="Sums" sheetId="3" r:id="rId3"/></sheets></workbook>"#
    );
    let root_rels = format!(
        r#"<Relationships {RELS}><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    );
    let workbook_rels = format!(
        r#"<Relationships {RELS}><Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet3.xml"/></Relationships>"#
    );
    let people = sheet_xml(
        &format!(
            r#"<row r="1">{}{}</row><row r="2">{}<c r="B2"><v>42</v></c></row>"#,
            inline("A1", "Name"),
            inline("B1", "Age"),
            inline("A2", "Ann &amp; Bo"),
        ),
        true,
    );
    let sums = sheet_xml(
        r#"<row r="1"><c r="A1"><f>1+1</f><v>2</v></c><c r="B1"><v>2.5</v></c><c r="C1" s="1"><v>46014</v></c><c r="D1" s="1"><v>46014.5625</v></c></row>"#,
        false,
    );
    let sheet_rels = format!(
        r#"<Relationships {RELS}><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#
    );
    let drawing = r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><xdr:oneCellAnchor><xdr:from><xdr:col>3</xdr:col><xdr:row>0</xdr:row></xdr:from><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="2" name="Picture 1"/></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId1"/></xdr:blipFill></xdr:pic></xdr:oneCellAnchor></xdr:wsDr>"#;
    let drawing_rels = format!(
        r#"<Relationships {RELS}><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/></Relationships>"#
    );
    let file = zip(&[
        (
            "[Content_Types].xml",
            br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#,
        ),
        ("_rels/.rels", root_rels.as_bytes()),
        ("xl/workbook.xml", workbook.as_bytes()),
        (
            "xl/styles.xml",
            br#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cellXfs count="2"><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs></styleSheet>"#,
        ),
        ("xl/_rels/workbook.xml.rels", workbook_rels.as_bytes()),
        ("xl/worksheets/sheet1.xml", people.as_bytes()),
        ("xl/worksheets/sheet2.xml", sheet_xml("", false).as_bytes()),
        ("xl/worksheets/sheet3.xml", sums.as_bytes()),
        ("xl/worksheets/_rels/sheet1.xml.rels", sheet_rels.as_bytes()),
        ("xl/drawings/drawing1.xml", drawing.as_bytes()),
        (
            "xl/drawings/_rels/drawing1.xml.rels",
            drawing_rels.as_bytes(),
        ),
        ("xl/media/image1.png", PNG),
    ]);
    let dropped = convert("book.xlsx", &file).unwrap();
    assert_eq!(dropped.skipped, 0);
    assert_eq!(
        seen(&dropped),
        [
            Seen::Text("<h2>People</h2>".into()),
            cells(&[&["Name", "Age"], &["Ann &amp; Bo", "42"]]),
            Seen::Image(PNG.to_vec()),
            Seen::Text("<h2>Sums</h2>".into()),
            cells(&[&["2", "2.5", "2025-12-23", "2025-12-23 13:30:00"]]),
        ]
    );
}

#[test]
fn opendocument_spreadsheet_gives_its_tables() {
    let content = format!(
        r#"<?xml version="1.0"?><office:document-content {ODF}><office:body><office:spreadsheet><table:table table:name="Plan"><table:table-row><table:table-cell office:value-type="string"><text:p>Task</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="3"><text:p>3</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#
    );
    let file = zip(&[
        (
            "mimetype",
            b"application/vnd.oasis.opendocument.spreadsheet",
        ),
        (
            "META-INF/manifest.xml",
            br#"<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"/>"#,
        ),
        ("content.xml", content.as_bytes()),
    ]);
    let dropped = convert("plan.ods", &file).unwrap();
    assert_eq!(
        seen(&dropped),
        [Seen::Text("<h2>Plan</h2>".into()), cells(&[&["Task", "3"]])]
    );
}

#[test]
fn csv_reads_quoted_fields_and_pads_short_rows() {
    let file = "\u{feff}name,note,more\n\"Smith, Ann\",\"said \"\"hi\"\"\",\"two\nlines\"\nshort\n";
    let dropped = convert("list.csv", file.as_bytes()).unwrap();
    assert_eq!(
        seen(&dropped),
        [cells(&[
            &["name", "note", "more"],
            &["Smith, Ann", "said \"hi\"", "two<br>lines"],
            &["short", "", ""],
        ])]
    );
}

// ---- PDF ----

/// A PDF with a page for each entry: its lines of text and its pictures.
fn pdf(pages: &[(&[&str], Vec<Stream>)]) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let mut kids = Vec::new();
    for (lines, images) in pages {
        let mut content = String::new();
        let mut y = 700;
        for line in lines.iter() {
            if line.is_empty() {
                y -= 40;
                continue;
            }
            content += &format!("BT /F1 12 Tf 72 {y} Td ({line}) Tj ET\n");
            y -= 14;
        }
        let mut xobjects = lopdf::Dictionary::new();
        for (i, image) in images.iter().enumerate() {
            let id = doc.add_object(image.clone());
            xobjects.set(format!("Im{i}"), id);
            content += &format!("q 10 0 0 10 72 100 cm /Im{i} Do Q\n");
        }
        let contents = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Contents" => contents,
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font }, "XObject" => xobjects },
        });
        kids.push(Object::from(page));
    }
    let count = kids.len() as i64;
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

fn image(color_space: &str, filter: Option<&str>, width: i64, data: &[u8]) -> Stream {
    let mut dict = dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "Width" => width, "Height" => 1,
        "ColorSpace" => color_space, "BitsPerComponent" => 8,
    };
    if let Some(filter) = filter {
        dict.set("Filter", Object::Name(filter.as_bytes().to_vec()));
    }
    Stream::new(dict, data.to_vec())
}

#[test]
fn pdf_gives_text_and_pictures_page_by_page() {
    let rgb = image("DeviceRGB", None, 2, &[255, 0, 0, 0, 0, 255]);
    let jpeg = image("DeviceRGB", Some("DCTDecode"), 1, JPEG);
    let cmyk = image("DeviceCMYK", None, 1, &[0, 0, 0, 0]);
    let file = pdf(&[
        (&["First page", "", "Second paragraph"], vec![jpeg]),
        (&["Last page"], vec![rgb, cmyk]),
    ]);
    let dropped = convert("scan.pdf", &file).unwrap();
    assert_eq!(dropped.skipped, 1);
    let seen = seen(&dropped);
    let Seen::Image(png) = &seen[seen.len() - 1] else {
        panic!("{seen:?}");
    };
    assert_eq!(picture_type(png), Some("image/png"));
    assert_eq!(
        seen[..seen.len() - 1],
        [
            Seen::Text("<p>First page</p><p>Second paragraph</p>".into()),
            Seen::Image(JPEG.to_vec()),
            Seen::Text("<p>Last page</p>".into()),
        ]
    );
}

#[test]
fn pdf_with_nothing_in_it_is_an_error() {
    let error = convert("blank.pdf", &pdf(&[(&[], Vec::new())])).unwrap_err();
    assert_eq!(
        error.to_string(),
        "blank.pdf has nothing in it to bring over."
    );
}

// ---- Errors and pictures ----

#[test]
fn unknown_shortcut_and_damaged_files_are_errors_naming_the_file() {
    for (name, why) in [
        ("photo.heic", "photo.heic cannot be brought onto a page."),
        ("Budget.gsheet", "Budget.gsheet is a Google Drive shortcut"),
        ("broken.docx", "broken.docx could not be read"),
        ("broken.xlsx", "broken.xlsx could not be read"),
        ("broken.pdf", "broken.pdf could not be read"),
    ] {
        let error = convert(name, b"not a real file").unwrap_err().to_string();
        assert!(error.starts_with(why), "{error}");
    }
}

#[test]
fn picture_types_are_the_ones_browsers_show() {
    assert_eq!(picture_type(PNG), Some("image/png"));
    assert_eq!(picture_type(JPEG), Some("image/jpeg"));
    assert_eq!(picture_type(b"GIF89a"), Some("image/gif"));
    assert_eq!(picture_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
    assert_eq!(picture_type(b"BM\0\0"), Some("image/bmp"));
    assert_eq!(picture_type(b"<svg xmlns="), Some("image/svg+xml"));
    assert_eq!(
        picture_type(b"\xEF\xBB\xBF<?xml version=\"1.0\"?>\n<svg>"),
        Some("image/svg+xml")
    );
    for other in [EMF, b"II*\0 tiff".as_slice(), b"", b"<html>"] {
        assert_eq!(picture_type(other), None);
    }
}
