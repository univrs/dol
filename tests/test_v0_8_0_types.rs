//! DOL type syntax: the Rust-style names, and the 0.8 spellings 0.9 removed.

use metadol::parser::Parser;

#[test]
fn test_new_lowercase_type_syntax() {
    let input = r#"
gen TestTypes {
    docs { Test new v0.8.0 lowercase type syntax }

    fun test_types(
        a: i8,
        b: i16,
        c: i32,
        d: i64,
        e: i128,
        f: u8,
        g: u16,
        h: u32,
        i: u64,
        j: u128,
        k: f32,
        l: f64,
        m: bool,
        n: string
    ) -> i32 {
        return 42;
    }
}
"#;

    let mut parser = Parser::new(input);
    let result = parser.parse();

    assert!(
        result.is_ok(),
        "Failed to parse new type syntax: {:?}",
        result
    );
}

#[test]
fn test_unit_type() {
    let input = r#"
gen UnitType {
    docs { Test unit type () }

    fun no_return() -> () {
        let x = 42;
    }
}
"#;

    let mut parser = Parser::new(input);
    let result = parser.parse();

    assert!(result.is_ok(), "Failed to parse unit type: {:?}", result);
}

#[test]
fn test_vec_type() {
    let input = r#"
gen VecTest {
    docs { Test Vec<T> generic type }

    fun process(items: Vec<i32>) -> Vec<string> {
        return Vec::new();
    }
}
"#;

    let mut parser = Parser::new(input);
    let result = parser.parse();

    assert!(result.is_ok(), "Failed to parse Vec<T>: {:?}", result);
}

#[test]
fn test_option_type() {
    let input = r#"
gen OptionTest {
    docs { Test Option<T> generic type }

    fun maybe(value: Option<i32>) -> Option<string> {
        return Option::None;
    }
}
"#;

    let mut parser = Parser::new(input);
    let result = parser.parse();

    assert!(result.is_ok(), "Failed to parse Option<T>: {:?}", result);
}

/// Each 0.8 spelling, with the 0.9 spelling the error must name.
const RENAMED: [(&str, &str, &str); 17] = [
    ("gene G {\n    n: i64\n}\n", "gene", "gen"),
    (
        "constraint c {\n    holds { true }\n}\n",
        "constraint",
        "rule",
    ),
    (
        "evolves e @ 0.0.2 > 0.0.1 {\n    adds n: i64\n}\n",
        "evolves",
        "evo",
    ),
    (
        "gen G {\n    n: i64\n}\n\nexegesis {\n    A gen.\n}\n",
        "exegesis",
        "docs",
    ),
    ("gen G {\n    n: Int8\n}\n", "Int8", "i8"),
    ("gen G {\n    n: Int16\n}\n", "Int16", "i16"),
    ("gen G {\n    n: Int32\n}\n", "Int32", "i32"),
    ("gen G {\n    n: Int64\n}\n", "Int64", "i64"),
    ("gen G {\n    n: UInt8\n}\n", "UInt8", "u8"),
    ("gen G {\n    n: UInt16\n}\n", "UInt16", "u16"),
    ("gen G {\n    n: UInt32\n}\n", "UInt32", "u32"),
    ("gen G {\n    n: UInt64\n}\n", "UInt64", "u64"),
    ("gen G {\n    n: Float32\n}\n", "Float32", "f32"),
    ("gen G {\n    n: Float64\n}\n", "Float64", "f64"),
    ("gen G {\n    n: Bool\n}\n", "Bool", "bool"),
    ("gen G {\n    n: String\n}\n", "String", "string"),
    ("gen G {\n    n: List<i64>\n    o: i64\n}\n", "List", "Vec"),
];

/// Negative oracle: no 0.8 spelling parses in 0.9, and each error names
/// the replacement.
#[test]
fn test_08_spellings_are_errors_naming_the_09_spelling() {
    for (src, old, new) in RENAMED {
        let err = Parser::new(src)
            .parse_file()
            .expect_err(&format!("`{old}` must not parse in 0.9"))
            .to_string();
        assert!(
            err.contains(&format!("DOL 0.9 removed `{old}`: write `{new}`")),
            "{old}: {err}"
        );
    }
    for (src, old) in [
        ("fun f() -> Void {\n}\n", "Void"),
        ("gen G {\n    n: Optional<i64>\n}\n", "Optional"),
    ] {
        let err = Parser::new(src).parse_file().expect_err(old).to_string();
        assert!(err.contains(&format!("DOL 0.9 removed `{old}`")), "{err}");
    }
}

/// The legacy parser (used by `dol-migrate 0.8-to-0.9`) still reads them.
#[test]
fn test_legacy_parser_reads_the_08_spellings() {
    for (src, old, _) in RENAMED {
        let mut p = Parser::legacy(src);
        assert!(p.parse_file().is_ok(), "{old}");
        assert_eq!(p.migrations().len(), 1, "{old}");
    }
}

/// A law's `exegesis { }` clause is gone; its sentence belongs in the
/// trait's docs. A `docs` block after a law is the trait's.
#[test]
fn test_law_docs_clause_removed() {
    let err = Parser::new(
        "trait t {\n    law l {\n        true\n    } exegesis {\n        Why.\n    }\n}\n",
    )
    .parse_file()
    .expect_err("law exegesis clause")
    .to_string();
    assert!(
        err.contains("put the sentence in the trait's docs block"),
        "{err}"
    );

    let file = Parser::new(
        "trait t {\n    law l {\n        true\n    }\n    docs {\n        The trait.\n    }\n}\n",
    )
    .parse_file()
    .unwrap();
    let metadol::ast::Declaration::Trait(t) = &file.declarations[0] else {
        panic!("not a trait")
    };
    assert_eq!(t.exegesis, "The trait.");
    assert_eq!(t.laws.len(), 1);
}
