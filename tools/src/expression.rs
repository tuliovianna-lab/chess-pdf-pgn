//! Licences written as in `Cargo.toml`: "MIT OR (Apache-2.0 AND ISC)".

use std::iter::Peekable;

/// Permissive licences. Code under GPL, LGPL or AGPL is not accepted.
const ALLOWED: [&str; 11] = [
    "MIT",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Zlib",
    "Unlicense",
    "Unicode-3.0",
    "0BSD",
    "CC0-1.0",
    "CDLA-Permissive-2.0",
];

/// Whether every side of AND, and one side of OR, is allowed. What cannot be understood is not.
pub fn allowed(expression: &str) -> bool {
    let spaced = expression.replace('/', " OR ").replace('(', " ( ").replace(')', " ) ");
    let mut words = spaced.split_whitespace().peekable();
    either(&mut words) && words.next().is_none()
}

fn either<'a>(words: &mut Peekable<impl Iterator<Item = &'a str>>) -> bool {
    let mut ok = both(words);
    while words.next_if_eq(&"OR").is_some() {
        ok |= both(words);
    }
    ok
}

fn both<'a>(words: &mut Peekable<impl Iterator<Item = &'a str>>) -> bool {
    let mut ok = single(words);
    while words.next_if_eq(&"AND").is_some() {
        ok &= single(words);
    }
    ok
}

fn single<'a>(words: &mut Peekable<impl Iterator<Item = &'a str>>) -> bool {
    match words.next() {
        Some("(") => {
            let ok = either(words);
            words.next() == Some(")") && ok
        }
        Some(name) => {
            if words.next_if_eq(&"WITH").is_some() {
                words.next(); // an exception only gives more freedom
            }
            ALLOWED.contains(&name)
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn choices_and_obligations() {
        for yes in [
            "MIT",
            "MIT/Apache-2.0",
            "MIT OR GPL-3.0",
            "GPL-2.0 OR MIT",
            "Apache-2.0 WITH LLVM-exception",
            "ISC AND (GPL-3.0 OR MIT)",
            "(MIT OR Apache-2.0) AND Unicode-3.0",
        ] {
            assert!(allowed(yes), "{yes}");
        }
        for no in ["GPL-3.0", "unknown", "", "MIT AND LGPL-2.1", "MIT AND (GPL-3.0 OR AGPL-3.0)", "(MIT", "MIT GPL-3.0"]
        {
            assert!(!allowed(no), "{no}");
        }
    }
}
