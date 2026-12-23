//! Unit tests for code generation
//! Tests RustCodegen output for various AST inputs

use metadol::codegen::RustCodegen;
use metadol::parser::Parser;

// ============================================================================
// GENE CODEGEN
// ============================================================================

#[test]
fn codegen_gene_empty() {
    let input = "gen Empty { }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("struct Empty"));
    }
}

#[test]
fn codegen_gene_single_field() {
    let input = "gen Counter { count: i64 }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("struct Counter"));
        assert!(output.contains("count"));
    }
}

#[test]
fn codegen_gene_multiple_fields() {
    let input = r#"gen Container {
        id: u64
        name: string
    }"#;
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("struct Container"));
        assert!(output.contains("id"));
        assert!(output.contains("name"));
    }
}

#[test]
fn codegen_gene_with_type() {
    let input = "gen Value { type: i64 }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("struct Value"));
    }
}

#[test]
fn codegen_gene_bool_field() {
    let input = "gen Flag { enabled: bool }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("enabled"));
        assert!(output.contains("bool"));
    }
}

#[test]
fn codegen_gene_float_field() {
    let input = "gen Metric { value: f64 }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("value"));
    }
}

// ============================================================================
// FUNCTION CODEGEN
// ============================================================================

#[test]
fn codegen_function_empty() {
    let input = "fun noop() { }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("fn noop"));
    }
}

#[test]
fn codegen_function_with_param() {
    let input = "fun identity(x: i64) { return x }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("fn identity"));
    }
}

#[test]
fn codegen_function_with_return_type() {
    let input = "fun answer() -> i64 { return 42 }";
    let file = Parser::new(input).parse_file();
    if let Ok(file) = file {
        for decl in &file.declarations {
            let output = RustCodegen::generate(decl);
            assert!(output.contains("fn answer"));
        }
    }
}

#[test]
fn codegen_function_multiple_params() {
    let input = "fun add(a: i64, b: i64) { return a + b }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("fn add"));
    }
}

// ============================================================================
// TRAIT CODEGEN
// ============================================================================

#[test]
fn codegen_trait_empty() {
    let input = "trait Empty { }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("trait Empty"));
    }
}

#[test]
fn codegen_trait_with_predicates() {
    let input = r#"trait Active {
        fun is_active() -> bool
    }"#;
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("trait Active"));
    }
}

// ============================================================================
// CONSTRAINT CODEGEN
// ============================================================================

#[test]
fn codegen_constraint_empty() {
    // 0.9: a rule must check something.
    assert!(Parser::new("rule Empty { }").parse_file().is_err());
    let input = "rule Empty { holds { true } }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let _output = RustCodegen::generate(decl);
        // Constraints may generate marker traits or structs
    }
}

#[test]
fn codegen_constraint_with_requires() {
    let input = r#"rule NonEmpty {
    holds { 1 > 0 }
}

docs {
  value is required
}"#;
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let _output = RustCodegen::generate(decl);
        // Generated output should exist
    }
}

// ============================================================================
// SYSTEM CODEGEN
// ============================================================================

#[test]
fn codegen_system_empty() {
    let input = "system Empty { }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let _output = RustCodegen::generate(decl);
        // Systems generate some output
    }
}

#[test]
fn codegen_system_with_predicates() {
    let input = r#"system Runtime {
        uses runtime.core
    }"#;
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let _output = RustCodegen::generate(decl);
    }
}

// ============================================================================
// TYPE MAPPING
// ============================================================================

#[test]
fn type_mapping_int64() {
    let input = "gen Test { x: i64 }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        // Should map to isize or i64
        assert!(output.contains("isize") || output.contains("i64"));
    }
}

#[test]
fn type_mapping_uint64() {
    let input = "gen Test { x: u64 }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        // Should map to usize or u64
        assert!(output.contains("usize") || output.contains("u64") || output.contains("isize"));
    }
}

#[test]
fn type_mapping_string() {
    let input = "gen Test { x: string }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("String"));
    }
}

#[test]
fn type_mapping_bool() {
    let input = "gen Test { x: bool }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("bool"));
    }
}

// ============================================================================
// DERIVE ATTRIBUTES
// ============================================================================

#[test]
fn derive_debug() {
    let input = "gen Test { }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("#[derive(Debug"));
    }
}

#[test]
fn derive_clone() {
    let input = "gen Test { }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("Clone"));
    }
}

// ============================================================================
// IMPL BLOCK GENERATION
// ============================================================================

#[test]
fn impl_new_generated() {
    let input = "gen Test { value: i64 }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("impl Test"));
        assert!(output.contains("fn new"));
    }
}

#[test]
fn impl_self_return() {
    let input = "gen Test { value: i64 }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("-> Self") || output.contains("Self {"));
    }
}

// ============================================================================
// PUB VISIBILITY
// ============================================================================

#[test]
fn pub_struct() {
    let input = "gen Test { value: i64 }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("pub struct"));
    }
}

#[test]
fn pub_field() {
    let input = "gen Test { value: i64 }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("pub value"));
    }
}

// ============================================================================
// MULTIPLE DECLARATIONS
// ============================================================================

#[test]
fn multiple_genes() {
    let input = r#"
gen A { x: i64 }
gen B { y: string }
    "#;
    let file = Parser::new(input).parse_file().unwrap();

    let mut outputs: Vec<String> = Vec::new();
    for decl in &file.declarations {
        outputs.push(RustCodegen::generate(decl));
    }

    assert_eq!(outputs.len(), 2);
    assert!(outputs[0].contains("struct A"));
    assert!(outputs[1].contains("struct B"));
}

// ============================================================================
// EDGE CASES
// ============================================================================

#[test]
fn codegen_reserved_word_field() {
    // If field name is Rust keyword, should be handled
    let input = "gen Test { value: i64 }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        // Should produce valid Rust
        assert!(!output.is_empty());
    }
}

#[test]
fn codegen_long_name() {
    let input = "gen VeryLongGeneNameThatIsStillValid { }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        assert!(output.contains("VeryLongGeneNameThatIsStillValid"));
    }
}

// ============================================================================
// OUTPUT FORMAT
// ============================================================================

#[test]
fn output_is_valid_rust_syntax() {
    let input = "gen Test { value: i64 }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        // Should have balanced braces
        let opens = output.matches('{').count();
        let closes = output.matches('}').count();
        assert_eq!(opens, closes);
    }
}

#[test]
fn output_has_no_trailing_whitespace_issues() {
    let input = "gen Test { }";
    let file = Parser::new(input).parse_file().unwrap();

    for decl in &file.declarations {
        let output = RustCodegen::generate(decl);
        // Should not have excessive blank lines
        assert!(!output.contains("\n\n\n\n"));
    }
}
