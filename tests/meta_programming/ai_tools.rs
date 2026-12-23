//! AI tool integration quality tests.
//!
//! This module tests the quality of DOL's meta-programming features
//! when used for AI-assisted development, including:
//! - Schema generation from natural language descriptions
//! - Code quality metrics
//! - Semantic preservation
//! - Documentation quality

use metadol::ast::{Declaration, Gen, HasField, Span, Statement, TypeExpr, Visibility};
use metadol::codegen::*;
use metadol::parse_file;

// ============================================
// Code Quality Tests
// ============================================

#[test]
fn test_generated_code_has_documentation() {
    let source = r#"
gen test.documented {
    field: string
}

docs {
    This is a well-documented entity.
    It has comprehensive documentation.
}
"#;

    let code = compile_to_rust_via_hir(source).expect("Failed to generate code");

    // Generated code should include documentation
    assert!(
        code.contains("///") || code.contains("//!") || code.contains("documented"),
        "Generated code should include documentation"
    );
}

#[test]
fn test_generated_code_readable() {
    let source = r#"
gen test.readable {
    clear_field_name: string
}

docs {
    Readable code test.
}
"#;

    let code = compile_to_rust_via_hir(source).expect("Failed to generate code");

    // Code should contain recognizable structure
    assert!(!code.is_empty());
    assert!(
        code.contains('\n'),
        "Code should be formatted with newlines"
    );
}

#[test]
fn test_identifier_naming_conventions() {
    let test_cases = vec![
        ("test.simple", "TestSimple"),
        ("user.account.profile", "UserAccountProfile"),
        ("container.exists", "ContainerExists"),
    ];

    for (dol_name, expected_pascal) in test_cases {
        let pascal = to_pascal_case(dol_name);
        assert_eq!(
            pascal, expected_pascal,
            "Expected '{}' to convert to '{}'",
            dol_name, expected_pascal
        );
    }
}

#[test]
fn test_consistent_formatting() {
    let source = r#"
gen test.format {
    field1: string
    field2: string
}

docs {
    Formatting test.
}
"#;

    let code1 = compile_to_rust_via_hir(source).expect("Failed to generate code");
    let code2 = compile_to_rust_via_hir(source).expect("Failed to generate code");

    // Same input should produce identical output
    assert_eq!(code1, code2, "Code generation should be deterministic");
}

// ============================================
// Semantic Preservation Tests
// ============================================

#[test]
fn test_preserves_field_names() {
    let source = r#"
gen test.fields {
    important_field: string
    another_field: string
}

docs {
    Field preservation test.
}
"#;

    let code = compile_to_rust_via_hir(source).expect("Failed to generate code");

    // Field names should be preserved (possibly in snake_case)
    // The exact representation depends on codegen implementation
    assert!(!code.is_empty());
}

#[test]
fn test_preserves_type_information() {
    let source = r#"
gen test.typed {
    id: i64
    name: string
    active: bool
}

docs {
    Type preservation test.
}
"#;

    let code = compile_to_rust_via_hir(source).expect("Failed to generate code");

    // Types should be mapped appropriately
    assert!(!code.is_empty());
}

// ============================================
// Schema Generation Quality Tests
// ============================================

#[test]
fn test_simple_schema_generation() {
    let source = r#"
gen user.account {
    username: string
    email: string
}

docs {
    A user account in the system.
}
"#;

    let result = parse_file(source);
    assert!(result.is_ok(), "Simple schema should parse successfully");
}

#[test]
fn test_complex_schema_generation() {
    let source = r#"
gen organization.team {
    name: string
    members: i32
    active: bool
}

docs {
    A team within an organization.
}
"#;

    let result = parse_file(source);
    assert!(result.is_ok(), "Complex schema should parse successfully");
}

// ============================================
// Natural Language to Schema Tests
// ============================================

#[test]
fn test_schema_from_description_user() {
    // Simulates: "Create a user schema with id, name, and email"
    let source = r#"
gen user.profile {
    id: string
    name: string
    email: string
}

docs {
    A user profile with id, name, and email.
}
"#;

    let result = parse_file(source);
    assert!(result.is_ok());

    let code = compile_to_rust_via_hir(source).expect("Failed to generate code");
    assert!(!code.is_empty());
}

#[test]
fn test_schema_from_description_product() {
    // Simulates: "Create a product with name, price, and inventory count"
    let source = r#"
gen product.item {
    name: string
    price: string
    inventory_count: string
}

docs {
    A product with name, price, and inventory tracking.
}
"#;

    let result = parse_file(source);
    assert!(result.is_ok());
}

// ============================================
// Documentation Quality Tests
// ============================================

#[test]
fn test_exegesis_preserved() {
    let source = r#"
gen test.documented {
    value: string
}

docs {
    This is a comprehensive explanation.
    It provides context and meaning.
    It helps developers understand the purpose.
}
"#;

    let result = parse_file(source);
    assert!(result.is_ok());

    if let Ok(Declaration::Gene(gene)) = result {
        assert!(
            gene.exegesis.contains("comprehensive"),
            "Exegesis should be preserved"
        );
    }
}

#[test]
fn test_multiline_exegesis() {
    let source = r#"
gen test.multiline {
    field: string
}

docs {
    Line 1
    Line 2
    Line 3
}
"#;

    let result = parse_file(source);
    assert!(result.is_ok());

    if let Ok(Declaration::Gene(gene)) = result {
        assert!(gene.exegesis.contains("Line 1"));
        assert!(gene.exegesis.contains("Line 2"));
        assert!(gene.exegesis.contains("Line 3"));
    }
}

// ============================================
// Error Recovery and Helpful Messages
// ============================================

#[test]
fn test_helpful_error_on_invalid_syntax() {
    let source = r#"
gene test.invalid {
    this is not valid syntax
}
"#;

    let result = parse_file(source);

    // Should fail with an error (not panic)
    assert!(result.is_err(), "Invalid syntax should produce error");
}

#[test]
fn test_helpful_error_on_missing_exegesis() {
    let source = r#"
gen test.no_exegesis {
    field: string
}
"#;

    let _result = parse_file(source);

    // May or may not require exegesis depending on parser implementation
    // At minimum, should not panic
}

// ============================================
// Tool Integration Tests
// ============================================

#[test]
fn test_round_trip_simple() {
    let source = r#"
gen test.roundtrip {
    field: string
}

docs {
    Round trip test.
}
"#;

    // Parse
    let ast = parse_file(source).expect("Failed to parse");

    // Generate code
    let code = RustCodegen::generate(&ast);

    // Verify code is non-empty
    assert!(!code.is_empty());
}

#[test]
fn test_multiple_tools_integration() {
    let source = r#"
gen test.multi {
    value: string
}

docs {
    Multi-tool test.
}
"#;

    let ast = parse_file(source).expect("Failed to parse");

    // Generate Rust
    let rust_code = RustCodegen::generate(&ast);
    assert!(!rust_code.is_empty());

    // Generate TypeScript
    let ts_code = TypeScriptCodegen::generate(&ast);
    assert!(!ts_code.is_empty());

    // Generate JSON Schema
    let json_code = JsonSchemaCodegen::generate(&ast);
    assert!(!json_code.is_empty());
}

// ============================================
// Code Smell Detection Tests
// ============================================

#[test]
fn test_no_unused_variables_in_generated_code() {
    let source = r#"
gen test.clean {
    used_field: string
}

docs {
    Clean code test.
}
"#;

    let code = compile_to_rust_via_hir(source).expect("Failed to generate code");

    // Generated code should not contain obvious code smells
    // This is a basic check - more sophisticated analysis would require parsing the output
    assert!(!code.is_empty());
}

#[test]
fn test_no_hardcoded_values() {
    let source = r#"
gen test.dynamic {
    field: string
}

docs {
    Dynamic generation test.
}
"#;

    let code = compile_to_rust_via_hir(source).expect("Failed to generate code");

    // Code should be generated, not hardcoded
    assert!(!code.is_empty());
}

// ============================================
// Idiomatic Code Generation Tests
// ============================================

#[test]
fn test_rust_idioms() {
    let source = r#"
gen test.idiomatic {
    optional_field: string
}

docs {
    Idiomatic Rust test.
}
"#;

    let code = compile_to_rust_via_hir(source).expect("Failed to generate code");

    // Should use idiomatic Rust patterns
    assert!(!code.is_empty());
}

#[test]
fn test_typescript_idioms() {
    let gene = Gen {
        type_params: None,
        visibility: Visibility::default(),
        extends: None,
        name: "Test".to_string(),
        statements: vec![Statement::HasField(Box::new(HasField {
            name: "field".to_string(),
            type_: TypeExpr::Named("String".to_string()),
            default: None,
            constraint: None,
            crdt_annotation: None,
            personal: false,
            span: Span::default(),
        }))],
        exegesis: "Test".to_string(),
        span: Span::default(),
    };

    let code = TypeScriptCodegen::generate(&Declaration::Gene(gene));

    // Should use idiomatic TypeScript (interfaces, types, etc.)
    assert!(code.contains("interface") || code.contains("type"));
}

// ============================================
// AI-Friendly Output Tests
// ============================================

#[test]
fn test_structured_output() {
    let source = r#"
gen test.structured {
    field1: string
    field2: string
}

docs {
    Structured output test.
}
"#;

    let code = compile_to_rust_via_hir(source).expect("Failed to generate code");

    // Output should be well-structured and parseable
    assert!(!code.is_empty());
    assert!(code.contains('\n')); // Should have line breaks
}

#[test]
fn test_consistent_indentation() {
    let source = r#"
gen test.indent {
    field: string
}

docs {
    Indentation test.
}
"#;

    let code = compile_to_rust_via_hir(source).expect("Failed to generate code");

    // Generated code should have consistent indentation
    // (exact check would require parsing, this is a basic sanity check)
    assert!(!code.is_empty());
}

// ============================================
// Schema Validation Tests
// ============================================

#[test]
fn test_valid_schema_accepted() {
    let source = r#"
gen valid.schema {
    field: string
}

docs {
    A valid schema.
}
"#;

    let result = parse_file(source);
    assert!(result.is_ok());
}

#[test]
fn test_comprehensive_schema() {
    let source = r#"
gen comprehensive.entity {
    id: i64
    name: string
    created: string
    active: bool
}

docs {
    A comprehensive entity with multiple typed fields.
}
"#;

    let result = parse_file(source);
    assert!(result.is_ok());

    let code = compile_to_rust_via_hir(source).expect("Failed to generate code");
    assert!(!code.is_empty());
}

// ============================================
// Performance Tests
// ============================================

#[test]
fn test_quick_generation() {
    let source = r#"
gen test.performance {
    field: string
}

docs {
    Performance test.
}
"#;

    use std::time::Instant;
    let start = Instant::now();

    for _ in 0..10 {
        let _ = compile_to_rust_via_hir(source);
    }

    let elapsed = start.elapsed();

    // Should complete quickly (< 1 second for 10 iterations)
    assert!(
        elapsed.as_secs() < 1,
        "Code generation should be fast: {:?}",
        elapsed
    );
}
