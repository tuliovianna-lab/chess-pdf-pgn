//! Walks through the games of a PGN file, move by move: `cargo run --example walk_games games.pgn`.

use chess_pdf_pgn::{pgn, tree::Game};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: walk_games games.pgn")?;
    for game in pgn::read(&std::fs::read_to_string(path)?)? {
        println!("{} - {}", game.tag("White").unwrap_or("?"), game.tag("Black").unwrap_or("?"));
        for id in game.in_order() {
            let Some((number, black)) = game.move_number(id) else { continue };
            let kind = if game.is_alternative(id) { "variation" } else { "" };
            let signs: String = game.nags(id).iter().filter_map(|&n| pgn::sign_of(n)).collect();
            println!("{number}{} {}{signs}\t{}\t{kind}", if black { "..." } else { "." }, game.san(id), game.fen(id));
        }
        println!("final position: {}\n", game.fen(*game.main_line().last().unwrap_or(&Game::ROOT)));
    }
    Ok(())
}
