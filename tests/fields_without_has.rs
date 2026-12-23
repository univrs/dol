//! A field is written `name: type`, without `has` (approved 2026-12-23).
//!
//! DOL 0.9 rejects both `has` forms: `has name: type` (a field) and
//! `subject has property` (prose). `Parser::legacy`, used by `dol-migrate`,
//! still reads them and records how to rewrite each.

use metadol::ast::{Declaration, HasField, Statement};
use metadol::parser::Parser;

const DOCS: &str = "\n\ndocs {\n    D.\n}\n";

fn gen_fields(body: &str) -> Vec<HasField> {
    let src = format!("gen G {{\n{body}\n}}{DOCS}");
    let file = metadol::parse_dol_file(&src).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let Declaration::Gene(g) = &file.declarations[0] else {
        panic!("not a gen")
    };
    g.statements
        .iter()
        .filter_map(|s| match s {
            Statement::HasField(h) => Some((**h).clone()),
            _ => None,
        })
        .collect()
}

/// The fields the legacy (0.8) parser reads from a gen body.
fn legacy_gen_fields(body: &str) -> Vec<HasField> {
    let src = format!("gen G {{\n{body}\n}}{DOCS}");
    let file = Parser::legacy(&src)
        .parse_file()
        .unwrap_or_else(|e| panic!("{e}\n{src}"));
    let Declaration::Gene(g) = &file.declarations[0] else {
        panic!("not a gen")
    };
    g.statements
        .iter()
        .filter_map(|s| match s {
            Statement::HasField(h) => Some((**h).clone()),
            _ => None,
        })
        .collect()
}

/// The migrations the legacy parser records.
fn migrations(src: &str) -> Vec<String> {
    let mut p = Parser::legacy(src);
    p.parse_file().unwrap_or_else(|e| panic!("{e}"));
    p.migrations().iter().map(|d| d.message.clone()).collect()
}

/// The same field, minus its source location.
fn shape(h: &HasField) -> String {
    format!(
        "{} {:?} {:?} {:?} {:?} {}",
        h.name,
        h.type_,
        h.default.as_ref().map(|e| format!("{e:?}")),
        h.constraint.as_ref().map(|e| format!("{e:?}")),
        h.crdt_annotation.as_ref().map(|c| c.strategy),
        h.personal
    )
}

#[test]
fn a_field_takes_a_default_and_a_where_constraint() {
    let f = gen_fields("    n: u64 = 5 where n > 0");
    assert_eq!(f.len(), 1);
    assert!(f[0].default.is_some(), "default dropped");
    assert!(f[0].constraint.is_some(), "where dropped");
    let f = gen_fields("    n: u64 where n > 0");
    assert!(f[0].default.is_none() && f[0].constraint.is_some());
}

#[test]
fn annotations_are_kept_on_a_field() {
    let f = gen_fields("    @crdt(lww) n: u64\n    @personal e: string\n    @personal @crdt(or_set) tags: Set<string>");
    assert_eq!(f.len(), 3);
    assert!(f[0].crdt_annotation.is_some(), "@crdt dropped");
    assert!(f[1].personal, "@personal dropped");
    assert!(f[2].personal && f[2].crdt_annotation.is_some());
}

/// Negative oracle: an annotation is never silently thrown away.
#[test]
fn an_annotation_not_followed_by_a_field_is_an_error() {
    for body in ["    @personal\n}", "    @crdt(lww) uses other.gen"] {
        let src = format!("gen G {{\n{body}\n}}{DOCS}");
        assert!(metadol::parse_dol_file(&src).is_err(), "accepted: {body}");
    }
}

#[test]
fn a_keyword_can_name_a_field() {
    let names = [
        "exegesis", "docs", "law", "rule", "uses", "each", "all", "type", "from", "state",
    ];
    let body: Vec<String> = names.iter().map(|n| format!("    {n}: i64")).collect();
    let f = gen_fields(&body.join("\n"));
    let got: Vec<&str> = f.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(got, names);
}

/// The 0.8 `has` form reads (in legacy mode) as the same field.
#[test]
fn the_has_form_gives_the_same_field() {
    let rows = [
        "n: u64 = 5 where n > 0",
        "@crdt(lww) n: u64",
        "@personal e: string",
        "each: i64",
        "exegesis: string",
    ];
    for row in rows {
        let with_has = match row.split_once(' ') {
            Some((a, rest)) if a.starts_with('@') => format!("{a} has {rest}"),
            _ => format!("has {row}"),
        };
        let a = gen_fields(&format!("    {row}"));
        let b = legacy_gen_fields(&format!("    {with_has}"));
        assert_eq!(
            a.iter().map(shape).collect::<Vec<_>>(),
            b.iter().map(shape).collect::<Vec<_>>(),
            "{row}"
        );
    }
}

#[test]
fn bodies_keep_working_around_fields() {
    let src = format!(
        "gen G {{\n    n: u64\n    docs {{\n        inner\n    }}\n    fun get(g: G) -> u64 {{\n        return g.n\n    }}\n    uses other.gen\n}}{DOCS}"
    );
    let file = metadol::parse_dol_file(&src).unwrap_or_else(|e| panic!("{e}"));
    let Declaration::Gene(g) = &file.declarations[0] else {
        panic!()
    };
    assert!(g
        .statements
        .iter()
        .any(|s| matches!(s, Statement::Uses { reference, .. } if reference == "other.gen")));
    assert!(g
        .statements
        .iter()
        .any(|s| matches!(s, Statement::Function(_))));
}

#[test]
fn the_has_forms_are_errors_in_0_9() {
    for (body, expected) in [
        ("    has n: u64", "write `n: u64`"),
        ("    @personal has e: string", "write `e: string`"),
        ("    message has content", "gives `content` no type"),
    ] {
        let src = format!("gen G {{\n{body}\n}}{DOCS}");
        let err = metadol::parse_dol_file(&src).expect_err(body).to_string();
        assert!(err.contains(expected), "{body}: {err}");
    }
}

#[test]
fn the_legacy_parser_records_each_has_form() {
    let d = migrations(&format!(
        "gen G {{\n    has n: u64\n    @personal has e: string\n}}{DOCS}"
    ));
    assert_eq!(d.len(), 2, "{d:?}");
    assert!(d[0].contains("`n: u64`"), "{d:?}");
    let d = migrations(&format!("gen g.g {{\n    message has content\n}}{DOCS}"));
    // The prose line, then its move into the docs block.
    assert_eq!(d.len(), 2, "{d:?}");
    assert!(d[0].contains("content"), "{d:?}");
}

#[test]
fn a_field_without_has_needs_no_migration() {
    let d = migrations(&format!(
        "gen G {{\n    n: u64 = 1 where n > 0\n    @personal e: string\n    each: i64\n}}{DOCS}"
    ));
    assert!(d.is_empty(), "{d:?}");
}

/// `dol-check` rejects `has` with its line and the fix.
#[cfg(feature = "cli")]
#[test]
fn dol_check_rejects_has() {
    let dir = tempfile::tempdir().unwrap();
    let run = |name: &str, src: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, src).unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_dol-check"))
            .arg(&path)
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_string()
            + &String::from_utf8_lossy(&out.stderr);
        (out.status.success(), text)
    };
    let (ok, text) = run("old.dol", &format!("gen G {{\n    has n: u64\n}}{DOCS}"));
    assert!(!ok, "{text}");
    assert!(
        text.contains("DOL 0.9 removed `has` before a field: write `n: u64`"),
        "{text}"
    );
    assert!(text.contains("old.dol:2"), "{text}");
    let (ok, text) = run("new.dol", &format!("gen G {{\n    n: u64\n}}{DOCS}"));
    assert!(ok, "{text}");
}

/// The old three-word form after an annotation keeps the annotation
/// (`@crdt(pn_counter) counter has value: i32`) when migrated.
#[test]
fn an_annotation_on_the_subject_has_form_is_kept() {
    let f = legacy_gen_fields(
        "    @crdt(pn_counter)\n    counter has value: i32\n    @personal user has email: string",
    );
    assert_eq!(f.len(), 2);
    assert!(f[0].crdt_annotation.is_some(), "@crdt dropped");
    assert!(f[1].personal, "@personal dropped");
    let d = migrations(&format!(
        "gen G {{\n    @crdt(pn_counter)\n    counter has value: i32\n}}{DOCS}"
    ));
    assert_eq!(d.len(), 1, "{d:?}");
    // An annotation on untyped prose has no field to belong to.
    let src = format!("gen G {{\n    @personal message has content\n}}{DOCS}");
    assert!(Parser::legacy(&src).parse_file().is_err());
}
