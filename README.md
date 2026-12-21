# chess-pdf-pgn

> 🇧🇷 Leia em português: [LEIAME.md](LEIAME.md)

A printed chess book in PDF goes in, and PGN comes out: the game format that chess programs open. Moves, variations, comments and diagrams go to their own places.

![A scanned page of a chess book, and the PGN that the program made from it](demo/demo.png)

It reads scanned pages, with figurines (♔♕♖♗♘), evaluation signs (±, ⩲, !?), bold type and diagrams. Everything runs on your computer: no book is sent anywhere.

It is a program for the command line, and a library for other Rust programs.

**In Windows, without the command line:** [Chess PDF to PGN](https://github.com/tuliovianna-lab/chess-pdf-pgn-desktop) is a window for it. Drop the books, or a whole folder, and press Convert.

## What to expect

- **Speed.** A book of 300 pages takes about a minute with a graphics card, of any brand, in Windows. Without one, 3 to 5 seconds for each page.
- **Not everything is right.** Some moves stay in the text, when the book does not say which piece moves or the scan is wrong. No word is thrown away in silence: what the program could not place is in a list, page by page, to check by hand.
- **Languages.** It was tested with books in English, with figurines. The letters K, Q, R, B and N also work for the pieces; those of other languages do not. Other languages in Latin letters may work, but were not tested. It does not read Russian.
- **Layout.** One or two columns. The games must be told apart from the analysis, by bold type or lines of their own, as most books do.
- **Windows, Linux (x64) and Mac (Apple chips).** The graphics card is only used in Windows; the other two use the processor.

Use it with books that you have the right to copy. The PGN has the text of the author, who keeps the rights to it.

## Install

**The program, ready to use.** Download the file for your system from the [releases](https://github.com/tuliovianna-lab/chess-pdf-pgn/releases), and extract it to a folder. In Windows it is `chess-pdf-pgn-windows-x64.zip`: keep the `.dll` files beside the program, because the ones of Windows may be missing or too old.

**With [Rust](https://rustup.rs)** 1.92 or newer:

```powershell
cargo install chess-pdf-pgn
```

**From the source**, in the folder of the project. The program is written to `target/release/`:

```powershell
cargo build --release
```

Building also downloads ONNX Runtime, the library that runs the networks (32 MB, from the authors of [ort](https://crates.io/crates/ort)), which goes inside the program.

## Use the program

```powershell
chess-pdf-pgn "My Book.pdf"
```

In Windows, with the program from the `.zip`, open a terminal in the folder of the program and start with `.\chess-pdf-pgn`.

To try it without a book of your own, use the booklet in [`demo/`](demo/), which is the one in the picture: `demo/demo-book.pdf`.

| File | What it is |
|---|---|
| `My Book.pgn` | The games, to open in a chess program. UTF-8. `[#]` marks the place of a diagram |
| `My Book.review.md` | What to check by hand, page by page |

The first time, the program downloads the model that reads the text (31 MB) from [Hugging Face](https://huggingface.co/tuliovianna/chess-book-ocr), checks it and keeps it in the data folder of the user. After that it works without the network. The model of the diagrams is inside the program.

The files go beside the book. Another name for the PGN may be given after the book. Without one, a PGN that exists is not replaced.

| Option | What it does |
|---|---|
| `--title`, `--author` | Title and author of the book |
| `--lang en` or `--lang pt` | Language of the list of things to check. English if not given |
| `--pages 33-40,52` | Reads only these pages of the PDF, counted from 1 |
| `--save book.json` | Also keeps what was read. Give this file in the place of the PDF to convert it again in an instant |
| `--save book.md` | The same, for people to read |
| `--device graphics` or `processor` | Where the networks run. The graphics card if there is one, of any brand |
| `--text` | Another model in the place of the downloaded one. A `chess-text.onnx` beside the program is also used |
| `--offline` | Never uses the network |
| `--download` | Alone, without a book: only downloads the model |
| `--version`, `--help` | Version and help |

Without a graphics card it takes 3 to 5 seconds for each page. There the network in full precision, `chess-text-full.onnx`, in the folder `extras` of the same page, given with `--text`, is faster than the one in half precision.

## Use the library

```rust
use std::ops::ControlFlow;
use chess_pdf_pgn::{Language, Model, Options, Reader};

let model = Model::download(|_done, _total| ControlFlow::Continue(()))?;
let mut reader = Reader::open(model)?;
let result = reader.convert("book.pdf", &Options::default())?;
std::fs::write("book.pgn", result.pgn())?;
std::fs::write("book.review.md", result.review(Language::English))?;
```

- **The model.** `Model::download` uses the network only the first time, and no other function uses it at all. A program that must work without it carries the file, and gives it to `Model::from_file` or `Model::from_bytes`. With `default-features = false, features = ["pdf"]` the code of the download is left out.
- **Progress and cancelling.** `Reader::convert_with` calls a function with the pages that are ready and the total. When it returns `ControlFlow::Break(())`, the work stops and the error is `Error::Cancelled`. With a graphics card this is every 16 pages, about 2 seconds; with the processor, every page.
- **Errors.** `Error` has one variant for each thing that a program may want to say in its own words, such as `Error::Password`.
- **The games.** `result.games` has the moves, variations, comments and signs of each one, in `tree::Game`, and `result.notes` what to check.

The two halves can also be used alone: `Reader::read` gives a `book::Book`, with text, bold type, headings and diagrams, to save as JSON or Markdown; and `convert` takes a `book::Book` and makes the games. With `default-features = false` there is only the second, without the networks and the PDF.

Two programs to start from are in `examples/`: `convert_book.rs` and `walk_games.rs`.

## Files

| Path | What it is |
|---|---|
| `src/reader.rs` | The whole way, from the PDF to the games |
| `src/ocr/` | First half: from the PDF to what is written on the pages |
| `src/book.rs` | What was read, and its `.json` file |
| `src/convert/` | Second half: from what was read to the games |
| `src/tree.rs`, `src/pgn.rs` | The game, and how it is read and written as PGN |
| `src/review.rs` | The list of things to check by hand |
| `src/model.rs`, `src/download.rs` | The model that reads the text, and its download |
| `src/main.rs` | The command line program |
| `models/squares.onnx` | The network that reads the diagrams |
| `demo/` | A booklet to try the program with, and what comes out |
| `examples/` | Small programs that use the library |
| `tests/` | Converts the booklet and compares the result |
| `docs/architecture.md` | How a page is read, step by step, and what each file does |
| `tools/` | A small program that checks the licences of the dependencies and writes `THIRD_PARTY_NOTICES.md`. Not part of the library |
| `THIRD_PARTY_NOTICES.md` | The licences of the libraries inside the program. Goes with it whenever it is handed out |

`cargo test` runs the tests, with made-up text and pages only. `cargo test -- --include-ignored` also reads the booklet from the PDF, with the model.

## Libraries

The main ones, from [crates.io](https://crates.io), the public registry of Rust libraries:

| Library | What it does here |
|---|---|
| [hayro](https://crates.io/crates/hayro) | Opens the PDF and draws its pages |
| [ort](https://crates.io/crates/ort) | Runs the networks, with [ONNX Runtime](https://onnxruntime.ai) |
| [ureq](https://crates.io/crates/ureq), [hmac-sha256](https://crates.io/crates/hmac-sha256) | Download the model and check it |
| [gigachess](https://crates.io/crates/gigachess) | The rules of chess: which moves are possible |
| [rayon](https://crates.io/crates/rayon) | Uses all the cores of the processor |
| [regex](https://crates.io/crates/regex) | Finds patterns in the text |
| [serde](https://crates.io/crates/serde), [serde_json](https://crates.io/crates/serde_json) | Read and write the `.json` file |

[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) has the whole list.

## Licence

The code and the network of the diagrams: [MIT](LICENSE). The network of the text is a modified PP-OCRv6, of PaddlePaddle, under Apache-2.0. Changes: trained further on chess books, with an alphabet of 225 characters, and converted to ONNX. It stays outside the program, which downloads it.

The drawings of the pieces in the booklet are by Colin M.L. Burnett, under the BSD licence in [`demo/`](demo/).

ONNX Runtime, which goes inside the program, is MIT, of Microsoft, with its own third-party notices.

Whoever hands out the program must send these licences too, and `THIRD_PARTY_NOTICES.md`.

Every dependency must have a permissive licence: code under GPL, LGPL or AGPL is not accepted, neither as a dependency nor as a source to translate from. The image processing is written from the algorithms, not translated from OpenCV. After changing a dependency:

```powershell
cargo run -p licences
```
