//! The text of `THIRD_PARTY_NOTICES.md`.

use std::{collections::HashSet, error::Error, fs, io, path::Path, sync::LazyLock};

use regex::Regex;

use crate::Package;

static NOTICE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("(?i)licen[cs]e|copying|copyright|notice|third.party").expect("valid pattern"));
static OTHER_CHOICE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("(?i)apache|unlicense|copying").expect("valid pattern"));

/// `tree` is what `cargo tree` says that goes into the program.
pub fn build(packages: &[Package], tree: &str) -> Result<String, Box<dyn Error>> {
    let inside: HashSet<(&str, &str)> = tree
        .lines()
        .filter_map(|line| {
            let mut words = line.split(' ');
            Some((words.next()?, words.next()?.strip_prefix('v')?))
        })
        .collect();
    let mut packages: Vec<&Package> =
        packages.iter().filter(|p| inside.contains(&(p.name.as_str(), p.version.as_str()))).collect();
    packages.sort_by_key(|p| (&p.name, &p.version));

    let mut out = format!(
        "{}\nLibraries from [crates.io](https://crates.io), the public registry of Rust libraries:\n\n\
         | Library | Version | Licence | Source |\n|---|---|---|---|\n",
        include_str!("header.md")
    );
    for p in &packages {
        let source = p.repository.as_deref().unwrap_or_default();
        out += &format!(
            "| [{0}](https://crates.io/crates/{0}) | {1} | {2} | {source} |\n",
            p.name,
            p.version,
            p.license()
        );
    }
    for (text, users) in texts(&packages)? {
        out += &format!("\n## {}\n\n```text\n{text}\n```\n", users.join(", "));
    }
    Ok(out)
}

/// A licence text and the libraries that have it.
type Text = (String, Vec<String>);

/// Each licence text once, with the libraries that have it.
fn texts(packages: &[&Package]) -> Result<Vec<Text>, Box<dyn Error>> {
    let mut texts: Vec<Text> = Vec::new();
    for &p in packages {
        // some libraries leave the file out, and another one of the same project has it
        let is_relative =
            |q: &Package| q.repository.is_some() && q.repository == p.repository && q.license == p.license;
        let relatives = packages.iter().copied().filter(|q| is_relative(q));
        let mut found = None;
        for owner in std::iter::once(p).chain(relatives) {
            let files = files_of(owner)?;
            if !files.is_empty() {
                found = Some((owner, files));
                break;
            }
        }
        let Some((owner, files)) = found else { return Err(format!("no licence file: {}", p.name).into()) };
        let of = if owner.name == p.name { String::new() } else { format!(" of {}", owner.name) };
        for file in files {
            let text = fs::read_to_string(owner.folder().join(&file)).map_err(|e| format!("{} {file}: {e}", p.name))?;
            let text = text.trim().lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
            let user = format!("{} {} (`{file}`{of})", p.name, p.version);
            match texts.iter_mut().find(|(t, _)| *t == text) {
                Some((_, users)) => users.push(user),
                None => texts.push((text, vec![user])),
            }
        }
    }
    Ok(texts)
}

/// The licence files, also the ones of code that the library took from others, as paths from its folder.
fn files_of(package: &Package) -> io::Result<Vec<String>> {
    let mut files = Vec::new();
    list(package.folder(), "", &mut files)?;
    files.retain(|f| is_notice(f));
    let license = package.license().replace('/', " OR ");
    let choice = license.contains("MIT OR") || license.contains("OR MIT");
    if choice && files.iter().any(|f| name(f).to_uppercase().contains("MIT")) {
        files.retain(|f| !OTHER_CHOICE.is_match(name(f)));
    }
    files.sort();
    Ok(files)
}

fn list(folder: &Path, above: &str, files: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = format!("{above}{}", entry.file_name().to_string_lossy());
        if entry.path().is_dir() {
            list(&entry.path(), &format!("{path}/"), files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

fn name(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
}

/// A text file that is, or is in a folder that is, about licences.
fn is_notice(file: &str) -> bool {
    let extension = Path::new(file).extension().map(|e| e.to_string_lossy().to_lowercase());
    let is_text = matches!(extension.as_deref(), None | Some("md" | "txt"));
    (is_text || name(file).to_uppercase().starts_with("LICEN")) && file.split('/').any(|part| NOTICE.is_match(part))
}

#[cfg(test)]
mod tests {
    use super::is_notice;

    #[test]
    fn files_about_licences() {
        for yes in ["LICENSE", "LICENSE-MIT", "license.txt", "COPYING", "src/LICENSE.foo", "third-party/zlib/README.md"]
        {
            assert!(is_notice(yes), "{yes}");
        }
        for no in ["README.md", "src/lib.rs", "src/notice.rs", "notice.png"] {
            assert!(!is_notice(no), "{no}");
        }
    }
}
