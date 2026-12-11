//! Searching the pages of every filebox for a phrase.

use std::io;

use crate::model::{Content, Filebox, Id, Page};
use crate::store::Store;

/// A page that contains the phrase, and the text around its first match.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub filebox: Id,
    pub section: Id,
    pub folder: Id,
    pub page: Id,
    /// `Filebox > Section > Folder > Page`.
    pub path: String,
    pub before: String,
    pub found: String,
    pub after: String,
}

/// Searches every stored filebox. Also returns an error for each one that could not be
/// read.
pub async fn search(store: &impl Store, phrase: &str) -> io::Result<(Vec<Hit>, Vec<String>)> {
    let (mut hits, mut errors) = (Vec::new(), Vec::new());
    for summary in store.list().await? {
        match store.load(summary.id).await {
            Ok(filebox) => hits.extend(find(&filebox, phrase)),
            Err(e) => errors.push(format!("{}: {e}", summary.name)),
        }
    }
    Ok((hits, errors))
}

/// The pages of `filebox` that contain `phrase`, ignoring case and extra spaces.
pub fn find(filebox: &Filebox, phrase: &str) -> Vec<Hit> {
    let phrase = lowercase(&collapse(phrase));
    let mut hits = Vec::new();
    if phrase.is_empty() {
        return hits;
    }
    for section in &filebox.sections {
        for folder in &section.folders {
            for page in &folder.pages {
                let found = lines(page).iter().find_map(|line| split(line, &phrase));
                if let Some((before, found, after)) = found {
                    hits.push(Hit {
                        filebox: filebox.id,
                        section: section.id,
                        folder: folder.id,
                        page: page.id,
                        path: format!(
                            "{} > {} > {} > {}",
                            filebox.name, section.name, folder.name, page.title
                        ),
                        before,
                        found,
                        after,
                    });
                }
            }
        }
    }
    hits
}

/// Trims text and turns each run of spaces into one space.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lowercase characters, each with the index of the character it came from. One
/// character can become several.
fn lowercase(text: &str) -> Vec<(usize, char)> {
    text.chars()
        .enumerate()
        .flat_map(|(i, c)| c.to_lowercase().map(move |l| (i, l)))
        .collect()
}

/// Characters of text shown before and after a match.
const BEFORE: usize = 40;
const AFTER: usize = 100;

/// Splits a line at its first match into the text before it, the match, and the text
/// after it. Long text is cut.
fn split(line: &str, phrase: &[(usize, char)]) -> Option<(String, String, String)> {
    let chars: Vec<char> = line.chars().collect();
    let lower = lowercase(line);
    let matched = lower
        .windows(phrase.len())
        .find(|w| w.iter().zip(phrase).all(|(a, b)| a.1 == b.1))?;
    let start = matched[0].0;
    let end = matched[matched.len() - 1].0 + 1;

    let from = start.saturating_sub(BEFORE);
    let to = (end + AFTER).min(chars.len());
    let text = |range: &[char]| range.iter().collect::<String>();
    let mut before = text(&chars[from..start]);
    if from > 0 {
        before.insert_str(0, "...");
    }
    let mut after = text(&chars[end..to]);
    if to < chars.len() {
        after += "...";
    }
    Some((before, text(&chars[start..end]), after))
}

/// Everything searchable on a page. A phrase matches within one line.
fn lines(page: &Page) -> Vec<String> {
    let mut lines = vec![page.title.to_string()];
    for block in &page.blocks {
        match &block.content {
            Content::Text { html } => lines.extend(html_lines(html)),
            Content::Table(table) => {
                lines.extend(table.cells.iter().flatten().flat_map(|c| html_lines(c)));
            }
            Content::Image { caption, .. } => lines.push(collapse(caption)),
            Content::File { file_name, .. } => lines.push(collapse(file_name)),
            Content::Code { text } => lines.extend(text.lines().map(collapse)),
        }
    }
    lines
}

/// Tags that format words within a line. Any other tag starts a new line.
const INLINE: [&str; 14] = [
    "a", "b", "code", "del", "em", "i", "mark", "s", "span", "strike", "strong", "sub", "sup", "u",
];

/// The text of sanitized HTML, one line per paragraph, list item, and so on.
fn html_lines(html: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        lines
            .last_mut()
            .expect("never empty")
            .push_str(&rest[..open]);
        // A tag ends at the first `>` outside a quoted attribute.
        let mut quoted = false;
        let tag = &rest[open + 1..];
        let end = tag
            .find(|c| {
                quoted ^= c == '"';
                c == '>' && !quoted
            })
            .unwrap_or(tag.len());
        let name = tag[..end]
            .trim_start_matches('/')
            .split(|c: char| !c.is_ascii_alphanumeric())
            .next()
            .unwrap_or_default();
        if !INLINE.contains(&name) {
            lines.push(String::new());
        }
        rest = tag.get(end + 1..).unwrap_or_default();
    }
    lines.last_mut().expect("never empty").push_str(rest);
    lines.iter().map(|l| collapse(&unescape(l))).collect()
}

fn unescape(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use pollster::block_on;
    use uuid::Uuid;

    use super::*;
    use crate::model::{Block, Folder, Name, Section, Table};
    use crate::store::fs::FsStore;

    fn name(s: &str) -> Name {
        Name::new(s).unwrap()
    }

    fn filebox(title: &str, blocks: Vec<Content>) -> Filebox {
        let mut fb = Filebox::new(name(title));
        let mut section = Section::new(name("Work"));
        let mut folder = Folder::new(name("Ideas"));
        let mut page = Page::new(name("Garden Plan"));
        page.blocks = blocks.into_iter().map(Block::new).collect();
        folder.pages.push(page);
        section.folders.push(folder);
        fb.sections.push(section);
        fb
    }

    fn text(html: &str) -> Content {
        Content::Text { html: html.into() }
    }

    /// The text around each match in a page holding `html`.
    fn search_text(html: &str, phrase: &str) -> Vec<(String, String, String)> {
        find(&filebox("Box", vec![text(html)]), phrase)
            .into_iter()
            .map(|h| (h.before, h.found, h.after))
            .collect()
    }

    fn found(html: &str, phrase: &str) -> bool {
        !search_text(html, phrase).is_empty()
    }

    #[test]
    fn every_kind_of_content_is_found() {
        let mut table = Table::default();
        table.set(1, 0, "<b>tomatoes</b>");
        let fb = filebox(
            "Box",
            vec![
                text("<p>water daily</p>"),
                Content::Table(table),
                Content::Image {
                    attachment: Uuid::new_v4(),
                    caption: "Back fence".into(),
                },
                Content::File {
                    attachment: Uuid::new_v4(),
                    file_name: "seeds.pdf".into(),
                },
                Content::Code {
                    text: "x = 1\nlet  soil = 2".into(),
                },
            ],
        );
        for phrase in [
            "garden plan",
            "Water",
            "TOMATOES",
            "fence",
            "seeds.pdf",
            "let soil",
            "  water   daily ",
        ] {
            let hits = find(&fb, phrase);
            assert_eq!(hits.len(), 1, "{phrase}");
            assert_eq!(hits[0].path, "Box > Work > Ideas > Garden Plan");
            assert_eq!(hits[0].page, fb.sections[0].folders[0].pages[0].id);
        }
        for phrase in ["missing", "", "  "] {
            assert!(find(&fb, phrase).is_empty(), "{phrase:?}");
        }
    }

    #[test]
    fn phrases_match_across_formatting_but_not_across_lines() {
        assert!(found(
            "<p>one <b>tw</b>o <a href=\"x\">three</a></p>",
            "one two three"
        ));
        assert!(found("<p>one&nbsp; two</p>", "one two"));
        assert!(found("<p>planning</p>", "plan"));
        assert!(!found("<p>one</p><p>two</p>", "one two"));
        assert!(!found("one<br>two", "one two"));
        assert!(!found("<ul><li>one</li><li>two</li></ul>", "onetwo"));

        let mut table = Table::default();
        table.set(0, 0, "one");
        table.set(0, 1, "two");
        let fb = filebox("Box", vec![Content::Table(table)]);
        assert!(find(&fb, "one two").is_empty() && find(&fb, "onetwo").is_empty());
    }

    #[test]
    fn markup_is_not_text() {
        let html = "<p><span style=\"color:red\">a &lt;b&gt; &amp;amp; c</span>\
                    <a href=\"https://e.com/?x>secret\">link</a></p>";
        for phrase in ["span", "color", "secret", "href", "&lt;"] {
            assert!(!found(html, phrase), "{phrase}");
        }
        assert!(found(html, "a <b> &amp; c"));
    }

    #[test]
    fn case_is_ignored_for_accented_letters() {
        let hits = search_text("<p>İstanbul CAFÉ open</p>", "café");
        assert_eq!(hits[0].1, "CAFÉ");
    }

    #[test]
    fn a_page_gives_one_hit_cut_around_its_first_match() {
        let html = format!(
            "<p>{} needle {} needle</p>",
            "a".repeat(60),
            "b".repeat(200)
        );
        let hits = search_text(&html, "needle");
        assert_eq!(
            hits,
            [(
                format!("...{} ", "a".repeat(39)),
                "needle".to_string(),
                format!(" {}...", "b".repeat(99))
            )]
        );
        assert_eq!(
            search_text("<p>a needle here</p>", "needle"),
            [("a ".into(), "needle".into(), " here".into())]
        );
    }

    #[test]
    fn every_stored_filebox_is_searched_past_unreadable_ones() {
        let dir = tempfile::tempdir().unwrap();
        let store = FsStore::open(dir.path()).unwrap();
        let boxes = ["One", "Two", "Bad"].map(|n| filebox(n, vec![text("<p>needle</p>")]));
        for fb in &boxes {
            block_on(store.save(fb)).unwrap();
        }
        let page = boxes[2].sections[0].folders[0].pages[0].id;
        let file = dir.path().join(format!("{}/pages/{page}.md", boxes[2].id));
        std::fs::write(file, [0xff]).unwrap();

        let (hits, errors) = block_on(search(&store, "needle")).unwrap();
        let found: Vec<_> = hits.iter().map(|h| (h.filebox, h.path.as_str())).collect();
        assert_eq!(
            found,
            [
                (boxes[0].id, "One > Work > Ideas > Garden Plan"),
                (boxes[1].id, "Two > Work > Ideas > Garden Plan"),
            ]
        );
        assert_eq!(errors.len(), 1);
        assert!(errors[0].starts_with("Bad: "));
    }
}
