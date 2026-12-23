//! DOL Syntax Migration Tool
//!
//! Migrates DOL files between versions with different migration paths.
//!
//! # Usage
//!
//! ```bash
//! # Migrate from v0.7.x to v0.8.0
//! dol-migrate 0.7-to-0.8 src/container.dol
//!
//! # Migrate a directory
//! dol-migrate 0.7-to-0.8 src/
//!
//! # Dry run (preview changes without applying)
//! dol-migrate 0.7-to-0.8 --dry-run src/
//!
//! # Show diff of changes (preview only; nothing is written)
//! dol-migrate 0.7-to-0.8 --diff src/
//!
//! # Show diff and apply the changes
//! dol-migrate 0.7-to-0.8 --diff --write src/
//!
//! # Modernize return statements
//! dol-migrate 0.7-to-0.8 --modernize src/
//! ```
//!
//! Files are written in place by default. `--dry-run` and `--diff` are
//! preview-only unless `--write` is also given.
//!
//! Migrations are token-aware: only code positions are rewritten. Line
//! comments (`//`, `--`), string literals, and the bodies of `docs { ... }` /
//! `exegesis { ... }` blocks are never altered.

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use colored::*;
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};

/// DOL migration CLI
#[derive(Parser)]
#[command(name = "dol-migrate")]
#[command(about = "Migrate DOL files between versions", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Migrate from v0.7.x to v0.8.0
    #[command(name = "0.7-to-0.8")]
    V07ToV08 {
        /// Path to file or directory to migrate
        path: PathBuf,

        /// Preview changes without applying
        #[arg(long, conflicts_with = "write")]
        dry_run: bool,

        /// Show diff of changes (preview only unless --write is given)
        #[arg(long)]
        diff: bool,

        /// Write changes to files (the default unless --dry-run or --diff)
        #[arg(long)]
        write: bool,

        /// Modernize return statements (remove 'return' before final expression)
        #[arg(long)]
        modernize: bool,
    },

    /// Migrate from v0.8.x to v0.9: fields without `has`, prose into docs,
    /// and the 0.8 spellings (`gene`, `exegesis`, `Int64`, …) renamed
    #[command(name = "0.8-to-0.9")]
    V08ToV09 {
        /// Path to file or directory to migrate
        path: PathBuf,

        /// Preview changes without applying
        #[arg(long, conflicts_with = "write")]
        dry_run: bool,

        /// Show diff of changes (preview only unless --write is given)
        #[arg(long)]
        diff: bool,

        /// Write changes to files (the default unless --dry-run or --diff)
        #[arg(long)]
        write: bool,
    },

    /// Migrate from v0.2 to v0.3 (legacy)
    #[command(name = "0.2-to-0.3")]
    V02ToV03 {
        /// Path to file or directory to migrate
        path: PathBuf,

        /// Preview changes without applying
        #[arg(long, conflicts_with = "write")]
        dry_run: bool,

        /// Show diff of changes (preview only unless --write is given)
        #[arg(long)]
        diff: bool,

        /// Write changes to files (the default unless --dry-run or --diff)
        #[arg(long)]
        write: bool,
    },
}

/// Migration rules from v0.2 to v0.3
const MIGRATIONS_V02_TO_V03: &[(&str, &str)] = &[
    // Bindings: let → val, let mut → var
    (r"\blet\s+mut\s+(\w+)", "var $1"),
    (r"\blet\s+(\w+)", "val $1"),
    // Quantifiers: each/all → forall
    (r"\beach\s+(\w+)\s+in\b", "forall $1 in"),
    (r"\ball\s+(\w+)\s+in\b", "forall $1 in"),
    // Module: module → mod
    (r"\bmodule\s+", "mod "),
    // Negation: never → not
    (r"\bnever\s+", "not "),
    // Inheritance: derives from → extends
    (r"\bderives\s+from\s+", "extends "),
    // Equality: matches → ==
    (r"\bmatches\s+", "== "),
    // Test syntax: given → val (in test context)
    (r"\bgiven\s+(\w+)\s*=", "val $1 ="),
    // then → assert (in test context)
    (r"\bthen\s+", "assert "),
];

/// Migration rules from v0.7 to v0.8
fn get_migrations_v07_to_v08() -> Vec<(Regex, &'static str, String)> {
    vec![
        // Keywords (word boundaries to avoid partial matches)
        (
            Regex::new(r"\bgene\b").unwrap(),
            "gene → gen",
            "gen".to_string(),
        ),
        (
            Regex::new(r"\bconstraint\b").unwrap(),
            "constraint → rule",
            "rule".to_string(),
        ),
        (
            Regex::new(r"\bevolves\b").unwrap(),
            "evolves → evo",
            "evo".to_string(),
        ),
        (
            Regex::new(r"\bexegesis\b").unwrap(),
            "exegesis → docs",
            "docs".to_string(),
        ),
        // Signed integer types
        (
            Regex::new(r"\bInt8\b").unwrap(),
            "Int8 → i8",
            "i8".to_string(),
        ),
        (
            Regex::new(r"\bInt16\b").unwrap(),
            "Int16 → i16",
            "i16".to_string(),
        ),
        (
            Regex::new(r"\bInt32\b").unwrap(),
            "Int32 → i32",
            "i32".to_string(),
        ),
        (
            Regex::new(r"\bInt64\b").unwrap(),
            "Int64 → i64",
            "i64".to_string(),
        ),
        // Unsigned integer types
        (
            Regex::new(r"\bUInt8\b").unwrap(),
            "UInt8 → u8",
            "u8".to_string(),
        ),
        (
            Regex::new(r"\bUInt16\b").unwrap(),
            "UInt16 → u16",
            "u16".to_string(),
        ),
        (
            Regex::new(r"\bUInt32\b").unwrap(),
            "UInt32 → u32",
            "u32".to_string(),
        ),
        (
            Regex::new(r"\bUInt64\b").unwrap(),
            "UInt64 → u64",
            "u64".to_string(),
        ),
        // Float types
        (
            Regex::new(r"\bFloat32\b").unwrap(),
            "Float32 → f32",
            "f32".to_string(),
        ),
        (
            Regex::new(r"\bFloat64\b").unwrap(),
            "Float64 → f64",
            "f64".to_string(),
        ),
        // Other primitive types
        (
            Regex::new(r"\bBool\b").unwrap(),
            "Bool → bool",
            "bool".to_string(),
        ),
        (
            Regex::new(r"\bString\b").unwrap(),
            "String → string",
            "string".to_string(),
        ),
        (
            Regex::new(r"\bVoid\b").unwrap(),
            "Void → ()",
            "()".to_string(),
        ),
        // Generic types
        (
            Regex::new(r"\bList<([^>]+)>").unwrap(),
            "List<T> → Vec<T>",
            "Vec<$1>".to_string(),
        ),
        (
            Regex::new(r"\bOptional<([^>]+)>").unwrap(),
            "Optional<T> → Option<T>",
            "Option<$1>".to_string(),
        ),
    ]
}

/// Return statement modernization pattern
fn get_return_modernization_regex() -> Regex {
    // Match: return <expr> at end of block (before closing brace)
    // This is a simplified pattern - in production, you'd want a proper AST-based approach
    Regex::new(r"(?m)^\s*return\s+([^;\n]+)\s*\n\s*}").unwrap()
}

/// Migration result
#[derive(Debug)]
pub struct MigrationResult {
    pub path: PathBuf,
    pub original: String,
    pub migrated: String,
    pub changes: Vec<String>,
}

impl MigrationResult {
    pub fn has_changes(&self) -> bool {
        self.original != self.migrated
    }

    pub fn generate_diff(&self) -> String {
        if !self.has_changes() {
            return String::new();
        }

        let mut diff = String::new();
        diff.push_str(&format!("--- {}\n", self.path.display()));
        diff.push_str(&format!("+++ {}\n", self.path.display()));

        let original_lines: Vec<&str> = self.original.lines().collect();
        let migrated_lines: Vec<&str> = self.migrated.lines().collect();

        for (i, (orig, migr)) in original_lines.iter().zip(migrated_lines.iter()).enumerate() {
            if orig != migr {
                diff.push_str(&format!("{:4} - {}\n", i + 1, orig));
                diff.push_str(&format!("{:4} + {}\n", i + 1, migr));
            }
        }

        diff
    }
}

/// A slice of source text, tagged with whether migrations may rewrite it.
struct Segment {
    /// `true` for code positions; `false` for comments, string literals and
    /// `docs`/`exegesis` block bodies, which must never be altered.
    is_code: bool,
    text: String,
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Split source into code and protected (prose) segments, mirroring the
/// lexer: `//` and `--` line comments, `"..."` strings with `\` escapes, and
/// raw `docs { ... }` / `exegesis { ... }` bodies with nested braces.
fn split_segments(source: &str) -> Vec<Segment> {
    let bytes = source.as_bytes();
    let mut segments = Vec::new();
    let mut code_start = 0;
    let mut i = 0;

    let push = |segments: &mut Vec<Segment>, is_code: bool, start: usize, end: usize| {
        if start < end {
            segments.push(Segment {
                is_code,
                text: source[start..end].to_string(),
            });
        }
    };

    while i < bytes.len() {
        if !source.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let rest = &source[i..];
        let protected_end = if rest.starts_with("//") || rest.starts_with("--") {
            Some(rest.find('\n').map_or(bytes.len(), |n| i + n))
        } else if bytes[i] == b'"' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != b'"' {
                j += if bytes[j] == b'\\' { 2 } else { 1 };
            }
            Some((j + 1).min(bytes.len()))
        } else {
            None
        };
        if let Some(end) = protected_end {
            push(&mut segments, true, code_start, i);
            push(&mut segments, false, i, end);
            i = end;
            code_start = end;
            continue;
        }

        // `docs {` / `exegesis {`: keyword stays code, body is protected.
        let at_word_start = i == 0 || !is_ident_byte(bytes[i - 1]);
        let keyword = ["docs", "exegesis"].into_iter().find(|kw| {
            at_word_start
                && rest.starts_with(kw)
                && !rest
                    .as_bytes()
                    .get(kw.len())
                    .is_some_and(|&b| is_ident_byte(b))
        });
        if let Some(kw) = keyword {
            let after_kw = i + kw.len();
            let brace = source[after_kw..]
                .find(|c: char| !c.is_whitespace())
                .map(|n| after_kw + n)
                .filter(|&n| bytes[n] == b'{');
            if let Some(brace) = brace {
                let body_start = brace + 1;
                let mut depth = 1;
                let mut j = body_start;
                while j < bytes.len() {
                    match bytes[j] {
                        b'{' => depth += 1,
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
                push(&mut segments, true, code_start, body_start);
                push(&mut segments, false, body_start, j);
                i = j;
                code_start = j;
                continue;
            }
        }

        i += 1;
    }
    push(&mut segments, true, code_start, bytes.len());
    segments
}

/// Apply `regex` to code segments only. Returns whether anything matched.
fn replace_in_code(segments: &mut [Segment], regex: &Regex, replacement: &str) -> bool {
    let mut matched = false;
    for seg in segments.iter_mut().filter(|s| s.is_code) {
        if regex.is_match(&seg.text) {
            matched = true;
            seg.text = regex.replace_all(&seg.text, replacement).to_string();
        }
    }
    matched
}

fn join_segments(segments: &[Segment]) -> String {
    segments.iter().map(|s| s.text.as_str()).collect()
}

/// Apply v0.7 to v0.8 migration rules
fn migrate_v07_to_v08(source: &str, modernize: bool) -> (String, Vec<String>) {
    let mut segments = split_segments(source);
    let mut changes = Vec::new();

    // Apply keyword and type migrations
    for (regex, description, replacement) in get_migrations_v07_to_v08() {
        if replace_in_code(&mut segments, &regex, &replacement) {
            changes.push(description.to_string());
        }
    }

    // Apply return statement modernization if requested
    if modernize && replace_in_code(&mut segments, &get_return_modernization_regex(), "$1\n}") {
        changes.push("return <expr> → <expr> (final expression)".to_string());
    }

    (join_segments(&segments), changes)
}

/// Apply the v0.8 to v0.9 migration.
///
/// Driven by the parser in legacy mode, not by patterns: each edit touches
/// exactly the bytes the parser marked, so strings and comments are never
/// rewritten.
/// - `has name: type` becomes `name: type`.
/// - Prose statements (`has`, `is`, `derives from`, `requires`, `emits`,
///   `matches`, `never`, `each`/`all`) move into their declaration's docs
///   block, which is created when missing.
/// - A trait's `X is state` becomes `fun is_state() -> bool`.
/// - What needs a person (a rule with no `holds` check, a `rule` or `law`
///   nested in a body) is reported, never deleted.
///
/// A file that does not parse even in legacy mode is left as it is.
fn migrate_v08_to_v09(source: &str) -> (String, Vec<String>) {
    let mut parser = metadol::Parser::legacy(source);
    // On a parse error, migrate only the declarations before the one that
    // failed: they parsed completely, so their edits are whole.
    let (done, failure) = match parser.parse_file() {
        Ok(_) => (usize::MAX, None),
        Err(e) => (parser.declaration_start(), Some(e)),
    };
    let migrations: Vec<&metadol::parser::Migration> = parser
        .migrations()
        .iter()
        .filter(|m| m.span.start < done)
        .collect();
    let mut edits: Vec<(std::ops::Range<usize>, String)> = migrations
        .iter()
        .flat_map(|m| m.edits.iter().cloned())
        .collect();
    edits.sort_by_key(|(r, _)| (std::cmp::Reverse(r.start), std::cmp::Reverse(r.end)));
    let mut migrated = source.to_string();
    let mut floor = usize::MAX;
    for (r, text) in &edits {
        // Edits never overlap; skip one that would rather than corrupt.
        if r.end > floor {
            continue;
        }
        migrated.replace_range(r.clone(), text);
        floor = r.start;
    }
    let mut changes = Vec::new();
    if let Some(e) = failure {
        if migrations.is_empty() {
            return (source.to_string(), vec![format!("not migrated: {e}")]);
        }
        changes.push(format!("partly migrated; the rest does not parse: {e}"));
    }
    for m in &migrations {
        if m.edits.is_empty() {
            changes.push(format!("line {}: fix by hand: {}", m.span.line, m.message));
        }
    }
    let count = |needle: &str| {
        migrations
            .iter()
            .filter(|m| !m.edits.is_empty() && m.message.contains(needle))
            .count()
    };
    let fields = count("removed `has` before a field");
    let states = count("in a trait, write the state query");
    let prose = count("compiles to nothing") + count("removed prose `has`");
    let renamed = count("`: write `");
    if fields > 0 {
        changes.push(format!("has name: type → name: type ({fields} field(s))"));
    }
    if states > 0 {
        changes.push(format!("trait `X is s` → fun is_s() -> bool ({states})"));
    }
    if prose > 0 {
        changes.push(format!("prose → docs ({prose} line(s))"));
    }
    if renamed > 0 {
        changes.push(format!(
            "0.8 spellings → 0.9 (gene → gen, exegesis → docs, Int64 → i64, …: {renamed})"
        ));
    }
    (migrated, changes)
}

/// Apply v0.2 to v0.3 migration rules
fn migrate_v02_to_v03(source: &str) -> (String, Vec<String>) {
    let mut segments = split_segments(source);
    let mut changes = Vec::new();

    for (pattern, replacement) in MIGRATIONS_V02_TO_V03 {
        let re = Regex::new(pattern).expect("Invalid regex pattern");
        if replace_in_code(&mut segments, &re, replacement) {
            changes.push(format!("{} -> {}", pattern, replacement));
        }
    }

    (join_segments(&segments), changes)
}

/// Whether files should be written: explicitly with `--write`, otherwise by
/// default unless a preview flag (`--dry-run`, `--diff`) was given.
fn should_write(dry_run: bool, diff: bool, write: bool) -> bool {
    write || !(dry_run || diff)
}

/// Migrate a single file
fn migrate_file(
    path: &Path,
    migration_fn: impl Fn(&str) -> (String, Vec<String>),
) -> Result<MigrationResult> {
    let original = fs::read_to_string(path)
        .with_context(|| format!("Failed to read file: {}", path.display()))?;

    let (migrated, changes) = migration_fn(&original);

    Ok(MigrationResult {
        path: path.to_path_buf(),
        original,
        migrated,
        changes,
    })
}

/// Migrate all .dol files in a directory
fn migrate_directory(
    dir: &Path,
    migration_fn: &impl Fn(&str) -> (String, Vec<String>),
) -> Result<Vec<MigrationResult>> {
    let mut results = Vec::new();

    for entry in
        fs::read_dir(dir).with_context(|| format!("Failed to read directory: {}", dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();

        if path.is_dir() {
            results.extend(migrate_directory(&path, migration_fn)?);
        } else if path.extension().is_some_and(|e| e == "dol") {
            results.push(migrate_file(&path, migration_fn)?);
        }
    }

    Ok(results)
}

/// Process migration results
fn process_results(results: Vec<MigrationResult>, write: bool, show_diff: bool) -> Result<()> {
    let mut total_files = 0;
    let mut changed_files = 0;

    for result in results {
        total_files += 1;

        if result.has_changes() {
            changed_files += 1;

            if show_diff {
                println!("{}", result.generate_diff());
            } else {
                println!("{} {}", "✓".green().bold(), result.path.display());
                for change in &result.changes {
                    println!("  {} {}", "→".blue(), change);
                }
            }

            if write {
                fs::write(&result.path, &result.migrated)
                    .with_context(|| format!("Failed to write file: {}", result.path.display()))?;
            }
        } else if !show_diff && result.changes.is_empty() {
            println!("{} {} (no changes)", "·".dimmed(), result.path.display());
        } else if !show_diff {
            // Nothing rewritten, but something needs a person.
            println!("{} {}", "⚠".yellow(), result.path.display());
            for change in &result.changes {
                println!("  {} {}", "→".blue(), change);
            }
        }
    }

    println!();
    if !write {
        println!(
            "{} {} files scanned, {} would be changed",
            "PREVIEW:".yellow().bold(),
            total_files,
            changed_files
        );
        if changed_files > 0 {
            println!("Re-run with {} to apply changes.", "--write".cyan());
        }
    } else {
        println!(
            "{} {} files processed, {} files updated",
            "DONE:".green().bold(),
            total_files,
            changed_files
        );
    }

    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::V07ToV08 {
            path,
            dry_run,
            diff,
            write,
            modernize,
        } => {
            let write = should_write(dry_run, diff, write);
            println!(
                "{} Migrating from {} to {}",
                "→".blue().bold(),
                "v0.7.x".cyan(),
                "v0.8.0".cyan()
            );

            if !write {
                println!("{}", "(preview - no files will be modified)".yellow());
            }
            if modernize {
                println!("{}", "(modernizing return statements)".yellow());
            }
            println!();

            let migration_fn = move |s: &str| migrate_v07_to_v08(s, modernize);

            let results = if path.is_dir() {
                migrate_directory(&path, &migration_fn)?
            } else {
                vec![migrate_file(&path, migration_fn)?]
            };

            process_results(results, write, diff)?;
        }

        Commands::V08ToV09 {
            path,
            dry_run,
            diff,
            write,
        } => {
            let write = should_write(dry_run, diff, write);
            println!(
                "{} Migrating from {} to {}",
                "→".blue().bold(),
                "v0.8.x".cyan(),
                "v0.9".cyan()
            );
            if !write {
                println!("{}", "(preview - no files will be modified)".yellow());
            }
            println!();

            let results = if path.is_dir() {
                migrate_directory(&path, &migrate_v08_to_v09)?
            } else {
                vec![migrate_file(&path, migrate_v08_to_v09)?]
            };

            process_results(results, write, diff)?;
        }

        Commands::V02ToV03 {
            path,
            dry_run,
            diff,
            write,
        } => {
            let write = should_write(dry_run, diff, write);
            println!(
                "{} Migrating from {} to {} (legacy)",
                "→".blue().bold(),
                "v0.2".cyan(),
                "v0.3".cyan()
            );

            if !write {
                println!("{}", "(preview - no files will be modified)".yellow());
            }
            println!();

            let migration_fn = |s: &str| migrate_v02_to_v03(s);

            let results = if path.is_dir() {
                migrate_directory(&path, &migration_fn)?
            } else {
                vec![migrate_file(&path, migration_fn)?]
            };

            process_results(results, write, diff)?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // v0.8 to v0.9 tests

    #[test]
    fn test_v09_drops_has_before_fields() {
        let src = "gen G {\n    has n: u64 = 5 where n > 0\n    @crdt(lww) has t: string\n    @personal  has   e: string\n    self has k: i64\n    @crdt(pn_counter)\n    counter has v: i32\n    m: i64\n}\n\ndocs {\n    G has n, and \"has x: y\" stays.\n}\n";
        let (out, changes) = migrate_v08_to_v09(src);
        assert_eq!(
            out,
            "gen G {\n    n: u64 = 5 where n > 0\n    @crdt(lww) t: string\n    @personal  e: string\n    k: i64\n    @crdt(pn_counter)\n    v: i32\n    m: i64\n}\n\ndocs {\n    G has n, and \"has x: y\" stays.\n}\n"
        );
        assert_eq!(changes, vec!["has name: type → name: type (5 field(s))"]);
        // The result parses to the same fields, and migrating again changes nothing.
        let again = migrate_v08_to_v09(&out);
        assert_eq!(again, (out.clone(), vec![]));
    }

    /// Migrated output must parse with the 0.9 parser.
    fn parses_in_0_9(src: &str) {
        if let Err(e) = metadol::Parser::new(src).parse_file() {
            panic!("migrated source does not parse in 0.9: {e}\n{src}");
        }
    }

    #[test]
    fn test_v09_renames_the_08_spellings() {
        let src = "gene g.a {\n    n: Int64\n    m: UInt8\n    f: Float64\n    b: Bool\n    s: String\n    l: List<Int32>\n    o: Optional<UInt64>\n    fun v() -> Void {\n    }\n}\n\nexegesis {\n    A gene with every 0.8 type name.\n}\n\nconstraint g.c {\n    holds { true }\n}\n\nexegesis {\n    A rule.\n}\n\nevolves g.a @ 0.0.2 > 0.0.1 {\n    adds k: Int16\n}\n\nexegesis {\n    Adds k.\n}\n";
        let (out, changes) = migrate_v08_to_v09(src);
        assert_eq!(
            out,
            "gen g.a {\n    n: i64\n    m: u8\n    f: f64\n    b: bool\n    s: string\n    l: Vec<i32>\n    o: Option<u64>\n    fun v() -> () {\n    }\n}\n\ndocs {\n    A gene with every 0.8 type name.\n}\n\nrule g.c {\n    holds { true }\n}\n\ndocs {\n    A rule.\n}\n\nevo g.a @ 0.0.2 > 0.0.1 {\n    adds k: i16\n}\n\ndocs {\n    Adds k.\n}\n"
        );
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert!(changes[0].starts_with("0.8 spellings → 0.9"), "{changes:?}");
        assert!(changes[0].ends_with(": 17)"), "{changes:?}");
        parses_in_0_9(&out);
    }

    /// Negative oracle: the words inside docs, strings and comments are
    /// never renamed, and neither is a field named `exegesis`.
    #[test]
    fn test_v09_renames_only_code() {
        let src = "gen g.a {\n    exegesis: i64\n    label: string = \"a gene of String\"\n}\n\n// a gene, Int64\ndocs {\n    A gene with an exegesis field; String and Int64 are words here.\n}\n";
        let (out, changes) = migrate_v08_to_v09(src);
        assert_eq!(out, src);
        assert!(changes.is_empty(), "{changes:?}");
    }

    #[test]
    fn test_v09_prose_moves_into_existing_docs() {
        let src =
            "gen hello.world {\n    message has content\n    n: i64\n}\n\ndocs {\n    D.\n}\n";
        let (out, changes) = migrate_v08_to_v09(src);
        assert_eq!(
            out,
            "gen hello.world {\n    n: i64\n}\n\ndocs {\n    D.\n\n  message has content\n}\n"
        );
        assert_eq!(changes, vec!["prose → docs (1 line(s))"]);
        parses_in_0_9(&out);
        assert_eq!(migrate_v08_to_v09(&out), (out.clone(), vec![]));
    }

    #[test]
    fn test_v09_prose_creates_a_docs_block() {
        let src = "system s.t @ 1.0.0 {\n    requires world.abi >= 1.0.0\n    all nodes are peers\n    node derives from seed\n}\n";
        let (out, changes) = migrate_v08_to_v09(src);
        assert_eq!(
            out,
            "system s.t @ 1.0.0 {\n    requires world.abi >= 1.0.0\n}\n\ndocs {\n  all nodes are peers\n  node derives from seed\n}\n"
        );
        assert_eq!(changes, vec!["prose → docs (1 line(s))"]);
        parses_in_0_9(&out);
    }

    #[test]
    fn test_v09_trait_is_becomes_a_state_query() {
        let src = "trait c.life {\n    uses c.exists\n    container is created\n    container is created\n    container is Stopped\n}\n\ndocs {\n    L.\n}\n";
        let (out, changes) = migrate_v08_to_v09(src);
        assert_eq!(
            out,
            "trait c.life {\n    uses c.exists\n    fun is_created() -> bool\n    fun is_stopped() -> bool\n}\n\ndocs {\n    L.\n}\n"
        );
        assert_eq!(changes, vec!["trait `X is s` → fun is_s() -> bool (3)"]);
        parses_in_0_9(&out);
    }

    #[test]
    fn test_v09_evo_prose_moves_with_its_keyword() {
        let src = "evo c.life @ 0.0.2 > 0.0.1 {\n    adds container is paused\n    adds pause_count: u32\n}\n\ndocs {\n    E.\n}\n";
        let (out, _) = migrate_v08_to_v09(src);
        assert_eq!(
            out,
            "evo c.life @ 0.0.2 > 0.0.1 {\n    adds pause_count: u32\n}\n\ndocs {\n    E.\n\n  adds container is paused\n}\n"
        );
        parses_in_0_9(&out);
    }

    #[test]
    fn test_v09_nested_rule_and_law_move_into_docs() {
        let src = "gen g.g {\n    n: i64\n    rule positive {\n        n > 0\n    }\n    law l(x: G) {\n        x.n >= 0\n    }\n}\n\ndocs {\n    D.\n}\n";
        let (out, changes) = migrate_v08_to_v09(src);
        assert_eq!(
            out,
            "gen g.g {\n    n: i64\n}\n\ndocs {\n    D.\n\n  rule positive {\n  n > 0\n  }\n  law l(x: G) {\n  x.n >= 0\n  }\n}\n"
        );
        assert_eq!(changes, vec!["prose → docs (2 line(s))"]);
        parses_in_0_9(&out);
    }

    #[test]
    fn test_v09_prose_only_rule_is_flagged_for_a_person() {
        let src =
            "rule sprout.deterministic {\n    state_hash matches seed\n}\n\ndocs {\n    D.\n}\n";
        let (out, changes) = migrate_v08_to_v09(src);
        assert_eq!(
            out,
            "rule sprout.deterministic {\n}\n\ndocs {\n    D.\n\n  state_hash matches seed\n}\n"
        );
        assert_eq!(changes.len(), 2, "{changes:?}");
        assert!(
            changes[0]
                .starts_with("line 1: fix by hand: rule `sprout.deterministic` checks nothing"),
            "{changes:?}"
        );
        // Still an error in 0.9 until a person adds a check or deletes it.
        assert!(metadol::Parser::new(&out).parse_file().is_err());
    }

    #[test]
    fn test_v09_unparsable_file_is_left_alone() {
        let src = "gen G {\n    has n: u64\n";
        let (out, changes) = migrate_v08_to_v09(src);
        assert_eq!(out, src);
        assert!(changes[0].starts_with("not migrated:"), "{changes:?}");
    }

    #[test]
    fn test_v09_declarations_before_a_parse_error_are_migrated() {
        let src = "gen a.a {\n    has n: u64\n    thing has label\n}\n\ndocs {\n    A.\n}\n\ngen b.b {\n    has m: u64\n    x has y\n    ???\n}\n";
        let (out, changes) = migrate_v08_to_v09(src);
        assert_eq!(
            out,
            "gen a.a {\n    n: u64\n}\n\ndocs {\n    A.\n\n  thing has label\n}\n\ngen b.b {\n    has m: u64\n    x has y\n    ???\n}\n"
        );
        assert!(changes[0].starts_with("partly migrated"), "{changes:?}");
    }

    // v0.2 to v0.3 tests
    #[test]
    fn test_v02_migrate_let_to_val() {
        let (result, changes) = migrate_v02_to_v03("let x = 42");
        assert_eq!(result, "val x = 42");
        assert!(!changes.is_empty());
    }

    #[test]
    fn test_v02_migrate_let_mut_to_var() {
        let (result, _) = migrate_v02_to_v03("let mut counter = 0");
        assert_eq!(result, "var counter = 0");
    }

    #[test]
    fn test_v02_migrate_module_to_mod() {
        let (result, _) = migrate_v02_to_v03("module dol.parser @ 0.3.0");
        assert_eq!(result, "mod dol.parser @ 0.3.0");
    }

    // v0.7 to v0.8 tests
    #[test]
    fn test_v08_migrate_gene_to_gen() {
        let (result, changes) = migrate_v07_to_v08("gene container.exists {", false);
        assert_eq!(result, "gen container.exists {");
        assert!(changes.contains(&"gene → gen".to_string()));
    }

    #[test]
    fn test_v08_migrate_constraint_to_rule() {
        let (result, _) = migrate_v07_to_v08("constraint must_exist {", false);
        assert_eq!(result, "rule must_exist {");
    }

    #[test]
    fn test_v08_migrate_exegesis_to_docs() {
        let (result, _) = migrate_v07_to_v08("exegesis {", false);
        assert_eq!(result, "docs {");
    }

    #[test]
    fn test_v08_migrate_evolves_to_evo() {
        let (result, _) = migrate_v07_to_v08("evolves 0.1.0 -> 0.2.0", false);
        assert_eq!(result, "evo 0.1.0 -> 0.2.0");
    }

    #[test]
    fn test_v08_migrate_int_types() {
        let (result, _) = migrate_v07_to_v08("val x: Int32 = 42", false);
        assert_eq!(result, "val x: i32 = 42");

        let (result, _) = migrate_v07_to_v08("val y: UInt64 = 100", false);
        assert_eq!(result, "val y: u64 = 100");
    }

    #[test]
    fn test_v08_migrate_float_types() {
        let (result, _) = migrate_v07_to_v08("val x: Float32 = 3.14", false);
        assert_eq!(result, "val x: f32 = 3.14");

        let (result, _) = migrate_v07_to_v08("val y: Float64 = 2.718", false);
        assert_eq!(result, "val y: f64 = 2.718");
    }

    #[test]
    fn test_v08_migrate_bool_and_string() {
        let (result, _) = migrate_v07_to_v08("val flag: Bool = true", false);
        assert_eq!(result, "val flag: bool = true");

        let (result, _) = migrate_v07_to_v08("val name: String = \"test\"", false);
        assert_eq!(result, "val name: string = \"test\"");
    }

    #[test]
    fn test_v08_migrate_void_type() {
        let (result, _) = migrate_v07_to_v08("fun action() -> Void {", false);
        assert_eq!(result, "fun action() -> () {");
    }

    #[test]
    fn test_v08_migrate_list_type() {
        let (result, _) = migrate_v07_to_v08("val items: List<Int32>", false);
        assert_eq!(result, "val items: Vec<i32>");
    }

    #[test]
    fn test_v08_migrate_optional_type() {
        let (result, _) = migrate_v07_to_v08("val maybe: Optional<String>", false);
        assert_eq!(result, "val maybe: Option<string>");
    }

    #[test]
    fn test_v08_migrate_nested_generics() {
        let (result, _) = migrate_v07_to_v08("val data: List<Optional<Int32>>", false);
        assert_eq!(result, "val data: Vec<Option<i32>>");
    }

    #[test]
    fn test_v08_migrate_return_modernization() {
        let source = r#"fun calc() -> Int32 {
    return 42
}"#;
        let (result, changes) = migrate_v07_to_v08(source, true);
        assert!(result.contains("42\n}"));
        assert!(!result.contains("return 42"));
        assert!(changes.iter().any(|c| c.contains("return")));
    }

    #[test]
    fn test_v08_full_migration() {
        let source = r#"gene container.exists {
    identity: String
    status: Int32
}

exegesis {
    A container is the fundamental unit.
}

constraint must_have_id {
}

docs {
  container.identity never empty
}

fun get_status() -> Int32 {
    return status
}
"#;
        let (result, _) = migrate_v07_to_v08(source, true);

        assert!(result.contains("gen container.exists"));
        assert!(result.contains("docs {"));
        assert!(result.contains("rule must_have_id"));
        assert!(result.contains("identity: string"));
        assert!(result.contains("status: i32"));
        assert!(result.contains("-> i32"));
        assert!(!result.contains("return status"));
    }

    #[test]
    fn test_should_write_semantics() {
        assert!(should_write(false, false, false));
        assert!(!should_write(true, false, false));
        assert!(!should_write(false, true, false));
        assert!(should_write(false, true, true));
    }

    #[test]
    fn test_v08_docs_body_never_altered() {
        let source = "docs {\n  A gene with String and constraint { nested gene }.\n}\n";
        let (result, _) = migrate_v07_to_v08(source, true);
        assert_eq!(
            result,
            "docs {\n  A gene with String and constraint { nested gene }.\n}\n"
        );
        let (result, _) = migrate_v07_to_v08("exegesis{ gene Int32 }\ngene x {", false);
        assert_eq!(result, "docs{ gene Int32 }\ngen x {");
    }

    #[test]
    fn test_v08_comments_and_strings_never_altered() {
        let source = "gene a { // gene Int32\n-- constraint here\nhas s: \"gene \\\" Bool\" }";
        let (result, _) = migrate_v07_to_v08(source, false);
        assert_eq!(
            result,
            "gen a { // gene Int32\n-- constraint here\nhas s: \"gene \\\" Bool\" }"
        );
    }

    #[test]
    fn test_v08_non_ascii_prose_is_safe() {
        let source = "// ünïcödé gene\ngene é { has x: Int32 }";
        let (result, _) = migrate_v07_to_v08(source, false);
        assert_eq!(result, "// ünïcödé gene\ngen é { has x: i32 }");
    }

    #[test]
    fn test_v02_docs_body_never_altered() {
        let (result, _) = migrate_v02_to_v03("exegesis {\n  then let it never matter\n}");
        assert_eq!(result, "exegesis {\n  then let it never matter\n}");
    }

    #[test]
    fn test_v08_no_partial_matches() {
        // Ensure we don't match partial words
        let (result, _) = migrate_v07_to_v08("val gene_name = \"test\"", false);
        // Should not change gene_name to gen_name
        assert!(result.contains("gene_name"));
    }
}
