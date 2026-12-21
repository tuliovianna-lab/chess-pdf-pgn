# chess-pdf-pgn

> 🇺🇸 Read in English: [README.md](README.md)

Entra um livro de xadrez impresso, em PDF, e sai um PGN: o formato de partidas que os programas de xadrez abrem. Lances, variantes, comentários e diagramas vão cada um para o seu lugar.

![Uma página escaneada de um livro de xadrez e o PGN que o programa fez dela](demo/demo.png)

Ele lê páginas escaneadas, com figurinhas (♔♕♖♗♘), sinais de avaliação (±, ⩲, !?), negrito e diagramas. Tudo roda no seu computador: nenhum livro é enviado a lugar nenhum.

É um programa de linha de comando (usado por texto, no terminal) e uma biblioteca (código pronto para outros programas em Rust usarem).

**No Windows, sem linha de comando:** o [Chess PDF to PGN](https://github.com/tuliovianna-lab/chess-pdf-pgn-desktop/blob/main/LEIAME.md) é uma janela para ele. Solte os livros, ou uma pasta inteira, e aperte Converter.

## O que esperar

- **Velocidade.** Um livro de 300 páginas leva cerca de um minuto com placa de vídeo, de qualquer marca, no Windows. Sem ela, de 3 a 5 segundos por página.
- **Nem tudo sai certo.** Alguns lances ficam no texto, quando o livro não diz qual peça se move ou a digitalização está ruim. Nenhuma palavra é jogada fora em silêncio: o que o programa não soube encaixar vai para uma lista, página por página, para você conferir.
- **Idiomas.** Foi testado com livros em inglês, com figurinhas. As letras inglesas das peças (K, Q, R, B, N) também servem; as portuguesas (R, D, T, B, C), ainda não. Outros idiomas de letras latinas podem funcionar, mas não foram testados. Não lê russo.
- **Diagramação.** Uma ou duas colunas. Os lances da partida precisam se distinguir da análise, por negrito ou em linhas próprias, como na maioria dos livros.
- **Windows, Linux (x64) e Mac (chips da Apple).** A placa de vídeo só é usada no Windows; os outros dois usam o processador.

Use com livros que você tem o direito de copiar. O PGN contém o texto do autor, que continua dono dos direitos.

## Instalar

**O programa pronto.** Baixe o arquivo do seu sistema na página de [versões](https://github.com/tuliovianna-lab/chess-pdf-pgn/releases) e extraia numa pasta. No Windows é o `chess-pdf-pgn-windows-x64.zip`: deixe os arquivos `.dll` ao lado do programa, porque os do Windows podem faltar ou ser antigos demais.

**Com o [Rust](https://rustup.rs)** 1.92 ou mais novo:

```powershell
cargo install chess-pdf-pgn
```

**Pelo código-fonte**, na pasta do projeto. O programa fica em `target/release/`:

```powershell
cargo build --release
```

A compilação (a transformação do código em programa) também baixa o ONNX Runtime, a biblioteca que roda as redes neurais (32 MB, dos autores do [ort](https://crates.io/crates/ort)), que vai dentro do programa.

## Usar o programa

```powershell
chess-pdf-pgn "Meu Livro.pdf" --lang pt
```

No Windows, se usou o `.zip`, abra um terminal na pasta do programa e comece com `.\chess-pdf-pgn`.

Para experimentar sem um livro seu, use o livrinho da pasta [`demo/`](demo/), o mesmo da imagem: `demo/demo-book.pdf`.

| Arquivo | O que é |
|---|---|
| `Meu Livro.pgn` | As partidas, para abrir num programa de xadrez. Em UTF-8 (a codificação que guarda os acentos). `[#]` marca o lugar de um diagrama |
| `Meu Livro.review.md` | O que conferir à mão, página por página |

Na primeira vez, o programa baixa do [Hugging Face](https://huggingface.co/tuliovianna/chess-book-ocr) o modelo que lê o texto (31 MB), confere o arquivo e o guarda na pasta de dados do usuário. Depois disso, funciona sem internet. O modelo dos diagramas já vai dentro do programa.

Os arquivos ficam ao lado do livro. Pode-se dar outro nome ao PGN, escrito depois do nome do livro. Sem isso, um PGN que já existe não é substituído.

| Opção | O que faz |
|---|---|
| `--title`, `--author` | Título e autor do livro |
| `--lang pt` ou `--lang en` | Idioma da lista do que conferir. Inglês, se não for dito |
| `--pages 33-40,52` | Lê só estas páginas do PDF, contadas a partir de 1 |
| `--save livro.json` | Guarda também o que foi lido. Dê este arquivo no lugar do PDF para converter de novo num instante |
| `--save livro.md` | O mesmo, para gente ler |
| `--device graphics` ou `processor` | Onde as redes rodam: placa de vídeo ou processador. A placa, se houver |
| `--text` | Outro modelo no lugar do baixado. Um `chess-text.onnx` ao lado do programa também é usado |
| `--offline` | Nunca usa a internet |
| `--download` | Sozinho, sem livro: só baixa o modelo |
| `--version`, `--help` | Versão e ajuda |

## Usar a biblioteca

```rust
use std::ops::ControlFlow;
use chess_pdf_pgn::{Language, Model, Options, Reader};

let model = Model::download(|_done, _total| ControlFlow::Continue(()))?;
let mut reader = Reader::open(model)?;
let result = reader.convert("livro.pdf", &Options::default())?;
std::fs::write("livro.pgn", result.pgn())?;
std::fs::write("livro.review.md", result.review(Language::Portuguese))?;
```

Os detalhes (progresso, cancelamento, erros, uso sem internet), a lista dos arquivos do projeto e as bibliotecas usadas estão no [README em inglês](README.md). Há dois programas de exemplo em `examples/`.

## Licença

O código e a rede dos diagramas: [MIT](LICENSE). A rede do texto é um PP-OCRv6, da PaddlePaddle, modificado, sob Apache-2.0; fica fora do programa, que a baixa. Os desenhos das peças do livrinho são de Colin M.L. Burnett, sob a licença BSD que está em [`demo/`](demo/). Quem distribuir o programa deve enviar junto estas licenças e o `THIRD_PARTY_NOTICES.md`.
