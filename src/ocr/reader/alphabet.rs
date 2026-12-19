//! The characters that the text network knows. The order is the one of its outputs and cannot change.

/// Kings, queens, rooks, bishops and knights printed in algebraic notation.
pub(super) const FIGURINES: &str = "♔♕♖♗♘";

const PUNCTUATION: &str = r##"!"#$%&'()*+,-./:;<=>?@[\]^_`{|}~"##;
const CHESS: &str = "±∓∞⩲⩱⯹½→↑⇆□△⌓⊙⊕†"; // ⯹ is compensation for the material
const TYPOGRAPHY: &str = "–—¿¡©°§•";
const ACCENTS: &str = "áàâãäåæçéèêëíìîïñóòôõöøœúùûüýÿßčćđěğıłńňőřśşšťůűźżžÁÀÂÃÄÅÆÇÉÈÊËÍÌÎÏÑÓÒÔÕÖØŒÚÙÛÜÝČĆĐŁŚŞŠŹŻŽ";
const ADDED: &str = "✓⁰¹²³⁴⁵⁶⁷⁸⁹";

/// The characters in the order of the outputs of the network, after the first one, which stands for nothing.
pub fn alphabet() -> Vec<char> {
    let plain = std::iter::once(' ').chain('0'..='9').chain('a'..='z').chain('A'..='Z');
    plain.chain([PUNCTUATION, FIGURINES, CHESS, TYPOGRAPHY, ACCENTS, ADDED].iter().flat_map(|s| s.chars())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_character_comes_twice() {
        let all = alphabet();
        let unique: std::collections::HashSet<char> = all.iter().copied().collect();
        assert_eq!((all.len(), unique.len()), (225, 225));
        assert_eq!((all[11], all[95], all[224]), ('a', '♔', '⁹'));
    }
}
