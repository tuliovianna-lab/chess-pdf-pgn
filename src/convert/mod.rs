//! From the book to the games: moves, variations, comments and diagrams, each in its place.

pub(crate) mod analysis;
pub(crate) mod assembly;
pub(crate) mod blocks;
pub(crate) mod check;
pub(crate) mod cleanup;
pub(crate) mod finish;
pub(crate) mod headers;
pub(crate) mod highlight;
pub(crate) mod intro;
pub(crate) mod mentions;
pub(crate) mod notation;
pub(crate) mod origins;
pub(crate) mod prose;
pub(crate) mod sections;
pub(crate) mod skeleton;
pub(crate) mod sublines;

use std::collections::{BTreeMap, HashSet};

use self::assembly::{Assembled, assemble, writes_dots};
use self::blocks::{Block, Kind};
use self::notation::with_letters;
use self::prose::add;
use self::sections::{Section, SectionKind, divide, is_list_line};
use crate::{
    book::Book,
    pgn,
    review::{self, Language, Note, Topic},
    tree::Game,
};

/// What the book does not tell by itself. New fields may come: fill the rest with `..Options::default()`.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Title of the book, for the header of each game.
    pub title: String,
    /// Author of the book. May be empty.
    pub author: String,
}

/// The games of a book, and what to check in them.
#[derive(Clone, Debug, Default)]
pub struct Conversion {
    /// Title of the book.
    pub title: String,
    /// One for each game, chapter of theory or page of text.
    pub games: Vec<Game>,
    /// What should be checked by hand.
    pub notes: Vec<Note>,
}

impl Conversion {
    /// The PGN file, ready to be saved. The mark at the start tells the programs that it is UTF-8.
    pub fn pgn(&self) -> String {
        format!("\u{feff}{}", pgn::write_all(&self.games))
    }

    /// The list of what should be checked by hand, page by page, as Markdown.
    pub fn review(&self, language: Language) -> String {
        review::markdown(&self.title, &self.notes, language)
    }

    /// Moves in all the games, with the ones of the variations.
    pub fn count_moves(&self) -> usize {
        self.games.iter().map(|g| g.nodes().count() - 1).sum()
    }
}

/// Turns a book into games: one for each game, chapter of theory or page of text.
pub fn convert(book: Book, options: &Options) -> Conversion {
    convert_blocks(book.into(), options)
}

fn convert_blocks(book: blocks::Book, options: &Options) -> Conversion {
    let (blocks, pictures) = cleanup::prepare(book);
    let dots = writes_dots(&blocks);
    let mut out = Conversion { title: options.title.clone(), ..Conversion::default() };
    for section in divide(blocks, &options.title).into_iter().filter(|s| s.kind != SectionKind::LeftOut) {
        let tags = tags(&section, options);
        let Some((mut game, notes)) = game_of(section, dots) else { continue };
        game.tags = tags;
        game.set_tag("Round", (out.games.len() + 1).to_string());
        if let Some(fen) = game.starting_fen() {
            game.set_tag("SetUp", "1");
            game.set_tag("FEN", fen);
        }
        out.games.push(game);
        out.notes.extend(notes);
    }
    // pages of exercises show the position of games that come later in the book
    let starts: HashSet<String> = out.games.iter().map(|g| g.placement(Game::ROOT)).collect();
    out.notes.retain(|n| n.topic != Topic::DiagramUnplaced || !starts.contains(&n.text));
    let noise = |b: Block| Note { page: b.page, topic: Topic::Noise, text: b.text };
    out.notes.extend(pictures.into_iter().map(noise));
    out
}

fn tags(section: &Section, options: &Options) -> Vec<(String, String)> {
    let header = section.header.clone().unwrap_or_default();
    let or = |text: String, other: &str| if text.is_empty() { other.to_owned() } else { text };
    let mut tags = vec![
        ("Event", or(header.event, &options.title)),
        ("Site", or(header.site, "?")),
        ("Date", format!("{}.??.??", or(header.year, "????"))),
        ("Round", String::new()),
        ("White", or(header.white, &with_letters(&section.chapter))),
        ("Black", or(header.black, &with_letters(&section.title))),
        ("Result", section.result().to_owned()),
    ];
    for (tag, elo) in [("WhiteElo", header.white_elo), ("BlackElo", header.black_elo)] {
        if !elo.is_empty() {
            tags.push((tag, elo));
        }
    }
    if !options.author.is_empty() {
        tags.push(("Annotator", options.author.clone()));
    }
    tags.push(("SourceTitle", options.title.clone()));
    tags.into_iter().map(|(name, value)| (name.to_owned(), value)).collect()
}

/// The game of a section, without its tags. `None` when nothing is left in it.
fn game_of(mut section: Section, dots: bool) -> Option<(Game, Vec<Note>)> {
    section.blocks.retain(|b| b.kind == Kind::Diagram || !is_list_line(&b.text));
    let blocks = section.blocks.clone();
    let starts_at_diagram = section.starts_at_diagram();
    let (opening, rest) = prose::split(section);
    let start = rest.iter().position(|b| starts_at_diagram && b.kind == Kind::Diagram);
    let (text, noise) = prose::join(&prose::passages(&opening));
    let mut notes: Vec<Note> = noise.into_iter().map(|(page, text)| Note { page, topic: Topic::Noise, text }).collect();
    let assembled = assemble(rest.clone(), start, dots);
    // a section without played moves: the line that leads to its diagrams, if it finds a place for more of them
    if assembled.as_ref().is_none_or(|a| a.places.is_empty())
        && let Some((mut game, more)) = intro::from_diagrams(&blocks)
    {
        let placed = assembled.as_ref().map_or(0, |a| finish::count_diagrams(&a.game, &blocks));
        if finish::count_diagrams(&game, &blocks) > placed {
            notes.extend(more);
            notes.extend(finish::finish(&mut game, &blocks));
            return Some((game, notes));
        }
    }
    let Assembled { mut game, places, notes: more } = match assembled {
        Some(assembled) => assembled,
        None if text.is_empty() => return None,
        None => Assembled { game: Game::new(), places: BTreeMap::new(), notes: Vec::new() },
    };
    notes.extend(more);
    let first = add(&text, game.after(Game::ROOT));
    *game.after_mut(Game::ROOT) = first;
    notes.extend(finish::add_labels(&mut game, &rest, &places));
    notes.extend(finish::finish(&mut game, &blocks));
    Some((game, notes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::blocks::testing::{block, book, diagram, paragraph};

    #[test]
    fn exercises_show_games_that_come_later() {
        let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
        let notes = |exercise: &str| {
            let blocks = vec![
                block(Kind::Heading, 9, "Exercises"),
                paragraph("What should White play?"),
                diagram(exercise),
                block(Kind::Heading, 9, "1. White – Black, Paris 1997"),
                diagram(fen),
                paragraph("**20.e4 ♔d7**"),
            ];
            let out = convert_blocks(book(blocks), &Options::default());
            assert_eq!(out.games.len(), 2);
            out.notes.iter().filter(|n| n.topic == Topic::DiagramUnplaced).count()
        };
        assert_eq!((notes(fen), notes("4k3/8/8/8/8/8/3P4/4K3 w - - 0 1")), (0, 1));
    }
}
