//! `code-sync faq`: the tables of docs/FAQ.md, read at build time, so the
//! document and the command never disagree.

use serde::Serialize;

const FAQ_MD: &str = include_str!("../docs/FAQ.md");

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    /// `2.3`: section 2, third question; the number in the document.
    pub number: String,
    pub section: String,
    pub question: String,
    pub answer: String,
    /// The link target of the "More" column, e.g. `USAGE.md#daily`.
    pub more: String,
}

/// Every row of every table, in document order. `## N. Title` starts a section;
/// `| N.M | question | answer | [text](link) |` is a row.
pub fn entries() -> Vec<Entry> {
    let mut out = Vec::new();
    let mut section = String::new();
    for line in FAQ_MD.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            section = h.trim().to_string();
            continue;
        }
        let Some(row) = line.strip_prefix('|') else {
            continue;
        };
        // `\|` inside a cell is a literal bar, not a separator.
        let cells: Vec<String> = row
            .replace("\\|", "\u{0}")
            .split('|')
            .map(|c| plain(&c.replace('\u{0}', "|")))
            .collect();
        if cells.len() < 4 || !cells[0].starts_with(|c: char| c.is_ascii_digit()) {
            continue; // header, `|---|`, or something else
        }
        out.push(Entry {
            number: cells[0].clone(),
            section: section.clone(),
            question: cells[1].clone(),
            answer: cells[2].clone(),
            more: link(&cells[3]),
        });
    }
    out
}

/// Rows whose number, question or answer contains every word, ignoring case.
pub fn find(words: &[String]) -> Vec<Entry> {
    let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    entries()
        .into_iter()
        .filter(|e| {
            let text = format!("{} {} {}", e.number, e.question, e.answer).to_lowercase();
            words.iter().all(|w| text.contains(w.as_str()))
        })
        .collect()
}

/// A cell as text: no code backticks, trimmed.
fn plain(cell: &str) -> String {
    cell.replace('`', "").trim().to_string()
}

/// `[text](link)` -> `link`; anything else as is.
fn link(cell: &str) -> String {
    match (cell.find("]("), cell.ends_with(')')) {
        (Some(i), true) => cell[i + 2..cell.len() - 1].to_string(),
        _ => cell.to_string(),
    }
}
