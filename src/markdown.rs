//! The book for people to read. The JSON has everything.

use crate::book::{Block, Kind, Run};

/// Writes the blocks as Markdown.
pub fn to_markdown(blocks: &[Block]) -> String {
    let mut out = Vec::new();
    let mut page = None;
    for b in blocks {
        if page != Some(b.page) {
            page = Some(b.page);
            out.push(format!("<!-- page {} -->", b.page));
        }
        match b.kind {
            Kind::Diagram => {
                let mut text = format!("`[diagram {}]`", b.fen.as_deref().unwrap_or_default());
                if !b.warnings.is_empty() {
                    text += &format!(" <!-- {} -->", b.warnings.join("; "));
                }
                out.push(text);
            }
            Kind::Heading => {
                let marks = "#".repeat(b.level.unwrap_or(1).min(6) as usize);
                out.push(format!("{marks} {}", b.text.trim().replace('\n', "<br>")));
            }
            Kind::Paragraph => {
                let text = |r: &Run| if r.bold { bold(&r.text) } else { escape(&r.text) };
                out.push(b.runs.iter().map(text).collect());
            }
            Kind::RunningHead => {}
        }
    }
    out.join("\n\n") + "\n"
}

fn escape(text: &str) -> String {
    text.replace('*', r"\*")
}

/// The spaces at the ends stay outside the marks.
fn bold(text: &str) -> String {
    let inner = text.trim();
    if inner.is_empty() {
        return text.to_owned();
    }
    let start = text.len() - text.trim_start().len();
    format!("{}**{}**{}", &text[..start], escape(inner), &text[start + inner.len()..])
}
