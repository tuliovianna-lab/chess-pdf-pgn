//! The network that reads the text, which is too large to come with this library.

use std::{fmt, fs, path::Path};

use crate::Error;

/// The network that reads the text. The one of the diagrams comes inside this library.
#[derive(Clone)]
pub struct Model(pub(crate) Vec<u8>);

impl Model {
    /// From a file.
    ///
    /// # Errors
    ///
    /// When the file cannot be read. What is in it is only looked at by [`Reader::open`](crate::Reader::open).
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        fs::read(path).map(Self).map_err(|source| Error::File { path: path.to_owned(), source })
    }

    /// From the contents of the file, for a program that carries it inside.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
}

impl fmt::Debug for Model {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Model({} bytes)", self.0.len())
    }
}
