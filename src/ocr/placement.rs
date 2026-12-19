//! Positions read from diagrams: writing them as FEN and spotting the impossible ones.

/// The first field of a FEN, from 64 squares in reading order; an empty one is a space.
pub fn to_placement(squares: &[char; 64]) -> String {
    let mut out = String::new();
    for (i, row) in squares.chunks(8).enumerate() {
        if i > 0 {
            out.push('/');
        }
        let mut empty = 0;
        for &piece in row {
            if piece == ' ' {
                empty += 1;
                continue;
            }
            if empty > 0 {
                out += &empty.to_string();
                empty = 0;
            }
            out.push(piece);
        }
        if empty > 0 {
            out += &empty.to_string();
        }
    }
    out
}

/// Reasons why a position cannot come from a game: a sign of a misread diagram.
pub fn problems(placement: &str) -> Vec<String> {
    let count = |piece: char| placement.matches(piece).count();
    let mut out = Vec::new();
    for (king, name) in [('K', "white"), ('k', "black")] {
        if count(king) != 1 {
            out.push(format!("{} {name} kings", count(king)));
        }
    }
    let mut rows = placement.split('/');
    if [rows.next(), rows.next_back()].iter().flatten().any(|r| r.contains(['P', 'p'])) {
        out.push("pawn on the first or last rank".to_owned());
    }
    for (pieces, name) in [(['Q', 'R', 'B', 'N', 'P'], "white"), (['q', 'r', 'b', 'n', 'p'], "black")] {
        let [queens, rooks, bishops, knights, pawns] = pieces.map(count);
        let promoted =
            queens.saturating_sub(1) + rooks.saturating_sub(2) + bishops.saturating_sub(2) + knights.saturating_sub(2);
        if pawns > 8 {
            out.push(format!("{pawns} {name} pawns"));
        } else if pawns + promoted > 8 {
            out.push(format!("too many {name} pieces"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squares_become_a_fen_field() {
        let mut squares = [' '; 64];
        for (at, piece) in [(0, 'r'), (4, 'k'), (7, 'r'), (60, 'K')] {
            squares[at] = piece;
        }
        assert_eq!(to_placement(&squares), "r3k2r/8/8/8/8/8/8/4K3");
    }

    #[test]
    fn impossible_positions() {
        assert!(problems("r3k2r/8/8/8/8/8/8/4K3").is_empty());
        assert_eq!(problems("r3k2P/8/8/8/8/8/8/8"), ["0 white kings", "pawn on the first or last rank"]);
        assert_eq!(problems("QQ2k3/PPPPPPPP/8/8/8/8/8/4K3"), ["too many white pieces"]);
    }
}
