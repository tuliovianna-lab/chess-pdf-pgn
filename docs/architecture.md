# How a page is read

The first half of the work, in `src/ocr/`. All the paths here are inside it.

```
                                    ┌─► reader: lines ───► text network ────► words, bold ─┐
page ─► layout, boards ─► Prepared ─┤                                                      ├─► reading_order ─► structure ─► .json
                                    └─► reader: squares ─► diagram network ─► FEN ─────────┘
```

Two things are plugged in, so that they can be replaced without touching the rest:

- `book::PageSource` draws a page in grey with 300 dots per inch. `pdf.rs` does it with hayro;
- `reader::Network` runs a trained network: one input and one output. `onnx.rs` does it with ONNX Runtime, which is linked into the program.

Both are internal: a program that uses the library only sees `Reader`, in `src/reader.rs`. It puts everything together, and gives the result to `src/convert/`, which makes the games.

## Steps

1. **White paper** (`layout/clean.rs`). The paper of each region is what is left when everything thinner than a board frame is removed. Each pixel is divided by it, which takes away grey backgrounds and the shadow of the fold.
2. **Cleaning.** Rules, frames, stains and underlines go. A black box with white text is inverted.
3. **Skew** (`layout/skew.rs`). The page is turned by the angle, up to 2 degrees, at which the rows of text are sharpest.
4. **Diagrams** (`boards/`). A board is found by its 49 inner corners, where dark and light squares alternate, in 62 sizes. It does not need a frame. Then the board, its coordinates and the sign of the side to move are erased from the text.
5. **Columns and lines** (`layout/`). An empty corridor near the middle divides the page. In each column, the bands of ink are the lines.
6. **Text** (`reader/`). Each line becomes a picture 48 pixels high. The network gives scores for 225 characters every 8 pixels. The place of each character gives the place of each word, and the page itself gives the thickness of its strokes, used later to find bold type.
7. **Squares.** The network sees each square beside an empty one of the same colour in the same diagram.
8. **Reading order and structure.** Diagrams go between the lines, each one after the number printed beside it. Lines become paragraphs, headings and page headers.

## Speed

`book::read_pages` works on groups of 16 pages. While the networks read a group, the processor prepares the next one, with one page per core. Between groups, the caller is told how far it is, and may stop; with the processor, after each page. Lines of the whole group are sorted by width and given to the network together.

In the graphics card, DirectML prepares the network again for each new size of input, which took longer than reading. So the lines go in groups of exactly 16, filled with white, whose width is a multiple of 128, and there is one session open for each width: 12 at most, because each one takes memory of the card. In the processor, one line at a time is the fastest.

## Files

Inside `src/ocr/`:

| Path | What it is |
|---|---|
| `imaging/` | The image processing: filters, marks of ink, outlines, sizes and turns |
| `layout/` | From a page to its lines: white paper, skew, columns, lines |
| `boards/` | Finds the diagrams, erases them from the text and cuts them out |
| `reader/` | Prepares lines and squares for the networks and understands their answers |
| `placement.rs` | Positions as FEN, and the impossible ones |
| `reading_order.rs` | Puts the diagrams among the lines |
| `structure/` | Paragraphs, headings, bold type, page headers |
| `pdf.rs` | Opens the PDF and draws its pages |
| `onnx.rs` | Runs the networks, in the graphics card or in the processor |
| `book.rs` | Reads a whole book, several pages at a time |

Inside `src/convert/`:

| Path | What it is |
|---|---|
| `mod.rs` | From the book to the PGN, all the steps |
| `blocks.rs` | The book, with what is found out about each block on the way |
| `cleanup.rs` | Small repairs before the book is divided: cut words, stray page numbers, pictures read as text, diagrams recorded in the wrong column |
| `highlight.rs` | How the book sets apart the played moves: bold type or a line of their own |
| `sublines.rs` | Long variations printed in lines of their own |
| `sections.rs` | Divides the book into games, theory and text |
| `headers.rs` | Players, ratings, event, place and year, from the title of a game |
| `prose.rs` | Pages without games, and the text before the first move |
| `skeleton.rs` | The moves that were played in each game |
| `notation.rs` | Finds moves in the text: "12...♘f6!?" |
| `mentions.rs` | Tells moves that are only mentioned from moves of a variation |
| `analysis.rs` | Reads the moves inside a paragraph, with their variations and comments |
| `origins.rs` | Finds the position that a variation starts from |
| `assembly.rs` | Puts a whole section together: played moves, analysis, sublines and diagrams |
| `intro.rs` | Text with diagrams and no played moves |
| `finish.rs` | Labels and last touches of each game |
| `check.rs` | Makes sure no word of the book was lost |
