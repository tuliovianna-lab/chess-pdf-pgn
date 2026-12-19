//! Where the diagrams go among the lines of a page.

use crate::ocr::page::{Area, Diagram, Item, Line, Side};

/// Whether two areas stand one above the other.
fn shares_column(a: Area, b: Area) -> bool {
    f64::from(a[2].min(b[2]) - a[0].max(b[0])) > 0.3 * f64::from((a[2] - a[0]).min(b[2] - b[0]))
}

fn middle(a: Area) -> f64 {
    f64::from(a[1] + a[3]) / 2.0
}

/// Whether the items read before the one below the diagram are a column to its left, which goes past the start of what
/// is under the diagram.
fn opens_column(between: &[Item], below: Area, diagram: Area, others: &[Area]) -> bool {
    let pending = others.iter().filter(|o| o[1] >= diagram[3] && shares_column(**o, diagram)).map(|o| f64::from(o[1]));
    let under = pending.fold(middle(below), f64::min);
    between.iter().all(|i| i.area()[2] <= diagram[0])
        && between.iter().map(|i| i.area()[3]).max().is_some_and(|bottom| f64::from(bottom) > under)
}

/// Whether a line stands beside a diagram, close to it.
fn is_beside(line: Area, diagram: Area) -> bool {
    f64::from(diagram[1]) < middle(line)
        && middle(line) < f64::from(diagram[3])
        && f64::from(gap_between(line, diagram)) < f64::from(diagram[2] - diagram[0]) / 3.0
}

fn gap_between(line: Area, diagram: Area) -> i32 {
    (diagram[0] - line[2]).max(line[0] - diagram[2])
}

/// The number of an exercise: "7", "12" or "12.".
fn is_number(text: &str) -> bool {
    let digits = text.strip_suffix('.').unwrap_or(text);
    (1..=3).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Whether a line is the number of the diagram that comes right after it in reading order.
pub fn is_number_of(line: &Line, diagram: &Diagram) -> bool {
    is_number(&line.text) && is_beside(line.area, diagram.area)
}

/// Inserts each diagram after the last line above it in the same column.
///
/// When only the header of the page is above it, the diagram opens its column and comes after the columns to its left.
/// The number printed beside a diagram comes right before it. A single letter there is the side to move ("W", "B"), and
/// any other sign alone, or several digits one above the other, is not text.
pub fn place_diagrams(lines: Vec<Line>, mut diagrams: Vec<Diagram>) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::with_capacity(lines.len() + diagrams.len());
    let mut numbers: Vec<Vec<Line>> = vec![Vec::new(); diagrams.len()];
    for line in lines {
        let alone = line.text.chars().count() == 1;
        let beside = (0..diagrams.len())
            .filter(|&i| (alone || is_number(&line.text)) && is_beside(line.area, diagrams[i].area))
            .min_by_key(|&i| gap_between(line.area, diagrams[i].area));
        let Some(i) = beside else {
            items.push(Item::Line(line));
            continue;
        };
        if is_number(&line.text) {
            numbers[i].push(line);
        } else if diagrams[i].to_move.is_none() {
            diagrams[i].to_move = match line.text.as_str() {
                "W" | "w" => Some(Side::White),
                "B" | "b" => Some(Side::Black),
                _ => None,
            };
        }
    }

    let areas: Vec<Area> = diagrams.iter().map(|d| d.area).collect();
    let mut diagrams: Vec<(Diagram, Vec<Line>)> = diagrams.into_iter().zip(numbers).collect();
    diagrams.sort_by_key(|(d, _)| (d.area[1].div_euclid(60), d.area[0]));
    // the numbers go in at the end: they would disturb the order of the other diagrams
    let mut numbered = Vec::new();
    for (d, mut beside) in diagrams {
        let at = position(&items, d.area, &areas);
        if beside.len() == 1 {
            numbered.extend(beside.pop().map(|line| (d.area, line)));
        }
        items.insert(at, Item::Diagram(d));
    }
    for (area, line) in numbered {
        let at = items.iter().position(|i| i.line().is_none() && i.area() == area).unwrap_or(items.len());
        items.insert(at, Item::Line(line));
    }
    items
}

fn position(items: &[Item], d: Area, diagrams: &[Area]) -> usize {
    let area = |i: usize| items[i].area();
    let mates: Vec<usize> = (0..items.len()).filter(|&i| shares_column(area(i), d)).collect();
    // the closest one, not the last: a column may come twice in a page with a full-width title in the middle
    let mut closest: Option<usize> = None;
    for &i in mates.iter().filter(|&&i| middle(area(i)) < middle(d)) {
        if closest.is_none_or(|c| area(i)[3] > area(c)[3]) {
            closest = Some(i);
        }
    }
    let mut at = if let Some(closest) = closest {
        let after = closest + 1;
        let below = mates.iter().copied().filter(|&i| i >= after);
        below.into_iter().find(|&i| opens_column(&items[after..i], area(i), d, diagrams)).unwrap_or(after)
    } else if let Some(&first) = mates.first() {
        first
    } else {
        items.iter().filter(|i| middle(i.area()) < middle(d)).count()
    };
    if !mates.iter().any(|&i| i >= at) {
        // nothing below it: when what is left to read is a column beside it, to the left, it comes after that column
        let start = items.iter().rposition(|i| i.area()[2] > d[0]).map_or(0, |i| i + 1);
        if items[start..].iter().any(|i| i.area()[1] < d[3] && i.area()[3] > d[1]) {
            at = items.len();
        }
        // short lines above it; not the number printed beside it
        while at < items.len() && area(at)[0] < d[0] && middle(area(at)) < f64::from(d[1]) {
            at += 1;
        }
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, y: i32, x: i32, width: i32) -> Line {
        Line { text: text.to_owned(), confidence: 1.0, area: [x, y, x + width, y + 31], words: Vec::new(), size: 24.0 }
    }

    fn board(area: Area) -> Diagram {
        Diagram { placement: String::new(), to_move: None, confidence: 1.0, area, warnings: Vec::new() }
    }

    fn column(name: &str, n: i32, y: i32, x: i32) -> Vec<Line> {
        (0..n).map(|i| line(&format!("{name}{i}"), y + 40 * i, x, 800)).collect()
    }

    /// The reading order, with the column name once and `#` for a diagram.
    fn order(parts: &[&[Line]], boards: &[Area]) -> String {
        let mut out: Vec<String> = Vec::new();
        for item in place_diagrams(parts.concat(), boards.iter().map(|b| board(*b)).collect()) {
            let name = item.line().map_or("#".to_owned(), |l| l.text.trim_end_matches(char::is_numeric).to_owned());
            if name == "#" || out.last() != Some(&name) {
                out.push(name);
            }
        }
        out.join(" ")
    }

    #[test]
    fn a_diagram_opens_the_right_column() {
        let head = [line("head", 50, 400, 1000)];
        let (left, right) = (column("left", 20, 150, 100), column("right", 5, 700, 1000));
        let board = [1100, 150, 1600, 650];
        let second = [1100, 700, 1600, 1200];
        assert_eq!(order(&[&head, &left, &right], &[board]), "head left # right");
        assert_eq!(order(&[&left, &right], &[board]), "left # right");
        assert_eq!(order(&[&head, &left, &[line("right", 1300, 1000, 800)]], &[board, second]), "head left # # right");
        assert_eq!(order(&[&head, &left], &[board, second]), "head left # #");
    }

    #[test]
    fn a_diagram_in_the_left_column() {
        let head = [line("head", 50, 400, 1000)];
        let (left, right) = (column("left", 20, 150, 100), column("right", 5, 700, 1000));
        // at the top, centred, with a short line under it that ends before the diagram starts
        let short = [vec![line("Mate.", 700, 100, 100)], column("left", 5, 740, 100)].concat();
        assert_eq!(order(&[&head, &short, &right], &[[300, 150, 700, 650]]), "head # Mate. left right");
        let last = [200, 1000, 700, 1500];
        assert_eq!(order(&[&head, &left, &right], &[last]), "head left # right");
        // the number of an exercise, beside its diagram
        assert_eq!(order(&[&head, &left, &[line("no.", 1020, 100, 30)], &right], &[last]), "head left # no. right");
    }

    #[test]
    fn a_diagram_between_lines_of_one_column() {
        let lines = [
            line("long", 600, 100, 1700),
            line("Mate.", 640, 100, 100),
            line("O-O", 1300, 100, 700),
            line("foot", 1500, 100, 40),
        ];
        assert_eq!(order(&[&lines], &[[700, 700, 1200, 1200]]), "long Mate. # O-O foot");
    }

    #[test]
    fn a_wide_title_divides_the_page() {
        let (left, right) = (column("left", 20, 150, 100), column("right", 5, 700, 1000));
        let title = [line("title", 1000, 100, 1700)];
        let (below, end) = (column("below", 20, 1100, 100), [line("end", 1700, 1000, 800)]);
        let lines: [&[Line]; 5] = [&left, &right, &title, &below, &end];
        assert_eq!(order(&lines, &[[1100, 1100, 1600, 1600]]), "left right title below # end");
    }

    #[test]
    fn the_number_of_an_exercise_comes_before_its_diagram() {
        let boards = [[200, 200, 700, 700], [1100, 200, 1600, 700], [200, 900, 700, 1400]];
        let title = |name: &str, y: i32, x: i32| line(name, y, x, 400);
        let lines = [
            title("a", 150, 250),
            line("1", 260, 120, 15),
            title("c", 850, 250),
            line("3", 960, 120, 15),
            title("b", 150, 1150),
            line("12", 260, 1680, 30),
        ];
        let found: Vec<String> = place_diagrams(lines.to_vec(), boards.iter().map(|b| board(*b)).collect())
            .iter()
            .map(|i| i.line().map_or("#".to_owned(), |l| l.text.clone()))
            .collect();
        assert_eq!(found.join(" "), "a 1 # c 3 # b 12 #");
        // coordinates that were not erased, and a speck
        let lines = [title("a", 150, 250), line("8", 230, 170, 15), line("7", 290, 170, 15), line("'", 500, 720, 5)];
        assert_eq!(place_diagrams(lines.to_vec(), vec![board(boards[0])]).len(), 2);
    }

    #[test]
    fn a_letter_beside_the_diagram_is_the_side_to_move() {
        let items = place_diagrams(vec![line("B", 600, 740, 20)], vec![board([300, 500, 700, 900])]);
        assert!(matches!(items.as_slice(), [Item::Diagram(d)] if d.to_move == Some(Side::Black)));
    }
}
