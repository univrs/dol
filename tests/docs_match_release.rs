//! The README and changelog ship inside the crate and are shown on crates.io,
//! where a published version can never be corrected. dol 0.8.3 went out with
//! the README of 0.8.2. These tests fail when the version is bumped without
//! updating the text that names it.

const VERSION: &str = env!("CARGO_PKG_VERSION");
const README: &str = include_str!("../README.md");
const CHANGELOG: &str = include_str!("../CHANGELOG.md");

/// The README names the release it describes in these places.
#[test]
fn readme_describes_this_version() {
    for text in [
        format!("**crate `dol` v{VERSION}**"),
        format!("## What's new in {VERSION}"),
        format!("## Component status (v{VERSION})"),
        format!("(CHANGELOG.md#{}---", VERSION.replace('.', "")),
    ] {
        assert!(
            README.contains(&text),
            "README.md does not contain `{text}`"
        );
    }
}

/// Every dependency line a reader can copy asks for this version.
#[test]
fn readme_dependency_lines_use_this_version() {
    let lines: Vec<&str> = README
        .lines()
        .filter(|l| l.trim_start_matches("# ").starts_with("dol = "))
        .collect();
    assert!(!lines.is_empty(), "README.md shows no `dol = ...` line");
    for line in lines {
        assert!(line.contains(&format!("\"{VERSION}\"")), "{line}");
    }
}

/// The newest dated changelog entry is this version.
#[test]
fn changelog_starts_with_this_version() {
    let newest = CHANGELOG
        .lines()
        .find(|l| l.starts_with("## [") && !l.contains("Unreleased"))
        .expect("a release entry");
    assert!(
        newest.starts_with(&format!("## [{VERSION}] - ")),
        "newest entry is `{newest}`, the crate is {VERSION}"
    );
}
