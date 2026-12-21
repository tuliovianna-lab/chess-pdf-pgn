# Changelog

Format based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow [Semantic Versioning](https://semver.org/). Before 1.0.0, a change that breaks other programs raises the middle number.

## [0.4.4] - 2026-12-21

### Changed

- The README tells about Chess PDF to PGN, a window for Windows. Nothing changes in the program.

## [0.4.3] - 2026-12-21

### Changed

- Published on crates.io by GitHub, with Trusted Publishing, when a version is tagged. Nothing changes in the program.

## [0.4.2] - 2026-12-20

### Changed

- The same as 0.4.1, which was withdrawn from crates.io: its comments and tests had examples that were not invented.

## [0.4.1] - 2026-12-20

### Fixed

- Games whose title has each player in a line of their own, with the rating in brackets, and the event below, as in "Ann White (2150)", "Ben Black (1830)", "Lisbon Open 2009". They were joined to the game before. The ratings go to `WhiteElo` and `BlackElo`.
- A heading that was broken in two lines lost its last words to the text after it.
- A heading made of a number, a dash and a sentence, as in "Part 1 - Keeping both bishops in a closed position", was taken for the names of two players.

## [0.4.0] - 2026-12-19

First public version.

- A program for the command line and a library for Rust, from the PDF of a chess book to PGN.
- Reads scanned pages, with figurines, evaluation signs, bold type and diagrams, in the graphics card (Windows) or in the processor.
- Divides the book into games, theory and text, and tells the played moves from variations and comments.
- A list of what to check by hand, page by page, in English or Portuguese.
- `demo/`, a booklet to try it with.
