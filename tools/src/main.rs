//! Checks that every dependency has a permissive licence, and writes `THIRD_PARTY_NOTICES.md`: the licences of the
//! libraries that go into the program.
//!
//! Usage: `cargo run -p licences [-- --check]`. With `--check` nothing is written, and it fails when the file is not up
//! to date.

mod expression;
mod notices;

use std::{error::Error, fs, path::Path, process::Command, process::ExitCode};

use serde::Deserialize;

/// A dependency, as `cargo metadata` describes it.
#[derive(Deserialize)]
struct Package {
    name: String,
    version: String,
    license: Option<String>,
    repository: Option<String>,
    /// Nothing for the packages of this project.
    source: Option<String>,
    manifest_path: String,
}

impl Package {
    fn license(&self) -> &str {
        self.license.as_deref().unwrap_or("unknown")
    }

    fn folder(&self) -> &Path {
        Path::new(&self.manifest_path).parent().expect("the folder of Cargo.toml")
    }
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

/// What a command of cargo writes, for this project with everything turned on.
fn cargo(root: &Path, arguments: &[&str]) -> Result<String, Box<dyn Error>> {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    let output = command
        .args(arguments)
        .args(["--all-features", "--locked", "--manifest-path"])
        .arg(root.join("Cargo.toml"))
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn run(check: bool) -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the folder of the project");
    let metadata: Metadata = serde_json::from_str(&cargo(root, &["metadata", "--format-version", "1"])?)?;
    let packages: Vec<Package> = metadata.packages.into_iter().filter(|p| p.source.is_some()).collect();

    let refused: Vec<String> = packages
        .iter()
        .filter(|p| !expression::allowed(p.license()))
        .map(|p| format!("{} {}: {}", p.name, p.version, p.license()))
        .collect();
    if !refused.is_empty() {
        return Err(format!("licence not allowed:\n{}", refused.join("\n")).into());
    }
    println!("{} libraries, all with an allowed licence", packages.len());

    // unlike the metadata, the tree tells what a library uses from what only its build uses
    let tree = cargo(root, &["tree", "-e", "normal", "--target", "all", "--prefix", "none", "--format", "{p}"])?;
    let text = notices::build(&packages, &tree)?;
    let file = root.join("THIRD_PARTY_NOTICES.md");
    if !check {
        fs::write(&file, text)?;
        println!("THIRD_PARTY_NOTICES.md written");
    } else if fs::read_to_string(&file)? == text {
        println!("THIRD_PARTY_NOTICES.md is up to date");
    } else {
        return Err("THIRD_PARTY_NOTICES.md is out of date: cargo run -p licences".into());
    }
    Ok(())
}

fn main() -> ExitCode {
    let check = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [only] if only == "--check" => true,
        _ => {
            eprintln!("usage: cargo run -p licences [-- --check]");
            return ExitCode::FAILURE;
        }
    };
    match run(check) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
