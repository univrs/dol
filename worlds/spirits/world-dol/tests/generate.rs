//! `world.dol` → Rust: accepted forms, and the errors a malformed file gives.

use world_dol::{Value, World};

const GOOD: &str = r#"
module spirit.test @ 0.1.0

gen Moonish {
  has dist: i64
  has tags: Vec<(i32, i32)>
}

docs {
  A record shape.
}

gen test.table {
  has walk: i32 = 6554
  has run: i32 = 4 * walk + 2 - 2
  has neg: i64 = -2400
  has ratio: f32 = -0.4
  has whole: f64 = 12
  has name: string = "x"
  has on: bool = true
  has rgb: (u8, u8, u8) = (244, 215, 124)
  has list: Vec<string> = ["a", "b"]
  has rows: Vec<Moonish> = [Moonish { tags: [(1, 2)], dist: 5 }, Moonish { dist: 6, tags: [] }]
}

docs {
  A table.
}

rule test.law {
  walk never changes
}

docs {
  Descriptive only.
}
"#;

#[test]
fn values_and_generated_rust() {
    let w = World::parse_for(GOOD, "0.1.0").unwrap();
    assert_eq!(w.name, "spirit.test");
    assert_eq!(w.int("table", "run"), 4 * 6554); // `+ (2 - 2)` either way
    assert_eq!(w.int("table", "neg"), -2400);
    assert_eq!(w.value("table", "ratio"), Some(&Value::Float(-0.4)));
    let rust = w.rust();
    for line in [
        "pub const NAME: &str = \"spirit.test\";",
        "pub const VERSION: &str = \"0.1.0\";",
        "pub mod table {",
        "    pub const RUN: i32 = 26216;",
        "    pub const NEG: i64 = -2400;",
        "    pub const RATIO: f32 = -0.4;",
        "    pub const WHOLE: f64 = 12.0;",
        "    pub const ON: bool = true;",
        "    pub const RGB: (u8, u8, u8) = (244, 215, 124);",
        "    pub const LIST: [&str; 2] = [\"a\", \"b\"];",
        // Shape fields in shape order; nested lists are slices.
        "    pub const ROWS: [Moonish; 2] = [Moonish { dist: 5, tags: &[(1, 2)] }, \
         Moonish { dist: 6, tags: &[] }];",
    ] {
        assert!(rust.contains(line), "missing `{line}` in:\n{rust}");
    }
    assert!(rust.contains("#[doc = \"A table.\"]"));
}

/// Replace `from` (which must occur once) in GOOD and parse.
fn broken(from: &str, to: &str) -> String {
    assert_eq!(GOOD.matches(from).count(), 1, "{from}");
    World::parse_for(&GOOD.replace(from, to), "0.1.0")
        .expect_err("must not parse")
        .to_string()
}

#[track_caller]
fn assert_err(got: String, want: &str) {
    assert!(got.contains(want), "error `{got}` should contain `{want}`");
    assert!(got.starts_with("world.dol:"), "{got}");
}

#[test]
fn malformed_world_dol_errors_name_the_position_and_problem() {
    // Syntax.
    assert_err(
        broken("has walk: i32 = 6554", "has walk i32 = 6554"),
        "world.dol:",
    );
    // Header.
    assert_err(
        World::parse(&GOOD.replace("module spirit.test @ 0.1.0", ""))
            .unwrap_err()
            .to_string(),
        "missing `module <world.name> @ X.Y.Z` header",
    );
    assert_err(
        World::parse_for(GOOD, "0.2.0").unwrap_err().to_string(),
        "module version 0.1.0 does not match the crate version 0.2.0",
    );
    // Types and values.
    assert_err(
        broken("has walk: i32 = 6554", "has walk: i32 = \"fast\""),
        "world.dol:14:3: test.table.walk: expected an integer, found string \"fast\"",
    );
    assert_err(
        broken("(244, 215, 124)", "(244, 215, 300)"),
        "test.table.rgb: 300 does not fit in u8",
    );
    assert_err(
        broken("(244, 215, 124)", "(244, 215)"),
        "test.table.rgb: expected a 3-tuple, found a 2-tuple",
    );
    assert_err(
        broken("4 * walk + 2 - 2", "4 * jog"),
        "test.table.run: `jog` is not an earlier integer field of this gen",
    );
    assert_err(
        broken("has on: bool = true", "has on: Color = true"),
        "test.table.on: unsupported type `Color`",
    );
    // dol 0.8.3 parses `a - b + c` as `a - (b + c)`: refused, not guessed.
    assert_err(
        broken("4 * walk + 2 - 2", "4 * walk - 2 + 2"),
        "test.table.run: `a - b + c` and `a - b - c` are ambiguous",
    );
    // Shapes.
    assert_err(
        broken(
            "Moonish { dist: 6, tags: [] }",
            "Moonish { dist: 6, tags: [], x: 1 }",
        ),
        "test.table.rows: gen Moonish has no field `x`",
    );
    assert_err(
        broken("Moonish { dist: 6, tags: [] }", "Moonish { dist: 6 }"),
        "`Moonish { ... }` needs field `tags` exactly once",
    );
    // A table field without a value.
    assert_err(
        broken("has name: string = \"x\"", "has name: string"),
        "gen test.table: field `name` has no value",
    );
    // Unsupported declarations.
    assert_err(
        broken("rule test.law {", "const LIMIT: i32 = 3\n\nrule test.law {"),
        "top-level `const LIMIT` is not supported",
    );
    assert_err(
        broken(
            "rule test.law {",
            "fun speed() -> i32 {\n  return 1\n}\n\nrule test.law {",
        ),
        "`fun speed` is not supported in world.dol",
    );
}
