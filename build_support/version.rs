//! Embed the source identity in local builds while keeping release versions exact.
use std::process::Command;

fn git(args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("git")
        .arg("--no-optional-locks")
        .args(args)
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

fn git_text(args: &[&str]) -> Option<String> {
    Some(String::from_utf8(git(args)?).ok()?.trim().to_owned())
}

fn watch_git_path(name: &str) {
    if let Some(path) = git_text(&["rev-parse", "--git-path", name]) {
        println!("cargo:rerun-if-changed={path}");
    }
}

fn development_version(base: &str) -> Option<String> {
    // Ignore unrelated enclosing repositories when building an unpacked archive.
    if !git_text(&["rev-parse", "--show-prefix"])?.is_empty() {
        return None;
    }
    watch_git_path("HEAD");
    watch_git_path("index");
    if let Some(reference) = git_text(&["symbolic-ref", "-q", "HEAD"]) {
        watch_git_path(&reference);
    }
    // The index captures staging, while tracked source mtimes capture unstaged edits.
    // Watch individual files to avoid recursively scanning ignored build artifacts.
    let files = git(&["ls-files", "-z"])?;
    for file in files
        .split(|byte| *byte == 0)
        .filter(|file| !file.is_empty())
    {
        let path = std::str::from_utf8(file).ok()?;
        if path.contains(['\n', '\r']) {
            return None;
        }
        println!("cargo:rerun-if-changed={path}");
    }
    let sha = git_text(&["rev-parse", "--verify", "HEAD"])?;
    let short = sha.get(..12)?;
    if !short.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let status = git(&["status", "--porcelain", "--untracked-files=no"])?;
    let marker = if status.is_empty() { "" } else { " (dirty)" };
    Some(format!("{base}.g{short}{marker}"))
}

pub fn emit() {
    let base = std::env::var("CARGO_PKG_VERSION").expect("Cargo package version");
    let version = if base.ends_with("-dev") {
        development_version(&base).unwrap_or_else(|| format!("{base} (revision unknown)"))
    } else {
        base
    };
    println!("cargo:rustc-env=GROVE_BUILD_VERSION={version}");
}
