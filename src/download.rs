//! Brings the model from Hugging Face, once.

use std::{
    env, fs,
    io::Read,
    ops::ControlFlow,
    path::{Path, PathBuf},
    process,
    time::Duration,
};

use hmac_sha256::Hash;

use crate::{Error, Model};

/// The SHA-256 of the file.
const HASH: &str = "093921ad87febec7f0cd7f90c1a1eecc4dbbbe9006c3225d17db2d3271490566";

/// Only available with the feature `download`, which is on by default.
impl Model {
    /// Where the file comes from: always the same version of it.
    pub const URL: &str = "https://huggingface.co/tuliovianna/chess-book-ocr/resolve/3de79a2c2bb705d566ebf3cc023e35be226943a9/chess-text.onnx";

    /// Size of the file, in bytes.
    pub const SIZE: usize = 31_203_575;

    /// Where [`Model::download`] keeps the file: in the data folder of the user, for every program that uses this
    /// library. `None` when the system does not tell which folder that is.
    pub fn path() -> Option<PathBuf> {
        let folder = |name: &str| env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let data = if cfg!(windows) {
            folder("LOCALAPPDATA")
        } else if cfg!(target_os = "macos") {
            folder("HOME").map(|home| home.join("Library/Application Support"))
        } else {
            folder("XDG_DATA_HOME").or_else(|| folder("HOME").map(|home| home.join(".local/share")))
        };
        Some(data?.join("chess-pdf-pgn").join(format!("chess-text-{}.onnx", &HASH[..8])))
    }

    /// The model that was downloaded before. Never uses the network. `None` when there is none, or it is damaged.
    pub fn saved() -> Option<Self> {
        fs::read(Self::path()?).ok().filter(|bytes| is_right(bytes)).map(Self)
    }

    /// The model that was downloaded before or, the first time, the one of [`Model::URL`], which is checked and kept.
    ///
    /// `progress` receives the bytes that arrived and the total, and is not called when there is nothing to download.
    /// [`ControlFlow::Break`] stops.
    ///
    /// # Errors
    ///
    /// When the download fails, is stopped, comes damaged or cannot be kept.
    pub fn download(progress: impl FnMut(usize, usize) -> ControlFlow<()>) -> Result<Self, Error> {
        if let Some(model) = Self::saved() {
            return Ok(model);
        }
        let path = Self::path().ok_or_else(|| Error::Download("there is no folder to keep it".to_owned()))?;
        let failed = |e: ureq::Error| Error::Download(e.to_string());
        let limits = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .build();
        let answer = ureq::Agent::new_with_config(limits).get(Self::URL).call().map_err(failed)?;
        let bytes = receive(answer.into_body().into_reader(), Self::SIZE, progress)?;
        if !is_right(&bytes) {
            return Err(Error::Download("the file came damaged".to_owned()));
        }
        keep(&path, &bytes)?;
        Ok(Self(bytes))
    }
}

/// Reads everything, and little more than `total` when there is too much.
fn receive(
    from: impl Read,
    total: usize,
    mut progress: impl FnMut(usize, usize) -> ControlFlow<()>,
) -> Result<Vec<u8>, Error> {
    let mut from = from.take(total as u64 + 1);
    let mut bytes = Vec::with_capacity(total + 1);
    let mut piece = vec![0; 1 << 18];
    loop {
        if progress(bytes.len().min(total), total).is_break() {
            return Err(Error::Cancelled);
        }
        match from.read(&mut piece).map_err(|e| Error::Download(e.to_string()))? {
            0 => return Ok(bytes),
            n => bytes.extend_from_slice(&piece[..n]),
        }
    }
}

fn is_right(bytes: &[u8]) -> bool {
    bytes.len() == Model::SIZE && hex(&Hash::hash(bytes)) == HASH
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Writes with another name first: another program never finds half a file.
fn keep(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let part = path.with_extension(format!("{}.part", process::id()));
    let write = || {
        fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
        fs::write(&part, bytes)?;
        fs::rename(&part, path)
    };
    write().map_err(|source| {
        let _ = fs::remove_file(&part);
        Error::File { path: path.to_owned(), source }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_download_is_followed_and_can_be_stopped() {
        let data = vec![7; 600_000];
        let mut seen = Vec::new();
        let all = receive(&data[..], data.len(), |done, _| {
            seen.push(done);
            ControlFlow::Continue(())
        });
        assert_eq!(all.expect("everything"), data);
        assert_eq!((seen[0], seen.last()), (0, Some(&600_000)));
        let stopped =
            receive(
                &data[..],
                data.len(),
                |done, _| {
                    if done > 0 { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
                },
            );
        assert!(matches!(stopped, Err(Error::Cancelled)));
        // a longer file is not read to the end
        assert_eq!(receive(&data[..], 10, |_, _| ControlFlow::Continue(())).expect("the start").len(), 11);
    }

    #[test]
    fn another_file_is_refused() {
        assert_eq!(hex(&Hash::hash(b"abc"))[..8], *"ba7816bf");
        assert!(!is_right(b"abc") && !is_right(&vec![0; Model::SIZE]));
    }

    #[test]
    fn a_file_is_kept_whole() {
        let folder = env::temp_dir().join(format!("chess-pdf-pgn-{}", process::id()));
        let path = folder.join("new/model.onnx");
        keep(&path, b"first").expect("written");
        keep(&path, b"second").expect("replaced");
        assert_eq!(fs::read(&path).expect("there"), b"second");
        assert_eq!(fs::read_dir(folder.join("new")).expect("a folder").count(), 1);
        fs::remove_dir_all(folder).expect("removed");
    }
}
