//! Divides the book: each game, introduction or chapter of theory becomes one game of the PGN.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    ops::Range,
    sync::LazyLock,
};

use regex::Regex;

use super::{
    blocks::{Block, Kind, Run},
    headers::{self, GameHeader, has_year, is_year},
    highlight::{main_text, plays_move},
    notation::{RESULTS, label, moves},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionKind {
    /// Introductions, theory and pages without games.
    Text,
    Game,
    /// Title page, contents and indexes: not part of the PGN.
    LeftOut,
}

#[derive(Clone, Debug)]
pub struct Section {
    pub kind: SectionKind,
    pub chapter: String,
    pub title: String,
    pub header: Option<GameHeader>,
    pub blocks: Vec<Block>,
    /// Page of the PDF where it starts.
    pub page: u32,
    opens_chapter: bool,
    /// A title such as "Model Game #1", that belongs to the game after it.
    presents_game: bool,
}

/// Longest title, in characters.
const SHORT: usize = 80;

macro_rules! pattern {
    ($name:ident, $pattern:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).expect("valid pattern"));
    };
}
pattern!(PRESENTS_GAME, r"(?i)\p{L}.*\b(?:game|partida)\s*#?\s*\d+$");
pattern!(THEORY_OF, r"(?i)^(?:theory|teoria)\s*:\s*\S");
pattern!(GAME_NUMBER, r"(?i)^(?:game|partida)\s+\d{1,3}$");
pattern!(NUMBERED_NAME, r"^(\d+)\s+(\D.{3,})$");

/// Words that make a title by themselves, in lower case and without accents.
struct Titles {
    whole: &'static [&'static str],
    /// Beginnings: the rest of the title may be anything.
    begins: &'static [&'static str],
}

const LEFT_OUT: Titles = Titles { whole: &["contents", "sumario"], begins: &["bibliograph", "index", "indice"] };
const PART_OF_CHAPTER: Titles = Titles {
    whole: &[
        "theory",
        "teoria",
        "exercise",
        "exercises",
        "solution",
        "solutions",
        "introduction",
        "introducao",
        "summary",
        "conclusion",
        "conclusao",
    ],
    begins: &[],
};
const FRONT_PAGE: Titles = Titles {
    whole: &[
        // who the book is for, and from
        "dedication",
        "dedicatoria",
        "acknowledgment",
        "acknowledgments",
        "acknowledgement",
        "acknowledgements",
        "agradecimentos",
        "about the author",
        "about the authors",
        // before the games
        "foreword",
        "prefacio",
        "preface",
        "prologue",
        "introduction",
        "how to use this book",
        // after them
        "afterword",
        "epilogue",
        "postscript",
    ],
    begins: &["key to symbols", "prefacio "],
};

impl Titles {
    fn has(&self, title: &str) -> bool {
        let title = plain(title);
        self.whole.contains(&title.as_str()) || self.begins.iter().any(|b| title.starts_with(b))
    }
}

/// In lower case, without the accents of Portuguese.
fn plain(text: &str) -> String {
    let without_accent = |c| match c {
        'á' | 'à' | 'â' | 'ã' => 'a',
        'é' | 'ê' => 'e',
        'í' => 'i',
        'ó' | 'ô' | 'õ' => 'o',
        'ú' => 'u',
        'ç' => 'c',
        _ => c,
    };
    text.to_lowercase().chars().map(without_accent).collect()
}

/// "Chapter 3", "Part Two".
fn names_chapter(line: &str) -> bool {
    let line = plain(line);
    let Some((word, which)) = line.split_once(char::is_whitespace) else { return false };
    let which = which.trim_start();
    ["capitulo", "chapter", "part", "parte", "section"].contains(&word)
        && !which.is_empty()
        && (which.chars().all(char::is_alphabetic) || which.chars().all(|c| c.is_ascii_digit()))
}

/// "The Main Line – Conclusion".
fn ends_in_conclusion(title: &str) -> bool {
    plain(title).strip_suffix("conclusion").is_some_and(|t| t.trim_end().ends_with(['-', '–', '—']))
}

/// OCR may spread the letters of a decorated title: "I n t r o d u c t i o n".
fn squeezed(text: &str) -> String {
    text.split_whitespace().collect()
}

/// The letters of a title, to compare two readings of it.
fn key(text: &str) -> String {
    text.chars().filter(|c| c.is_alphabetic()).flat_map(char::to_lowercase).collect()
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default().trim()
}

fn is_short(text: &str) -> bool {
    !text.is_empty() && text.chars().count() < SHORT
}

/// Whether a heading divides the book. "B21: 9 ♘e2" is a move with a label.
fn is_title(block: &Block) -> bool {
    block.kind == Kind::Heading && label(&block.text).is_none()
}

fn opens_chapter(block: &Block) -> bool {
    block.kind == Kind::Heading && names_chapter(first_line(&block.text))
}

/// Divides the blocks of a book. `book` is its title.
pub fn divide(mut blocks: Vec<Block>, book: &str) -> Vec<Section> {
    drop_stray_running_heads(&mut blocks);
    if !blocks.iter().any(|b| opens_chapter(b) && b.page > 6) {
        add_chapters_from_running_heads(&mut blocks);
    }
    let chapter_1 = blocks.iter().find(|b| opens_chapter(b)).map_or(0, |b| b.page);
    // an introduction whose title was taken for a running head
    let lost = blocks
        .iter()
        .position(|b| b.kind == Kind::RunningHead && b.page < chapter_1 && PART_OF_CHAPTER.has(&squeezed(&b.text)));
    if let Some(lost) = lost {
        blocks[lost].kind = Kind::Heading;
        blocks[lost].level = Some(6);
    }
    let (heads, blocks): (Vec<_>, Vec<_>) = blocks.into_iter().partition(|b| b.kind == Kind::RunningHead);
    let blocks = promote_titles(join_rated_titles(join_broken_headings(blocks)));
    let mut sections = Divider::new(book, &blocks).run(blocks);
    name_chapters(&mut sections, &heads, book);
    sections.retain(|s| !s.blocks.is_empty());
    sections
}

/// The top of a page recorded as a paragraph would enter in the middle of the sentence that comes from the page before.
fn drop_stray_running_heads(blocks: &mut Vec<Block>) {
    let names: HashSet<String> = blocks
        .iter()
        .filter(|b| b.kind == Kind::RunningHead || (b.kind == Kind::Heading && b.level.unwrap_or(9) <= 3))
        .map(|b| key(&b.text))
        .filter(|k| k.chars().count() > 4)
        .collect();
    let mut pages = HashSet::new();
    blocks.retain(|b| {
        let first = b.kind != Kind::RunningHead && pages.insert(b.page);
        !(first && b.kind == Kind::Paragraph && names.contains(&key(&b.text)))
    });
}

/// A book that does not write "Chapter 3" has the number at the top of the first page of the chapter: "3 Main Line with
/// 9...b5". The other pages repeat the name, with the page number.
fn add_chapters_from_running_heads(blocks: &mut Vec<Block>) {
    let heads: Vec<(&Block, String)> = blocks
        .iter()
        .filter(|b| matches!(b.kind, Kind::RunningHead | Kind::Heading))
        .map(|b| (b, b.text.replace('\n', " ").trim().to_owned()))
        .collect();
    let mut starts: Vec<Block> = Vec::new();
    for (head, text) in &heads {
        let next = starts.len() + 1;
        let Some(c) = NUMBERED_NAME.captures(text).filter(|c| c[1].parse() == Ok(next)) else { continue };
        let name = key(&c[2]);
        let repeated =
            |pages: Range<u32>| heads.iter().filter(|(b, t)| pages.contains(&b.page) && key(t) == name).count();
        if starts.last().is_some_and(|last| head.page <= last.page)
            || repeated(head.page + 1..u32::MAX) < 2
            || repeated(7..head.page) > 0
        {
            continue;
        }
        starts.push(Block {
            kind: Kind::Heading,
            level: Some(1),
            text: format!("Chapter {next}\n{}", &c[2]),
            runs: Vec::new(),
            ..(*head).clone()
        });
    }
    if starts.len() < 2 {
        return;
    }
    for title in starts {
        let at = blocks.iter().position(|b| b.page == title.page).expect("the page of a running head has blocks");
        blocks.insert(at, title);
    }
}

/// A heading too long for one line: its end, recorded as a paragraph, would begin the text. "position" after "Part 1 -
/// Keeping both bishops in a closed".
fn join_broken_headings(blocks: Vec<Block>) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    for block in blocks {
        let text = block.text.trim();
        let is_end = block.kind == Kind::Paragraph
            && block.runs.iter().all(|r| r.bold || r.text.trim().is_empty())
            && text.starts_with(char::is_lowercase)
            && is_short(text)
            && !text.contains('\n')
            && text.split(' ').all(|w| w.chars().all(char::is_alphabetic) && w.chars().count() > 1)
            && moves(text).is_empty();
        // a line that was full: not "Chapter 3", whose next line is the name of the chapter
        let is_full = |heading: &Block| {
            let line = heading.text.lines().last().unwrap_or_default();
            line.split_whitespace().count() >= 4 && !names_chapter(first_line(&heading.text))
        };
        match out.last_mut() {
            Some(heading)
                if is_end && heading.kind == Kind::Heading && heading.page == block.page && is_full(heading) =>
            {
                heading.text = format!("{} {text}", heading.text.trim_end());
                heading.runs.push(Run { text: format!(" {text}"), bold: true });
                heading.area[3] = heading.area[3].max(block.area[3]);
            }
            _ => out.push(block),
        }
    }
    out
}

/// A player with a rating, as the whole block or as its bold end.
fn rated_end(block: &Block) -> Option<usize> {
    if block.kind != Kind::Paragraph && block.kind != Kind::Heading {
        return None;
    }
    let name = block.runs.iter().rposition(|r| r.bold && !r.text.trim().is_empty())?;
    let end: String = block.runs[name..].iter().map(|r| r.text.as_str()).collect();
    headers::rated_player(&end)?;
    Some(name)
}

/// "Ann White (2310)", "Ben Black (2205)" and "Lisbon Open 2004" become the title of a game. The first line may have
/// been read as the end of the paragraph before it.
fn join_rated_titles(blocks: Vec<Block>) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut rest = VecDeque::from(blocks);
    while let Some(mut block) = rest.pop_front() {
        let second = rest.front().filter(|b| rated_end(b) == Some(0) && !b.text.trim().contains('\n'));
        let event = rest.get(1).filter(|b| b.kind == Kind::Paragraph && is_short(b.text.trim()) && has_year(&b.text));
        let (Some(name), Some(_), Some(_)) = (rated_end(&block), second, event) else {
            out.push(block);
            continue;
        };
        let mut title = block.clone();
        if name > 0 {
            let player = block.runs.split_off(name);
            block.text = block.runs.iter().map(|r| r.text.as_str()).collect::<String>().trim_end().to_owned();
            out.push(block);
            title.runs = player;
        }
        let lines: Vec<Block> = rest.drain(..2).collect();
        let first: String = title.runs.iter().map(|r| r.text.as_str()).collect();
        title.text = [first.trim(), lines[0].text.trim(), lines[1].text.trim()].join("\n");
        title.runs.extend(lines.iter().flat_map(|b| b.runs.iter().cloned()));
        title.kind = Kind::Heading;
        title.level = Some(6);
        title.area[3] = lines[1].area[3];
        out.push(title);
    }
    out
}

/// Titles recorded as paragraphs: "Game 23" and "Theory: 4 ♗c4". The lines that name a game become one block.
fn promote_titles(blocks: Vec<Block>) -> Vec<Block> {
    let words: HashSet<String> =
        blocks.iter().flat_map(|b| b.text.split_whitespace()).map(key).filter(|w| w.len() > 5).collect();
    let mut last = 0;
    let mut out = Vec::new();
    let mut rest = VecDeque::from(blocks);
    while let Some(mut block) = rest.pop_front() {
        let mut text = block.text.trim().to_owned();
        // "73. Whi teman – Blackburn" after "72. ...": a title that the OCR took for a paragraph
        let number = number_of_game(&text);
        let is_next = block.kind == Kind::Paragraph && number == Some(last + 1) && last > 0;
        if is_next {
            text = whole_words(&text, &words);
        }
        if is_next || block.kind == Kind::Heading {
            last = number.unwrap_or(last);
        }
        let numbered = GAME_NUMBER.is_match(&text);
        let named = block.starts_bold() && (THEORY_OF.is_match(&text) || PART_OF_CHAPTER.has(&text));
        if block.kind == Kind::Heading
            || (block.kind == Kind::Paragraph && is_short(&text) && (numbered || named || is_next))
        {
            block.text = if numbered { title_of_game(text, &mut rest) } else { text };
            block.kind = Kind::Heading;
            block.level = block.level.or(Some(6));
        }
        out.push(block);
    }
    out
}

/// The number in "73. White – Black".
fn number_of_game(text: &str) -> Option<u32> {
    let line = first_line(text);
    let number = line.split_once(". ")?.0.parse().ok()?;
    let players = headers::read(&[&format!("Game {number}"), line])?;
    (is_short(line) && !players.black.is_empty()).then_some(number)
}

/// "Whi teman" as one word, when the book also writes it so.
fn whole_words(text: &str, known: &HashSet<String>) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        let before = out.rsplit(' ').next().unwrap_or_default();
        let is_rest = word.starts_with(char::is_lowercase) && known.contains(&key(&format!("{before}{word}")));
        if !is_rest && !out.is_empty() {
            out.push(' ');
        }
        out += word;
    }
    out
}

/// Takes up to three blocks after "Game 23": the players, the event and the year.
fn title_of_game(title: String, rest: &mut VecDeque<Block>) -> String {
    let mut lines = vec![title];
    for _ in 0..3 {
        let known = headers::read(&lines);
        let Some(next) = rest.front().filter(|b| is_short(&b.text)) else { break };
        let more: Vec<String> = lines.iter().cloned().chain(next.text.lines().map(str::to_owned)).collect();
        let Some(header) = headers::read(&more) else { break };
        // after the players, only the line with the year
        if known.is_some_and(|k| !k.year.is_empty() || header.year.is_empty()) {
            break;
        }
        lines = more;
        rest.pop_front();
    }
    lines.join("\n")
}

struct Divider {
    sections: Vec<Section>,
    chapter: String,
    /// The level of the headings that divide the book, as far as the chapters show. Zero when unknown.
    top_level: u32,
}

impl Divider {
    fn new(book: &str, blocks: &[Block]) -> Self {
        let chapter = |b: &Block| is_title(b) && names_chapter(b.text.trim());
        let levels = (0..blocks.len())
            .filter(|&i| chapter(&blocks[i]) || (i > 0 && is_title(&blocks[i]) && chapter(&blocks[i - 1])))
            .map(|i| blocks[i].level.unwrap_or(9));
        let mut divider = Self { sections: Vec::new(), chapter: book.to_owned(), top_level: levels.min().unwrap_or(0) };
        // title page and copyright
        divider.open("Front matter", blocks.first().map_or(0, |b| b.page)).kind = SectionKind::LeftOut;
        divider
    }

    fn open(&mut self, title: &str, page: u32) -> &mut Section {
        self.sections.push(Section {
            kind: SectionKind::Text,
            chapter: self.chapter.clone(),
            title: title.to_owned(),
            header: None,
            blocks: Vec::new(),
            page,
            opens_chapter: false,
            presents_game: false,
        });
        self.current()
    }

    fn current(&mut self) -> &mut Section {
        self.sections.last_mut().expect("the front matter is always open")
    }

    fn run(mut self, blocks: Vec<Block>) -> Vec<Section> {
        let mut rest = VecDeque::from(blocks);
        while let Some(block) = rest.pop_front() {
            if is_title(&block) {
                self.add_title(block, &mut rest);
            } else {
                self.current().blocks.push(block);
            }
        }
        self.sections
    }

    fn add_title(&mut self, block: Block, rest: &mut VecDeque<Block>) {
        let lines: Vec<&str> = block.text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let title = lines.join(" ");
        let squeezed = squeezed(&title);
        if LEFT_OUT.has(&title) || LEFT_OUT.has(&squeezed) {
            self.open(&title, block.page).kind = SectionKind::LeftOut;
        } else if lines.first().is_some_and(|l| names_chapter(l)) {
            self.open_chapter(&lines, block.page, rest);
        } else if let Some(part) = part_of_chapter(&title, &squeezed) {
            // the introduction right after the title of the chapter is the section already open
            let current = self.current();
            if !current.blocks.is_empty() || current.title != "Introduction" {
                self.open(part, block.page);
            }
            part.clone_into(&mut self.current().title);
        } else if let Some(mut header) = headers::read(&lines) {
            complete_event(&mut header, rest);
            let presented = self.sections.pop_if(|s| s.presents_game).map_or_else(Vec::new, |s| s.blocks);
            let section = self.open(&title, block.page);
            section.kind = SectionKind::Game;
            section.header = Some(header);
            section.blocks = presented;
        } else if PRESENTS_GAME.is_match(&title) {
            let section = self.open(&title, block.page);
            section.presents_game = true;
            section.blocks.push(as_text(block));
        } else if (block.level.unwrap_or(9) <= self.top_level && block.page > 3)
            || FRONT_PAGE.has(&title)
            || FRONT_PAGE.has(&squeezed)
        {
            self.open(&title, block.page);
        } else {
            self.current().blocks.push(as_text(block));
        }
    }

    /// The name of the chapter is in the lines after "Chapter 3" or in the titles that follow.
    fn open_chapter(&mut self, lines: &[&str], page: u32, rest: &mut VecDeque<Block>) {
        let mut name: Vec<String> = lines[1..].iter().map(|l| (*l).to_owned()).collect();
        while rest.front().is_some_and(is_chapter_name) {
            name.extend(rest.pop_front().map(|b| b.text.replace('\n', " ").trim().to_owned()));
        }
        let name = if name.is_empty() { lines[0].to_owned() } else { name.join(" ") };
        name.trim_end_matches([':', ' ']).clone_into(&mut self.chapter);
        self.open("Introduction", page).opens_chapter = true;
    }
}

fn as_text(title: Block) -> Block {
    Block { kind: Kind::Paragraph, is_title: true, ..title }
}

fn part_of_chapter<'a>(title: &'a str, squeezed: &'a str) -> Option<&'a str> {
    if PART_OF_CHAPTER.has(squeezed) {
        return Some(squeezed);
    }
    (THEORY_OF.is_match(title) || ends_in_conclusion(title)).then_some(title)
}

fn is_chapter_name(block: &Block) -> bool {
    is_title(block)
        && !PART_OF_CHAPTER.has(&squeezed(&block.text))
        && !names_chapter(block.text.trim())
        && headers::read(&block.text.lines().collect::<Vec<_>>()).is_none()
}

/// The event may be in the short line after the players, and the year alone in the next one.
fn complete_event(header: &mut GameHeader, rest: &mut VecDeque<Block>) {
    if !header.event.is_empty() || !header.year.is_empty() {
        return;
    }
    let may_be_event = |text: &str| is_short(text) && !moves(text).iter().any(|m| m.numbered);
    let paragraph = |i: usize| {
        rest.get(i).filter(|b| b.kind == Kind::Paragraph).map_or_else(String::new, |b| b.text.trim().to_owned())
    };
    let (event, year) = (paragraph(0), paragraph(1));
    if let Some(next) = rest.front().filter(|b| may_be_event(&b.text) && has_year(&b.text)) {
        header.set_event(&next.text.replace('\n', " "));
        rest.pop_front();
    } else if is_year(&year) && may_be_event(&event) {
        header.set_event(&format!("{event} {year}"));
        rest.drain(..2);
    }
}

/// The name of a chapter is repeated at the top of its pages: the most frequent reading is better than the one of the
/// decorated title.
fn name_chapters(sections: &mut [Section], heads: &[Block], book: &str) {
    let starts: Vec<usize> = (0..sections.len())
        .filter(|&i| i == 0 || sections[i].opens_chapter || sections[i].chapter != sections[i - 1].chapter)
        .collect();
    for (n, &first) in starts.iter().enumerate().filter(|(_, i)| sections[**i].opens_chapter).collect::<Vec<_>>() {
        let last = starts.get(n + 1).copied().unwrap_or(sections.len());
        let end = sections.get(last).map_or(u32::MAX, |s| s.page);
        if let Some(name) = usual_running_head(heads, sections[first].page..end, book) {
            for section in &mut sections[first..last] {
                section.chapter.clone_from(&name);
            }
        }
    }
}

fn usual_running_head(heads: &[Block], pages: Range<u32>, book: &str) -> Option<String> {
    let names = heads.iter().map(|b| (b.page, without_page_number(&b.text))).filter(|(_, text)| {
        text.chars().count() > 4
            && key(text).chars().count() > 3
            && !PART_OF_CHAPTER.has(&squeezed(text))
            && key(text) != key(book)
    });
    let (inside, outside): (Vec<_>, Vec<_>) = names.partition(|(page, _)| pages.contains(page));
    let outside: HashSet<&str> = outside.into_iter().map(|(_, t)| t).collect();
    let inside: Vec<&str> = inside.into_iter().map(|(_, t)| t).filter(|t| !outside.contains(t)).collect();
    let mut count: HashMap<&str, usize> = HashMap::new();
    for text in &inside {
        *count.entry(text).or_default() += 1;
    }
    // of two equally frequent readings, the first one
    let most = count.values().copied().max().filter(|&n| n >= 3)?;
    inside.iter().find(|t| count[*t] == most).map(|t| (*t).to_owned())
}

/// "12 The Attack" and "The Attack 13".
fn without_page_number(text: &str) -> &str {
    let is_digit = |c: char| c.is_ascii_digit();
    let text = text.trim();
    let after = text.trim_start_matches(is_digit);
    let text = if after.starts_with(char::is_whitespace) { after.trim_start() } else { text };
    let before = text.trim_end_matches(is_digit);
    if before.ends_with(char::is_whitespace) { before.trim_end() } else { text }
}

impl Section {
    /// Whether a game starts from its first diagram: no text before it has the first move of White.
    pub fn starts_at_diagram(&self) -> bool {
        let first_move = |text: &str| moves(text).iter().any(|m| m.numbered && m.number == 1 && !m.black);
        let played = self.blocks.iter().find(|b| plays_move(b)).map(main_text);
        self.kind == SectionKind::Game
            && !played.is_some_and(|t| moves(&t).first().is_some_and(|m| m.number == 1 && !m.black))
            && self
                .blocks
                .iter()
                .find(|b| b.kind == Kind::Diagram || first_move(&b.text))
                .is_some_and(|b| b.kind == Kind::Diagram)
    }

    /// The result at the end of the game: in bold type, alone in its line or in the last paragraph. The results of other
    /// games, quoted in the comments, do not count.
    pub fn result(&self) -> &'static str {
        if self.kind != SectionKind::Game {
            return "*";
        }
        for (i, block) in self.blocks.iter().rev().filter(|b| !b.text.is_empty()).enumerate() {
            let text = block.text.trim();
            let counts = i == 0 || block.runs.last().is_some_and(|r| r.bold) || RESULTS.contains(&text);
            if let Some(result) = RESULTS.iter().find(|r| counts && text.ends_with(**r)) {
                return if *result == "½-½" { "1/2-1/2" } else { result };
            }
        }
        "*"
    }
}

/// Whether the line is of a table of contents: "A: 9 gxh7+?! 43", with the page at the end.
pub fn is_list_line(text: &str) -> bool {
    let is_number = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    let text = text.trim();
    let Some((name, rest)) = text.split_once([':', ')']) else { return false };
    let Some(digits) = name.strip_prefix(|c: char| c.is_ascii_uppercase()) else { return false };
    // a note may follow the page: "214 (the Old Line)"
    let line = if rest.ends_with(')') { rest.split_once(" (").map_or(rest, |(l, _)| l) } else { rest };
    let page = line.rsplit_once(' ').map_or("", |(_, page)| page);
    text.chars().count() < 90
        && is_number(digits)
        && rest.starts_with(' ')
        && (1..=3).contains(&page.len())
        && is_number(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::blocks::testing::{block, diagram, paragraph};

    fn heading(text: &str, level: u32) -> Block {
        Block { level: Some(level), ..block(Kind::Heading, 9, text) }
    }

    /// "chapter / white player or title" of each section.
    fn names(sections: &[Section]) -> Vec<String> {
        let name = |s: &Section| s.header.as_ref().map_or(s.title.clone(), |h| h.white.clone());
        sections.iter().map(|s| format!("{} / {}", s.chapter, name(s))).collect()
    }

    #[test]
    fn players_with_ratings_after_the_text_of_the_game_before() {
        let blocks = vec![
            heading("Part 1 - Keeping both bishops in a closed", 3),
            paragraph("**position**"),
            paragraph("Some advice first."),
            paragraph("**Ann White **(2150)"),
            paragraph("**Ben Black **(1830)"),
            paragraph("Lisbon Open 2009"),
            paragraph("**1.e4 e5 2.Nf3** and White won. **Carla Rook **(2005)"),
            paragraph("**Dora Knight **(1760)"),
            paragraph("Lisbon Open 2017"),
            paragraph("**1.d4 d5**"),
        ];
        let sections = divide(blocks, "Book");
        let games: Vec<&Section> = sections.iter().filter(|s| s.kind == SectionKind::Game).collect();
        let players: Vec<[&str; 2]> =
            games.iter().filter_map(|s| s.header.as_ref()).map(|h| [h.white.as_str(), h.black.as_str()]).collect();
        assert_eq!(players, [["Ann White", "Ben Black"], ["Carla Rook", "Dora Knight"]]);
        assert_eq!(games[0].blocks.last().map(|b| b.text.as_str()), Some("1.e4 e5 2.Nf3 and White won."));
        assert_eq!(games[1].header.as_ref().map(|h| h.year.as_str()), Some("2017"));
        let title = sections[0].blocks.first().map(|b| b.text.as_str());
        assert_eq!(title, Some("Part 1 - Keeping both bishops in a closed position"));
    }

    #[test]
    fn words_that_make_a_title() {
        for title in ["Chapter 3", "PART TWO", "Capítulo  12"] {
            assert!(names_chapter(title), "{title}");
        }
        for title in ["Chapter", "Part of the plan", "Chapter 3b", "Party 3"] {
            assert!(!names_chapter(title), "{title}");
        }
        assert!(LEFT_OUT.has("Index of Players") && LEFT_OUT.has("Sumário") && !LEFT_OUT.has("Contents of a plan"));
        assert!(
            PART_OF_CHAPTER.has("Conclusão")
                && PART_OF_CHAPTER.has("Solutions")
                && !PART_OF_CHAPTER.has("The solution")
        );
        assert!(
            FRONT_PAGE.has("Prefácio do autor")
                && FRONT_PAGE.has("Key to symbols used")
                && !FRONT_PAGE.has("Preface to a game")
        );
        assert!(ends_in_conclusion("The Main Line – Conclusion") && !ends_in_conclusion("Conclusion"));
    }

    #[test]
    fn chapters_games_and_theory() {
        let blocks = vec![
            heading("Chapter One", 4),
            heading("The Shield", 2),
            heading("Introduction", 6),
            paragraph("**1 e4 d5**"),
            paragraph("Game 1"),
            paragraph("**A.White-B.Black**"),
            heading("Paris 1997", 6),
            paragraph("**1 e4 e5**"),
            paragraph("**Theory: 4 ♗c4**"),
            paragraph("**1 e4 d5**"),
        ];
        let sections = divide(blocks, "Book");
        assert_eq!(
            names(&sections),
            ["The Shield / Introduction", "The Shield / White, A.", "The Shield / Theory: 4 ♗c4"]
        );
        assert_eq!(sections[1].header.as_ref().unwrap().year, "1997");
    }

    #[test]
    fn a_numbered_title_read_as_a_paragraph() {
        let blocks = vec![
            heading("7. White – Black", 6),
            paragraph("**1 e4**"),
            paragraph("8. Whi teman – Blackburn"),
            paragraph("**1 d4**"),
            paragraph("Whiteman – Blackburn was played later."),
            paragraph("20. Others – Nobody"),
        ];
        let sections = divide(blocks, "Book");
        assert_eq!(names(&sections), ["Book / White", "Book / Whiteman"]);
    }

    #[test]
    fn event_and_year_in_lines_of_their_own() {
        let blocks = vec![
            heading("A.White-B.Black", 6),
            paragraph("Team Championship"),
            paragraph("1992"),
            paragraph("**1 e4**"),
        ];
        let sections = divide(blocks, "Book");
        let header = sections[0].header.as_ref().unwrap();
        assert_eq!((header.event.as_str(), header.year.as_str()), ("Team Championship", "1992"));
        assert_eq!(sections[0].blocks.len(), 1);
    }

    #[test]
    fn front_pages_and_index() {
        let blocks = vec![
            paragraph("© 2001"),
            heading("Preface", 6),
            paragraph("Hello."),
            heading("I n d e x", 6),
            paragraph("Attack 3"),
        ];
        let sections = divide(blocks, "Book");
        assert_eq!(names(&sections), ["Book / Front matter", "Book / Preface", "Book / I n d e x"]);
        let kinds: Vec<SectionKind> = sections.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, [SectionKind::LeftOut, SectionKind::Text, SectionKind::LeftOut]);
    }

    #[test]
    fn chapters_numbered_at_the_top_of_the_page() {
        let tops =
            ["1 The Attack", "The Attack 11", "The Attack 12", "2 The Defence", "The Defence 14", "The Defence 15"];
        let blocks = tops
            .iter()
            .zip(10..)
            .flat_map(|(top, page)| [block(Kind::RunningHead, page, top), block(Kind::Paragraph, page, "Some text.")]);
        let sections = divide(blocks.collect(), "Book");
        // three readings are needed to change the name, and the first page has a different one
        assert_eq!(names(&sections), ["The Attack / Introduction", "The Defence / Introduction"]);
    }

    #[test]
    fn result_and_starting_position() {
        let game = |blocks| Section {
            kind: SectionKind::Game,
            chapter: String::new(),
            title: String::new(),
            header: None,
            blocks,
            page: 1,
            opens_chapter: false,
            presents_game: false,
        };
        let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
        let whole = ["**1 e4**", "White-Black, 1-0", "**40 ♕h7+ ½-½**", "A draw."].map(paragraph).to_vec();
        assert_eq!((game(whole.clone()).result(), game(whole).starts_at_diagram()), ("1/2-1/2", false));
        let fragment = vec![paragraph("White to move."), diagram(fen), paragraph("**30 e4** 1-0"), paragraph("End.")];
        assert_eq!((game(fragment.clone()).result(), game(fragment).starts_at_diagram()), ("*", true));
        assert!(!game(vec![paragraph("1 e4 e5"), diagram(fen)]).starts_at_diagram());
    }

    #[test]
    fn lines_of_a_list() {
        assert!(is_list_line("A: 9 gxh7+?! 43") && is_list_line("A: 5 b4!? 214 (the Old Line)"));
        assert!(!is_list_line("A: 9 gxh7+?!") && !is_list_line("B21: 9 ♘e2 0-0-0"));
    }
}
