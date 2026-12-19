use super::*;
use crate::ocr::page::Side;

const DPI: f64 = 300.0;

/// Something that looks like a letter or a digit: a small frame.
fn letter(page: &mut Gray, x: i32, y: i32) {
    page.fill([x, y, x + 12, y + 17], 0);
    page.fill([x + 4, y + 4, x + 8, y + 13], 255);
}

fn disc(page: &mut Gray, x: i32, y: i32, radius: i32, filled: bool) {
    for (dx, dy) in (-radius..=radius).flat_map(|dx| (-radius..=radius).map(move |dy| (dx, dy))) {
        let distance = f64::from(dx).hypot(f64::from(dy));
        if distance <= f64::from(radius) && (filled || distance > f64::from(radius - 3)) {
            page.fill([x + dx, y + dy, x + dx + 1, y + dy + 1], 0);
        }
    }
}

/// A page with lines of text, and a board of 60-pixel squares at (300, 400).
fn board_page(shade: u8, frame: bool) -> Gray {
    let mut page = Gray::new(1100, 1600, 255);
    for (line, i) in (0..6).flat_map(|l| (0..40).map(move |i| (l, i))).filter(|(_, i)| i % 6 != 5) {
        letter(&mut page, 150 + 18 * i, 80 + 45 * line);
    }
    if frame {
        page.fill([297, 397, 783, 883], 0);
        page.fill([300, 400, 780, 880], 255);
    }
    for (row, column) in (0..8).flat_map(|r| (0..8).map(move |c| (r, c))) {
        let (x, y) = (300 + 60 * column, 400 + 60 * row);
        if (row + column) % 2 == 1 {
            page.fill([x, y, x + 60, y + 60], shade);
        }
        if [0, 1, 6].contains(&row) {
            disc(&mut page, x + 30, y + 30, 17, row != 6);
        }
    }
    for k in 0..8 {
        letter(&mut page, 262, 423 + 60 * k);
        letter(&mut page, 322 + 60 * k, 893);
    }
    page.fill([800, 850, 826, 876], 0); // black to move
    page
}

#[test]
fn a_board_is_found_and_erased() {
    for (shade, frame) in [(170, false), (235, true), (60, false)] {
        let page = board_page(shade, frame);
        let boards = find_boards(&page, DPI);
        assert_eq!(boards.len(), 1, "{shade} {frame} {boards:?}");
        let b = boards[0];
        assert!((b.x - 300.0).abs() < 4.0 && (b.y - 400.0).abs() < 4.0 && (b.sx - 60.0).abs() < 1.0);
        let mut out = page.clone();
        assert_eq!(erase_boards(&mut out, &boards), [Some(Side::Black)]);
        assert!(out.crop([0, 380, 1100, 1600]).data.iter().all(|&v| v == 255)); // also the coordinates and the marker
        assert_eq!(out.crop([0, 0, 1100, 380]), page.crop([0, 0, 1100, 380]));
    }
}

#[test]
fn the_next_column_is_not_taken_for_coordinates() {
    let mut page = board_page(170, false);
    page.fill([790, 0, 1100, 1600], 255);
    for (line, i) in (0..8).flat_map(|l| (0..12).map(move |i| (l, i))) {
        letter(&mut page, 800 + 18 * i, 423 + 60 * line); // starts where the coordinates would be
    }
    let mut out = page.clone();
    erase_boards(&mut out, &find_boards(&page, DPI));
    assert_eq!(out.crop([795, 400, 1100, 890]), page.crop([795, 400, 1100, 890]));
    assert!(out.crop([0, 400, 790, 890]).data.iter().all(|&v| v == 255)); // the real ones, on the left, still go
}

#[test]
fn text_is_not_a_board() {
    let mut page = board_page(170, false);
    page.fill([0, 380, 1100, 1600], 255);
    assert!(find_boards(&page, DPI).is_empty());
}

#[test]
fn a_marker_in_outline_is_white() {
    let mut page = board_page(170, false);
    page.fill([804, 854, 822, 872], 255);
    let boards = find_boards(&page, DPI);
    assert_eq!(erase_boards(&mut page, &boards), [Some(Side::White)]);
}

#[test]
fn a_disc_is_a_marker_unless_it_has_a_number() {
    for (filled, number, expected) in
        [(true, false, Some(Side::Black)), (false, false, Some(Side::White)), (false, true, None)]
    {
        let mut page = board_page(170, false);
        page.fill([800, 850, 826, 876], 255);
        disc(&mut page, 815, 860, 16, filled);
        if number {
            letter(&mut page, 809, 852);
        }
        let boards = find_boards(&page, DPI);
        assert_eq!(erase_boards(&mut page, &boards), [expected], "{filled} {number}");
    }
}

#[test]
fn a_board_is_straightened() {
    let mut page = Gray::new(1100, 1600, 255);
    for (row, column) in (0..8).flat_map(|r| (0..8).map(move |c| (r, c))).filter(|(r, c)| (r + c) % 2 == 1) {
        page.fill([300 + 60 * column, 400 + 60 * row, 360 + 60 * column, 460 + 60 * row], 170);
    }
    for size in [64, 32] {
        let board = Board { x: 300.0, y: 400.0, sx: 60.0, sy: 60.0, score: 0.0 };
        let cut = board.cut(&page, size);
        assert_eq!((cut.width, cut.height), (8 * size, 8 * size));
        let centre = |row: usize, column: usize| cut.at(column * size + size / 2, row * size + size / 2);
        assert_eq!([centre(0, 0), centre(0, 1), centre(7, 0), centre(7, 7)], [255, 170, 170, 255]);
    }
}
