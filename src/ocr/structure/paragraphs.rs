//! Puts the lines of the book together in paragraphs and headings.

use std::collections::HashSet;
use std::sync::LazyLock;

use crate::book::{Block, Kind, Run};
use regex::Regex;

use super::headings::{Placed, is_label, margins, running_heads, titles};
use super::spacing::{tidy, without_speck};
use super::style::Style;
use super::vocabulary::Vocabulary;
use crate::ocr::page::{Area, Diagram, Item, Line, Page, Side, Word};
use crate::ocr::reading_order::is_number_of;

static ITEM_OF_LIST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z][0-9]*\)").unwrap());

/// Blocks of the whole book, in reading order.
pub fn build(pages: &[Page]) -> Vec<Block> {
    let style = Style::of(pages);
    let pages: Vec<Page> = pages
        .iter()
        .map(|p| Page { items: p.items.iter().map(|i| without_margin_dirt(i, &style)).collect(), ..*p })
        .collect();
    let heads = running_heads(&pages, &style);
    let mut builder = Builder {
        style,
        vocabulary: Vocabulary::of_lines(pages.iter().flat_map(Page::lines).map(|l| l.text.as_str())),
        justified: is_justified(&pages, &heads, &style),
        out: Vec::new(),
        open: None,
        last: None,
    };
    for (n, page) in pages.iter().enumerate() {
        builder.add_page(n, page, &heads[n]);
    }
    finish(builder.out)
}

/// Spacing, text, confidence and levels, which depend on the whole book.
fn finish(mut blocks: Vec<Block>) -> Vec<Block> {
    // counted again: the pieces of the words divided at the end of a line are gone
    let texts: Vec<String> = blocks.iter().map(text_of).collect();
    let vocabulary = Vocabulary::of_text(texts.iter().map(String::as_str));
    let mut sizes: Vec<u32> = blocks.iter().filter_map(|b| b.level).collect();
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    let mut groups: Vec<u32> = Vec::new();
    for size in sizes {
        if groups.last().is_none_or(|&g| f64::from(size) < 0.88 * f64::from(g)) {
            groups.push(size);
        }
    }
    for b in &mut blocks {
        for run in &mut b.runs {
            run.text = tidy(&run.text, &vocabulary);
        }
        b.text = text_of(b);
        b.confidence = format!("{:.3}", b.confidence).parse().expect("a number");
        b.level = b.level.map(|size| groups.iter().filter(|&&g| size <= g).count() as u32);
    }
    blocks
}

fn text_of(block: &Block) -> String {
    block.runs.iter().map(|r| r.text.as_str()).collect()
}

fn block(kind: Kind, page: u32, area: Area) -> Block {
    Block {
        kind,
        page,
        area,
        confidence: 1.0,
        text: String::new(),
        runs: Vec::new(),
        level: None,
        fen: None,
        to_move: None,
        warnings: Vec::new(),
    }
}

/// A diagram does not end the paragraph around it: whether the last line is full decides.
fn diagram_block(page: u32, d: &Diagram) -> Block {
    let side = if d.to_move == Some(Side::Black) { 'b' } else { 'w' };
    let fen = if d.placement.is_empty() { String::new() } else { format!("{} {side} - - 0 1", d.placement) };
    Block {
        confidence: d.confidence,
        fen: Some(fen),
        to_move: d.to_move,
        warnings: d.warnings.clone(),
        ..block(Kind::Diagram, page, d.area)
    }
}

/// Which lines of the page are the number of the diagram that follows them.
fn numbers_of_diagrams(items: &[Item]) -> HashSet<usize> {
    let mut lines = 0;
    let mut out = HashSet::new();
    for (k, item) in items.iter().enumerate() {
        let Item::Line(line) = item else { continue };
        if let Some(Item::Diagram(d)) = items.get(k + 1)
            && is_number_of(line, d)
        {
            out.insert(lines);
        }
        lines += 1;
    }
    out
}

/// The last line put in a block.
#[derive(Clone, Debug)]
struct Last {
    page: usize,
    line: Line,
    /// Whether it reaches the right margin, so that the text goes on.
    full: bool,
    /// In a justified book, the end of a sentence short of the margin is the end of the paragraph.
    ends: bool,
}

struct Builder {
    style: Style,
    vocabulary: Vocabulary,
    justified: bool,
    out: Vec<Block>,
    /// The paragraph that may still go on.
    open: Option<usize>,
    last: Option<Last>,
}

impl Builder {
    fn add_page(&mut self, n: usize, page: &Page, heads: &HashSet<usize>) {
        let style = self.style;
        let lines: Vec<&Line> = page.lines().collect();
        let edges = margins(&lines, &style);
        let weights: Vec<Vec<bool>> = lines.iter().map(|l| style.bold_words(l)).collect();
        let numbers = numbers_of_diagrams(&page.items);
        let bodies: Vec<usize> = (0..lines.len()).filter(|i| !heads.contains(i) && !numbers.contains(i)).collect();
        // distance between two lines, when the second is lower
        let step = |a: Option<&usize>, b: Option<&usize>| match (a, b) {
            (Some(&a), Some(&b)) if lines[b].area[3] > lines[a].area[3] => {
                f64::from(lines[b].area[3] - lines[a].area[3])
            }
            _ => 9999.0,
        };
        let placed: Vec<Placed<'_>> = bodies
            .iter()
            .enumerate()
            .map(|(k, &i)| Placed {
                line: lines[i],
                margins: edges[i],
                above: step(k.checked_sub(1).and_then(|k| bodies.get(k)), Some(&i)),
                below: step(Some(&i), bodies.get(k + 1)),
                bolds: &weights[i],
            })
            .collect();
        let is_title = titles(&placed, &style);

        let (mut line_at, mut body_at) = (0, 0);
        for item in &page.items {
            let line = match item {
                Item::Line(line) => line,
                Item::Diagram(d) => {
                    self.out.push(diagram_block(page.number, d));
                    continue;
                }
            };
            line_at += 1;
            if numbers.contains(&(line_at - 1)) {
                let mut number = block(Kind::Paragraph, page.number, line.area);
                append(&mut number, line, &weights[line_at - 1], &self.vocabulary);
                self.out.push(number);
                self.open = None; // what is above the diagram is about it, and the text does not go on below
                continue;
            }
            if heads.contains(&(line_at - 1)) {
                let mut head = block(Kind::RunningHead, page.number, line.area);
                append(&mut head, line, &vec![false; line.words.len()], &self.vocabulary);
                self.out.push(head);
                continue;
            }
            let k = body_at;
            body_at += 1;
            if is_title[k] {
                self.add_title(n, page.number, placed[k]);
            } else {
                let next = placed.get(k + 1).copied().filter(|_| !is_title[k + 1]);
                self.add_line(n, page, placed[k], next);
            }
        }
    }

    fn add_title(&mut self, n: usize, page: u32, here: Placed<'_>) {
        let (line, style) = (here.line, self.style);
        let size = line.size.round_ties_even() as u32;
        let tolerance = if here.is_centred(&style) { 0.25 } else { 0.12 };
        let previous = self.out.last_mut().filter(|b| b.kind == Kind::Heading && b.page == page);
        match (previous, &self.last) {
            (Some(previous), Some(last))
                if here.above > 0.0
                    && here.above < 2.2 * line.size / style.size * style.leading
                    && !is_label(&line.text)
                    && (line.size - last.line.size).abs() < tolerance * line.size =>
            {
                // a new line of the title, or the same sentence that did not fit?
                let cut = f64::from(last.line.area[2] - last.line.area[0]) > 0.7 * here.column()
                    || line.text.starts_with(char::is_lowercase)
                    || last.line.text.ends_with('-');
                if !cut && let Some(run) = previous.runs.last_mut() {
                    run.text.push('\n');
                }
                append(previous, line, here.bolds, &self.vocabulary);
                previous.level = previous.level.max(Some(size));
            }
            _ => {
                let mut heading = block(Kind::Heading, page, line.area);
                append(&mut heading, line, here.bolds, &self.vocabulary);
                heading.level = Some(size); // turned into 1, 2, 3 at the end
                self.out.push(heading);
            }
        }
        self.open = None;
        self.last = Some(Last { page: n, line: line.clone(), full: false, ends: true });
    }

    fn add_line(&mut self, n: usize, page: &Page, here: Placed<'_>, next: Option<Placed<'_>>) {
        let line = here.line;
        let open = match (self.open, &self.last) {
            (Some(at), Some(last)) if !self.starts_paragraph(n, page, here, next, last, &self.out[at]) => at,
            _ => {
                self.out.push(block(Kind::Paragraph, page.number, line.area));
                self.out.len() - 1
            }
        };
        self.open = Some(open);
        append(&mut self.out[open], line, here.bolds, &self.vocabulary);
        let short = f64::from(here.margins.1 - line.area[2]);
        let full = short < 0.12 * here.column() + self.style.size;
        let ends = self.justified && short > 1.5 * self.style.size && line.text.ends_with(['.', '!', '?']);
        self.last = Some(Last { page: n, line: line.clone(), full, ends });
    }

    /// Whether the line starts a paragraph, instead of going on with the open one.
    fn starts_paragraph(
        &self,
        n: usize,
        page: &Page,
        here: Placed<'_>,
        next: Option<Placed<'_>>,
        last: &Last,
        open: &Block,
    ) -> bool {
        let (line, style) = (here.line, self.style);
        let (left, right) = here.margins;
        let indent = |l: &Line| f64::from(l.area[0] - left);
        let indented = indent(line) > 0.6 * style.size;
        let same_column = last.page == n && line.area[1] > last.line.area[1];
        let spaced = same_column && here.above > 1.45 * style.leading && {
            // the space is not a diagram
            let low = f64::from(last.line.area[3]) - style.size;
            let high = f64::from(line.area[1]) + style.size;
            !page.items.iter().any(|d| {
                let bottom = f64::from(d.area()[3]);
                d.line().is_none() && low < bottom && bottom <= high
            })
        };

        let mut hanging = same_column
            && indented
            && f64::from(line.area[0] - last.line.area[0]) < 0.4 * style.size
            && indent(&last.line) > 0.6 * style.size;
        if hanging
            && self.justified
            && (!line.text.starts_with(char::is_lowercase) || ITEM_OF_LIST.is_match(&line.text))
        {
            // two first lines, one after the other, also stand in the same place:
            // "14...h5!? deserves attention." / "15 ♘f4 g6?! 16 h4!"
            let first = next.is_some_and(|after| {
                after.line.area[1] > line.area[1]
                    && here.below < 1.45 * style.leading
                    && indent(after.line).abs() < 0.6 * style.size
                    && open.area == last.line.area
            });
            hanging = !first && f64::from(right - last.line.area[2]) < style.size;
        }

        // from bold to regular, or the other way round
        let before = uniform(open.runs.iter().map(|r| r.bold));
        let now = uniform(here.bolds.iter().copied());
        let weight = matches!((before, now), (Some(a), Some(b)) if a != b);
        let ended = last.ends && !line.text.starts_with(char::is_lowercase);
        !last.full || ended || spaced || indented && !hanging || weight
    }
}

/// The weight of all the parts, if they have the same one.
fn uniform(mut bolds: impl Iterator<Item = bool>) -> Option<bool> {
    let first = bolds.next()?;
    bolds.all(|b| b == first).then_some(first)
}

/// Adds a line to a block.
fn append(block: &mut Block, line: &Line, bolds: &[bool], vocabulary: &Vocabulary) {
    let line = without_speck(line);
    let mut between = "";
    if let Some(last) = block.runs.last_mut()
        && !last.text.ends_with('\n')
    {
        let (left, space) = vocabulary.join(&last.text, &line.text);
        let kept = left.len();
        last.text.truncate(kept);
        between = space;
    }
    for (i, (word, &bold)) in line.words.iter().zip(bolds).enumerate() {
        let space = if i == 0 { between } else { " " };
        if let Some(last) = block.runs.last_mut() {
            last.text += space;
            if last.bold == bold {
                last.text += &word.text;
                continue;
            }
        }
        block.runs.push(Run { text: word.text.clone(), bold });
    }
    block.confidence = block.confidence.min(line.confidence);
}

/// Do most lines end exactly at the right margin? Short ones, such as moves alone and titles, say nothing about it.
fn is_justified(pages: &[Page], heads: &[HashSet<usize>], style: &Style) -> bool {
    let (mut flush, mut all) = (0_usize, 0_usize);
    for (page, heads) in pages.iter().zip(heads) {
        let lines: Vec<&Line> = page.lines().collect();
        for (i, (line, (left, right))) in lines.iter().zip(margins(&lines, style)).enumerate() {
            if !heads.contains(&i) && f64::from(line.area[2] - left) > 0.6 * f64::from(right - left) {
                all += 1;
                flush += usize::from(f64::from(right - line.area[2]) < 0.5 * style.size);
            }
        }
    }
    flush as f64 > 0.5 * all.max(1) as f64
}

/// A speck beyond the end of a line of the text makes its box too wide, and the line would look full: the last word
/// cannot be that long.
pub(super) fn without_margin_dirt(item: &Item, style: &Style) -> Item {
    let Item::Line(line) = item else { return item.clone() };
    let mut line = line.clone();
    // a letter is at most 0.8 of the type size wide, a figurine 1.2; the speck may also be glued to the last word
    let size = line.size;
    let end = |w: &Word| {
        let figurines = w.text.chars().filter(|c| "♔♕♖♗♘♙".contains(*c)).count();
        let letters = w.text.chars().count() - figurines;
        (f64::from(w.x0) + (0.8 * letters as f64 + 1.2 * figurines as f64 + 0.5) * size) as i32
    };
    if let Some((last, others)) = line.words.split_last()
        && (size - style.size).abs() <= 0.15 * style.size
        // a display type, wider than the text: a title
        && !others.iter().any(|w| w.x1 > end(w))
        && last.x0 < end(last)
        && end(last) < line.area[2]
    {
        line.area[2] = end(last);
    }
    Item::Line(line)
}
