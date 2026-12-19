//! The list of what should be checked by hand, page by page.

use std::collections::BTreeMap;

use crate::convert::{notation::with_letters, prose::PARAGRAPH};

/// What there is to check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Topic {
    /// Moves that did not fit in any position.
    InText,
    /// Moves whose number in the book was wrong.
    Renumbered,
    /// Played moves that did not fit in the game.
    PlayedUnplaced,
    /// Moves missing in the text, deduced from the next ones.
    Deduced,
    /// Diagrams whose position is not in the game.
    DiagramUnplaced,
    /// Labels of variations, such as "A)", that did not find their move.
    LabelUnplaced,
    /// Words that did not come out.
    Lost,
    /// Pieces of drawings read as text, left out of the PGN.
    Noise,
}

/// Something to check in the book.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Note {
    /// Page of the PDF, from 1.
    pub page: u32,
    /// What there is to check.
    pub topic: Topic,
    /// The moves or the words, as they are in the book. For a diagram, its pieces, as in a FEN.
    pub text: String,
}

/// Language of the list of what to check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Language {
    /// English.
    #[default]
    English,
    /// Portuguese.
    Portuguese,
}

impl Language {
    /// From a code such as "pt" or "en".
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "en" => Some(Self::English),
            "pt" => Some(Self::Portuguese),
            _ => None,
        }
    }
}

impl Topic {
    /// Its name, for people to read.
    pub fn name(self, language: Language) -> &'static str {
        let (english, portuguese) = match self {
            Self::InText => ("Move left in the text", "Lance que ficou no texto"),
            Self::Renumbered => ("Move number corrected", "Número de lance corrigido"),
            Self::PlayedUnplaced => ("Played move without a place", "Lance jogado sem lugar"),
            Self::Deduced => ("Missing move, deduced", "Lance que faltava, deduzido"),
            Self::DiagramUnplaced => ("Diagram without a place", "Diagrama sem lugar"),
            Self::LabelUnplaced => ("Label without a place", "Rótulo sem lugar"),
            Self::Lost => ("Words lost", "Palavras perdidas"),
            Self::Noise => ("Not text, left out", "Não é texto, ficou de fora"),
        };
        if language == Language::Portuguese { portuguese } else { english }
    }
}

/// The notes as a Markdown file.
pub(crate) fn markdown(title: &str, notes: &[Note], language: Language) -> String {
    let (check, page, nothing) = match language {
        Language::English => ("Check", "PDF page", "Nothing to check."),
        Language::Portuguese => ("Revisar", "Página do PDF", "Nada a revisar."),
    };
    let mut pages: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for note in notes {
        let text = with_letters(&note.text.replace(PARAGRAPH, " "));
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let line = format!("- **{}:** {text}", note.topic.name(language));
        let lines = pages.entry(note.page).or_default();
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    let body: Vec<String> =
        pages.iter().map(|(n, lines)| format!("## {page}: {n}\n\n{}\n", lines.join("\n"))).collect();
    let body = if body.is_empty() { format!("{nothing}\n") } else { body.join("\n") };
    format!("# {check}: {title}\n\n{body}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_by_page() {
        let note = |page, topic, text: &str| Note { page, topic, text: text.to_owned() };
        let notes = [note(12, Topic::InText, "3 ♖h8"), note(4, Topic::Noise, "–1"), note(12, Topic::InText, "3 ♖h8")];
        assert_eq!(
            markdown("Book", &notes, Language::English),
            "# Check: Book\n\n## PDF page: 4\n\n- **Not text, left out:** –1\n\n## PDF page: 12\n\n\
             - **Move left in the text:** 3 Rh8\n"
        );
        assert!(markdown("Livro", &[], Language::Portuguese).ends_with("Nada a revisar.\n"));
    }
}
