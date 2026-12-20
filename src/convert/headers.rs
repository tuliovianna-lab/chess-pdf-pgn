//! Players, event, place and year of a game, from the lines of its title.

use std::sync::LazyLock;

use regex::{Captures, Match, Regex};

use crate::convert::notation::moves;

/// What a title says about its game. What it does not say stays empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameHeader {
    pub white: String,
    pub black: String,
    pub event: String,
    pub site: String,
    pub year: String,
    /// Ratings, when the book gives them.
    pub white_elo: String,
    pub black_elo: String,
}

static FOUR_DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d{4}\b").expect("valid pattern"));
/// "1988-89" and "1988/1989".
static SEASON: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d{4})[-–/]\d{2,4}\s*$").expect("valid pattern"));
/// "Ann White (2310)": a player and her rating, in a line of their own.
static RATED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\S.*?)\s*\((\d{3,4})\)$").expect("valid pattern"));
/// The small words that may come inside a name, as in "Ben van der Black" and "Ana de la Blanca".
const PARTICLES: [&str; 24] = [
    "van", "der", "den", "de", "da", "das", "do", "dos", "du", "del", "della", "di", "la", "le", "von", "zu", "ten",
    "ter", "y", "e", "bin", "al", "el", "dei",
];
static GAME_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:game|partida)\s+\d+").expect("valid pattern"));

/// A game may be as old as modern chess.
pub fn is_year(text: &str) -> bool {
    text.len() == 4 && text.parse::<u16>().is_ok_and(|year| (1500..2100).contains(&year))
}

fn last_year(text: &str) -> Option<Match<'_>> {
    FOUR_DIGITS.find_iter(text).filter(|m| is_year(m.as_str())).last()
}

pub fn has_year(text: &str) -> bool {
    last_year(text).is_some()
}

impl GameHeader {
    /// Fills event, place and year from a text like "City Team Championships, Lisbon 2004".
    pub fn set_event(&mut self, text: &str) {
        let (before, year) = match last_year(text) {
            Some(y) => (&text[..y.start()], y.as_str()),
            None => (text, ""),
        };
        let before = before.trim().trim_end_matches([',', '/', ' ']);
        let (event, site) = before.rsplit_once(',').unwrap_or((before, ""));
        self.event = event.trim().to_owned();
        self.site = site.trim().to_owned();
        self.year = year.to_owned();
    }
}

/// A line with a player and a rating: "Ann White (2310)" gives "Ann White" and "2310".
pub fn rated_player(line: &str) -> Option<(&str, &str)> {
    let c = RATED.captures(line.trim())?;
    let (name, rating) = (c.get(1)?.as_str(), c.get(2)?.as_str());
    // "D-♘b1-c3 (512)" is a move and how often it was played
    let letters = name.chars().all(|c| c.is_alphabetic() || " .-'’".contains(c));
    (letters && is_name(name)).then_some((name, rating))
}

/// "Ann White (2310)", "Ben Black (2205)" and "Lisbon Open 2004", each in a line. The names stay as they are printed,
/// because the surname is not always the last word.
fn read_rated(lines: &[&str]) -> Option<GameHeader> {
    let [white, black, event @ ..] = lines else { return None };
    let ((white, white_elo), (black, black_elo)) = (rated_player(white)?, rated_player(black)?);
    let mut header = GameHeader::default();
    header.set_event(&event.join(" "));
    (header.white, header.black) = (white.to_owned(), black.to_owned());
    (header.white_elo, header.black_elo) = (white_elo.to_owned(), black_elo.to_owned());
    Some(header)
}

/// Reads the lines of a title: "Game 3", "A.White-B.Black", "Lisbon 2004". `None` when it is not the title of a game.
pub fn read<S: AsRef<str>>(lines: &[S]) -> Option<GameHeader> {
    let trimmed: Vec<&str> = lines.iter().map(|l| l.as_ref().trim()).filter(|l| !l.is_empty()).collect();
    if let Some(header) = read_rated(&trimmed) {
        return Some(header);
    }
    let mut lines = lines.iter().map(|l| l.as_ref().trim()).filter(|l| !l.is_empty()).peekable();
    let numbered = lines.next_if(|l| GAME_NUMBER.is_match(l)).is_some();
    let line = lines.next()?;
    let (players, rest) = Players::read(line)?;
    let mut header = GameHeader::default();
    let event: Vec<&str> = std::iter::once(rest.as_str()).chain(lines).filter(|t| !t.is_empty()).collect();
    header.set_event(&event.join(" "));
    // "Smith-Morra Gambit" has the shape of two names: something else must say that it is a game
    if !numbered && header.year.is_empty() && (!players.look_like_people || looks_like_heading(line)) {
        return None;
    }
    (header.white, header.black) = (players.white, players.black);
    Some(header)
}

/// "Theory: ...", "7th round" and "MORRA GAMBIT" are not names.
fn looks_like_heading(line: &str) -> bool {
    let chars: Vec<char> = line.chars().collect();
    line.contains(':')
        || chars.windows(2).any(|w| w[0].is_ascii_digit() && w[1].is_alphabetic())
        || chars.windows(4).any(|w| w.iter().all(|c| c.is_uppercase()))
}

struct Players {
    white: String,
    black: String,
    /// The names are written apart ("Anna White – Ben Black") or with initials ("B.Black").
    look_like_people: bool,
}

impl Players {
    /// Also returns what follows the names in the same line.
    fn read(line: &str) -> Option<(Self, String)> {
        let words = line.split_whitespace().collect::<Vec<_>>().join(" ");
        let words = SEASON.replace(&words, |c: &Captures<'_>| if is_year(&c[1]) { &c[1] } else { &c[0] }.to_owned());
        // "12. A.White-B.Black", numbered in a list
        let text = match words.split_once(". ") {
            Some((n, rest)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => rest,
            _ => &words,
        };
        if text.chars().count() > 110 || moves(text).iter().any(|m| m.numbered) {
            return None;
        }
        let (white, after, spaced) = cut(text)?;
        let (black, rest) = if has_year(after) { name_before_event(after) } else { (after.trim_end_matches(','), "") };
        if !is_name(white) || !is_name(black) {
            return None;
        }
        let with_initial = initials(white).is_some() || initials(black).is_some();
        // whole names are turned around only when both are whole: "Lin Meiyu" next to "B.White" stays as it is
        let whole = !with_initial && white.contains(' ') && black.contains(' ');
        let players = Self {
            white: surname_first(white, whole),
            black: surname_first(black, whole),
            look_like_people: spaced || with_initial,
        };
        Some((players, rest.to_owned()))
    }
}

/// At most five words without a year. Small words may come first, as in "van Black", and in the middle the ones that
/// names have. One other is a name broken by the reading, as "Whi teman"; "Keeping both bishops in a closed" is not a
/// name.
fn is_name(text: &str) -> bool {
    let mut words = text.split(' ').skip_while(|w| w.starts_with(char::is_lowercase));
    let others = text.split(' ').filter(|w| w.starts_with(char::is_lowercase) && !is_particle(w)).count();
    let small_words_of_names = others <= 1;
    words.next().is_some_and(|w| w.starts_with(char::is_uppercase))
        && text.split(' ').count() <= 5
        && !has_year(text)
        && small_words_of_names
}

/// "van" and "J.van", but not "with".
fn is_particle(word: &str) -> bool {
    let word = word.rsplit('.').next().unwrap_or(word);
    PARTICLES.contains(&word)
}

/// Cuts "White - Black" at the dash between the names, and tells whether it has spaces around. Names may have dashes of
/// their own, so the dash must have spaces, or come before an initial, or be the only one.
fn cut(text: &str) -> Option<(&str, &str, bool)> {
    let dashes: Vec<(usize, usize)> =
        text.char_indices().filter(|(_, c)| matches!(c, '-' | '–' | '—')).map(|(i, c)| (i, i + c.len_utf8())).collect();
    let spaced = dashes.iter().find(|&&(i, j)| text[..i].ends_with(' ') && text[j..].starts_with(' '));
    let before_initial = || dashes.iter().find(|&&(_, j)| initials(&text[j..]).is_some());
    let only = || dashes.first().filter(|_| dashes.len() == 1);
    let &(i, j) = spaced.or_else(before_initial).or_else(only)?;
    Some((text[..i].trim(), text[j..].trim(), spaced.is_some()))
}

/// The initials that open a name, and the rest of it: "A.B." and "White" in "A.B.White".
fn initials(name: &str) -> Option<(&str, &str)> {
    let mut at = 0;
    while let Some(dot) = name[at..].find('.') {
        let mut piece = name[at..at + dot].trim_start_matches([' ', '-']).chars();
        // "J", "Th", "Alx"
        let short = piece.clone().count() <= 3;
        if !short || !piece.next().is_some_and(char::is_uppercase) || !piece.all(char::is_lowercase) {
            break;
        }
        at += dot + 1;
    }
    let rest = name[at..].trim_start();
    (at > 0 && rest.starts_with(char::is_alphabetic)).then(|| (name[..at].trim(), rest))
}

/// Where the second name ends in "O.Black Lisbon Olympiad 2004": at the first capitalised word after the initials.
/// Small words before it belong to the surname, as in "J.van der Black corr. 1988".
fn name_before_event(text: &str) -> (&str, &str) {
    let mut end = initials(text).map_or(0, |(_, rest)| text.len() - rest.len());
    for word in text[end..].split(' ') {
        end += word.len();
        if !word.starts_with(char::is_lowercase) {
            break;
        }
        end += 1;
    }
    let end = end.min(text.len());
    (text[..end].trim_end_matches(','), text[end..].trim())
}

/// "B.Black" becomes "Black, B."; "Ben van Black" becomes "van Black, Ben" when `whole`.
fn surname_first(name: &str, whole: bool) -> String {
    if let Some((first, surname)) = initials(name) {
        return format!("{surname}, {first}");
    }
    // "Engine 6" is not a first name and a surname
    if !whole || name.contains(',') || !name.ends_with(char::is_alphabetic) {
        return name.to_owned();
    }
    // the surname is the last word, with the small words right before it
    let words: Vec<&str> = name.split(' ').collect();
    let mut start = words.len() - 1;
    while start > 1 && words[start - 1].starts_with(char::is_lowercase) {
        start -= 1;
    }
    format!("{}, {}", words[start..].join(" "), words[..start].join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(lines: &[&str]) -> [String; 5] {
        let h = read(lines).unwrap_or_else(|| panic!("{lines:?}"));
        [h.white, h.black, h.event, h.site, h.year]
    }

    #[test]
    fn years() {
        assert!(has_year("Lisbon 2004") && has_year("1500") && is_year("2099"));
        assert!(!has_year("page 1499") && !has_year("2100") && !has_year("12004") && !is_year("+200"));
    }

    #[test]
    fn title_in_several_lines() {
        let title = ["Game 3", "A.White-B.Black", "City Team Championships, Lisbon 2004"];
        assert_eq!(fields(&title), ["White, A.", "Black, B.", "City Team Championships", "Lisbon", "2004"]);
    }

    #[test]
    fn event_in_the_line_of_the_players() {
        let title = ["Game 7", "A.White-O.Black Lisbon Olympiad 2004"];
        assert_eq!(fields(&title), ["White, A.", "Black, O.", "Lisbon Olympiad", "", "2004"]);
        assert_eq!(fields(&["White-Black, Paris 1992"]), ["White", "Black", "Paris", "", "1992"]);
        let title = ["12. J.R.White-J.van der Black corr. 1988-89"];
        assert_eq!(fields(&title), ["White, J.R.", "van der Black, J.", "corr.", "", "1988"]);
    }

    #[test]
    fn whole_names() {
        assert_eq!(fields(&["Anna White – Ben van Black"])[..2], ["White, Anna", "van Black, Ben"]);
        assert_eq!(fields(&["Game 2", "B.White-Lin Meiyu", "Paris (rapid) 2008"])[..2], ["White, B.", "Lin Meiyu"]);
        assert_eq!(fields(&["Game 2", "Engine 6-Engine 6", "Paris 2008"])[..2], ["Engine 6", "Engine 6"]);
        assert_eq!(fields(&["M.White-Brown – T.Black"])[..2], ["White-Brown, M.", "Black, T."]);
    }

    #[test]
    fn players_with_ratings_in_lines_of_their_own() {
        let h = read(&["Ana de la Blanca (2210)", "Ben Black (1998)", "Lisbon Open 2017"]).expect("a game");
        assert_eq!([h.white, h.black, h.event, h.year], ["Ana de la Blanca", "Ben Black", "Lisbon Open", "2017"]);
        assert_eq!([h.white_elo, h.black_elo], ["2210", "1998"]);
        assert_eq!(read(&["The rook endings (part 2)", "Ben Black (1998)", "Lisbon 2021"]), None);
        assert_eq!(rated_player("Keeping both bishops in a closed (2021)"), None);
        assert_eq!(rated_player("D-♘b1-c3 (512)"), None);
        assert_eq!(rated_player("Ann O'White-Smith (2001)"), Some(("Ann O'White-Smith", "2001")));
    }

    #[test]
    fn what_looks_like_a_game_and_is_not() {
        for text in [
            "Theory: Smith-Morra Gambit",
            "The Caro-Kann Defence",
            "A: 9 gxh7+?!",
            "1 e4 d5 2 exd5",
            "Introduction",
            "MORRA – GAMBIT",
            "Part 1 - Keeping both bishops in a closed",
        ] {
            assert_eq!(read(&[text]), None, "{text}");
        }
    }
}
