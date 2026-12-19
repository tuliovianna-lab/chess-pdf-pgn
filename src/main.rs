//! The command line program.

use std::{
    io::{IsTerminal, Write, stderr},
    ops::{ControlFlow, RangeInclusive},
    path::{Path, PathBuf},
    process::ExitCode,
};

use chess_pdf_pgn::{Device, Error, Language, Model, Options, Reader, VERSION, book::Book, convert, review::Topic};

const USAGE: &str = "\
Turns a chess book in PDF into PGN games.

Usage: chess-pdf-pgn <book> [games.pgn] [options]

  <book>            The book in .pdf, or a .json file kept from it before
  [games.pgn]       The file to write (default: beside the book, with its name)
  --title <text>    Title of the book (default: the name of the file)
  --author <text>   Author of the book
  --lang <en|pt>    Language of the list of what to check (default: en)

With a .pdf:

  --pages <list>    Read only these pages of the file, from 1: 33-40,52
  --save <file>     Also keep what was read: a .json converts again without reading the PDF, and a .md is for people
  --device <name>   graphics, processor or best (the graphics card, if there is one)
  --text <file>     Another model to read the text, in the place of the one that is downloaded
  --offline         Never use the network

The first time, the model that reads the text is downloaded from Hugging Face (31 MB) and kept. Books are never sent
anywhere. To have it ready before that:

  chess-pdf-pgn --download

  --version         Show the version
  --help            Show this help

Also writes <games>.review.md, the list of what should be checked by hand.";

#[derive(Debug)]
struct Arguments {
    input: PathBuf,
    output: PathBuf,
    pages: Vec<RangeInclusive<u32>>,
    save: Option<PathBuf>,
    device: Option<Device>,
    text: Option<PathBuf>,
    offline: bool,
    options: Options,
    language: Language,
}

fn read_arguments(mut arguments: impl Iterator<Item = String>) -> Result<Arguments, String> {
    let mut paths = Vec::new();
    let mut pages = Vec::new();
    let mut save = None;
    let mut device = None;
    let mut text = None;
    let mut offline = false;
    let mut options = Options::default();
    let mut language = Language::default();
    while let Some(argument) = arguments.next() {
        let mut value = || arguments.next().ok_or(format!("{argument} needs a value"));
        match argument.as_str() {
            "--title" => options.title = value()?,
            "--pages" => pages = page_ranges(&value()?)?,
            "--text" => text = Some(PathBuf::from(value()?)),
            "--offline" => offline = true,
            "--device" => {
                device = match value()?.as_str() {
                    "best" => None,
                    "graphics" => Some(Device::Graphics),
                    "processor" => Some(Device::Processor),
                    other => return Err(format!("unknown device: {other}")),
                }
            }
            "--save" => save = Some(PathBuf::from(value()?)),
            "--author" => options.author = value()?,
            "--lang" => {
                let code = value()?;
                language = Language::from_code(&code).ok_or(format!("unknown language: {code}"))?;
            }
            option if option.starts_with("--") => return Err(format!("unknown option: {option}")),
            path => paths.push(PathBuf::from(path)),
        }
    }
    let mut paths = paths.into_iter();
    let input: PathBuf = paths.next().ok_or("give the book (see --help)")?;
    let output = paths.next();
    if let Some(extra) = paths.next() {
        return Err(format!("one argument too many: {}", extra.display()));
    }
    if !is_pdf(&input) && (save.is_some() || !pages.is_empty() || device.is_some() || text.is_some()) {
        return Err("--pages, --save, --device and --text are for a book in PDF".to_owned());
    }
    let output = match output {
        Some(output) => output,
        None => {
            let output = input.with_extension("pgn");
            if output.exists() {
                return Err(format!("{} already exists: give the name of the file to write", output.display()));
            }
            output
        }
    };
    if options.title.is_empty() {
        options.title = input.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    }
    Ok(Arguments { input, output, pages, save, device, text, offline, options, language })
}

fn is_pdf(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// "33-40,52" as ranges of pages.
fn page_ranges(list: &str) -> Result<Vec<RangeInclusive<u32>>, String> {
    let wrong = || format!("{list:?} is not a list of pages such as 33-40,52");
    let range = |part: &str| {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        let range = first.trim().parse().ok()?..=last.trim().parse().ok()?;
        (!range.is_empty()).then_some(range)
    };
    list.split(',').map(|part| range(part).ok_or_else(wrong)).collect()
}

/// Shows how far something is, in one line that changes or in several when the output is a file.
fn show(text: &str, last: bool) -> ControlFlow<()> {
    let in_place = stderr().is_terminal();
    eprint!("{}{text}{}", if in_place { "\r" } else { "" }, if in_place && !last { "" } else { "\n" });
    let _ = stderr().flush();
    ControlFlow::Continue(())
}

/// The model of this version, downloaded only when it is not in this computer yet.
fn download() -> Result<Model, Error> {
    if let Some(model) = Model::saved() {
        return Ok(model);
    }
    eprintln!("The model that reads the text will be downloaded, this time only, from\n{}", Model::URL);
    let mut shown = None;
    let model = Model::download(|done, total| {
        let tenths = 10 * done / total;
        if shown.replace(tenths) == Some(tenths) {
            return ControlFlow::Continue(());
        }
        show(&format!("{:.0} of {:.0} MB", done as f64 / 1e6, total as f64 / 1e6), done == total)
    })?;
    if let Some(path) = Model::path() {
        eprintln!("Kept in {}", path.display());
    }
    Ok(model)
}

/// The file given or, if not, the one beside this program, the one downloaded before, or a new download.
fn find_model(arguments: &Arguments) -> Result<Model, Box<dyn std::error::Error>> {
    if let Some(path) = &arguments.text {
        return Ok(Model::from_file(path)?);
    }
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("chess-text.onnx")));
    if let Some(path) = beside.filter(|p| p.is_file()) {
        return Ok(Model::from_file(path)?);
    }
    if arguments.offline {
        let missing = "the model is not in this computer: run once with --download, or give the file with --text";
        return Model::saved().ok_or(missing.into());
    }
    Ok(download()?)
}

fn read_book(arguments: &Arguments) -> Result<Book, Box<dyn std::error::Error>> {
    let Arguments { input, pages, save, device, .. } = arguments;
    if !is_pdf(input) {
        let json = std::fs::read_to_string(input).map_err(|e| format!("{}: {e}", input.display()))?;
        return Ok(Book::from_json(&json)?);
    }
    if !input.is_file() {
        return Err(format!("{} not found", input.display()).into());
    }
    let model = find_model(arguments)?;
    let mut reader = match device {
        Some(device) => Reader::open_in(model, *device)?,
        None => Reader::open(model)?,
    };
    if let Some(why) = reader.no_graphics() {
        eprintln!("The graphics card cannot be used, so this will be slower: {why}");
    }
    let book = reader.read(input, pages, |done, total| show(&format!("{done}/{total} pages"), done == total))?;
    if let Some(path) = save {
        let for_people = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"));
        let text = if for_people { book.to_markdown() } else { book.to_json() };
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(book)
}

fn run(arguments: &Arguments) -> Result<String, Box<dyn std::error::Error>> {
    let Arguments { output, options, language, .. } = arguments;
    let result = convert(read_book(arguments)?, options);
    let list = output.with_extension("review.md");
    std::fs::write(output, result.pgn()).map_err(|e| format!("{}: {e}", output.display()))?;
    std::fs::write(&list, result.review(*language))?;
    let count = |topic| result.notes.iter().filter(|n| n.topic == topic).count();
    Ok(format!(
        "{} games, {} moves\n{} lines of moves left in the text, {} diagrams without a place, {} passages with \
         lost words\nTo check: {}",
        result.games.len(),
        result.count_moves(),
        count(Topic::InText),
        count(Topic::DiagramUnplaced),
        count(Topic::Lost),
        list.display()
    ))
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.iter().any(|a| a == "--version") {
        println!("chess-pdf-pgn {VERSION}");
        return ExitCode::SUCCESS;
    }
    if arguments.is_empty() || arguments.iter().any(|a| a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if arguments == ["--download"] {
        return match download() {
            Ok(_) => {
                println!("The model is ready.");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("chess-pdf-pgn: {error}");
                ExitCode::FAILURE
            }
        };
    }
    match read_arguments(arguments.into_iter()).map_err(Into::into).and_then(|a| run(&a)) {
        Ok(summary) => {
            println!("{summary}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("chess-pdf-pgn: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(arguments: &str) -> Result<Arguments, String> {
        read_arguments(arguments.split(' ').map(str::to_owned))
    }

    #[test]
    fn arguments() {
        let a = read("in/My-Book.json out.pgn --author Someone --lang pt").unwrap();
        assert_eq!((a.options.title.as_str(), a.options.author.as_str()), ("My-Book", "Someone"));
        assert_eq!((a.output, a.language), (PathBuf::from("out.pgn"), Language::Portuguese));
        let a = read("in/My-Book.PDF --save book.json --offline").unwrap();
        assert!(a.offline && a.text.is_none());
        assert_eq!((a.output, a.save), (PathBuf::from("in/My-Book.pgn"), Some(PathBuf::from("book.json"))));
        for wrong in [
            "--lang en",
            "a.json --save b",
            "a b --title",
            "a b --what",
            "a b --lang xx",
            "a b c",
            "a.json --pages 3",
            "a.pdf --device moon",
        ] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn pages() {
        assert_eq!(read("a.pdf --pages 3-5,9").unwrap().pages, [3..=5, 9..=9]);
        for wrong in ["a", "5-3", "1,", "-2"] {
            assert!(page_ranges(wrong).is_err(), "{wrong}");
        }
    }
}
