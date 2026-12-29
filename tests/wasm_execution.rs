//! WASM execution and runtime tests.
//!
//! These tests verify WASM module validation and execution using the
//! Wasmtime runtime. All tests are feature-gated with `#[cfg(feature = "wasm")]`.
//!
//! Tests are organized by:
//! 1. WASM module validation (magic number, version)
//! 2. WASM runtime initialization
//! 3. WASM execution (when wasmtime is available)
//! 4. WASM error handling

#![cfg(feature = "wasm")]

use metadol::parse_dol_file;
use metadol::parse_file;
use metadol::wasm::{WasmCompiler, WasmError, WasmRuntime};

// ============================================
// 1. WASM Module Validation Tests
// ============================================

#[test]
fn test_wasm_magic_number() {
    // Valid WASM binary must start with magic number: 0x00 0x61 0x73 0x6D (\0asm)
    let valid_wasm = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];

    // The magic number should be "\0asm"
    assert_eq!(&valid_wasm[0..4], b"\0asm");
}

#[test]
fn test_wasm_version() {
    // Valid WASM binary version is 1 (0x01 0x00 0x00 0x00 in little-endian)
    let valid_wasm = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];

    // Bytes 4-7 should encode version 1
    let version = u32::from_le_bytes([valid_wasm[4], valid_wasm[5], valid_wasm[6], valid_wasm[7]]);
    assert_eq!(version, 1);
}

#[test]
fn test_wasm_invalid_magic_number() {
    // Invalid WASM binary with wrong magic number
    let invalid_wasm = vec![0xFF, 0xFF, 0xFF, 0xFF, 0x01, 0x00, 0x00, 0x00];

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let result = runtime.load(&invalid_wasm);

    // Should fail with invalid magic number
    assert!(result.is_err());
}

#[test]
fn test_wasm_invalid_version() {
    // Invalid WASM binary with wrong version
    let invalid_wasm = vec![0x00, 0x61, 0x73, 0x6D, 0xFF, 0xFF, 0xFF, 0xFF];

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let result = runtime.load(&invalid_wasm);

    // Should fail with invalid version
    assert!(result.is_err());
}

#[test]
fn test_wasm_truncated_module() {
    // Truncated WASM binary (only magic number, no version)
    let truncated_wasm = vec![0x00, 0x61, 0x73, 0x6D];

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let result = runtime.load(&truncated_wasm);

    // Should fail with truncated module
    assert!(result.is_err());
}

#[test]
fn test_wasm_empty_module() {
    // Empty WASM binary
    let empty_wasm = vec![];

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let result = runtime.load(&empty_wasm);

    // Should fail with empty module
    assert!(result.is_err());
}

// ============================================
// 2. WASM Runtime Initialization Tests
// ============================================

#[test]
fn test_wasm_runtime_new() {
    let result = WasmRuntime::new();
    assert!(
        result.is_ok(),
        "Failed to create WASM runtime: {:?}",
        result.err()
    );
}

#[test]
fn test_wasm_runtime_multiple_instances() {
    // Should be able to create multiple runtime instances
    let runtime1 = WasmRuntime::new();
    let runtime2 = WasmRuntime::new();

    assert!(runtime1.is_ok());
    assert!(runtime2.is_ok());
}

// ============================================
// 3. WASM Execution Tests
// ============================================

#[test]
fn test_wasm_load_minimal_module() {
    // Minimal valid WASM module with just magic number and version
    let minimal_wasm = vec![
        0x00, 0x61, 0x73, 0x6D, // Magic number: \0asm
        0x01, 0x00, 0x00, 0x00, // Version: 1
    ];

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let result = runtime.load(&minimal_wasm);

    // Loading minimal module should succeed
    assert!(
        result.is_ok(),
        "Failed to load minimal WASM module: {:?}",
        result.err()
    );
}

#[test]
fn test_wasm_module_with_function() {
    // WASM module with a simple function that returns 42
    let wasm_with_func = vec![
        0x00, 0x61, 0x73, 0x6D, // Magic number
        0x01, 0x00, 0x00, 0x00, // Version
        0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7F, // Type section: () -> i32
        0x03, 0x02, 0x01, 0x00, // Function section: 1 function with type 0
        0x07, 0x09, 0x01, 0x05, 0x67, 0x65, 0x74, 0x34, 0x32, 0x00,
        0x00, // Export section: "get42"
        0x0A, 0x06, 0x01, 0x04, 0x00, 0x41, 0x2A, 0x0B, // Code section: return 42
    ];

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let result = runtime.load(&wasm_with_func);

    assert!(
        result.is_ok(),
        "Failed to load WASM module with function: {:?}",
        result.err()
    );

    let mut module = result.unwrap();

    // Try to call the exported function
    let call_result = module.call("get42", &[]);

    assert!(
        call_result.is_ok(),
        "Failed to call WASM function: {:?}",
        call_result.err()
    );
}

#[test]
fn test_wasm_call_nonexistent_function() {
    // Minimal WASM module without any exported functions
    let minimal_wasm = vec![
        0x00, 0x61, 0x73, 0x6D, // Magic number
        0x01, 0x00, 0x00, 0x00, // Version
    ];

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut module = runtime.load(&minimal_wasm).expect("Failed to load module");

    // Try to call a function that doesn't exist
    let result = module.call("nonexistent", &[]);

    assert!(result.is_err(), "Should fail to call nonexistent function");
}

// ============================================
// 4. WASM Compiler Integration Tests
// ============================================

#[test]
fn test_wasm_compiler_error_message() {
    let source = r#"
gen Counter {
    value: i64
}
docs { A counter. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let result = compiler.compile(&module);

    // Should return error when compiling genes (only functions are supported)
    assert!(result.is_err());

    let err = result.unwrap_err();
    // The error message changed - now it's about requiring functions
    assert!(
        err.message.contains("No functions found") || err.message.contains("not fully implemented"),
        "Expected function-related error, got: {}",
        err.message
    );
}

#[test]
fn test_wasm_compiler_with_optimization() {
    let source = r#"
fun add(a: i32, b: i32) -> i32 {
    return a + b
}
docs { Adds two integers. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new().with_optimization(true);
    let result = compiler.compile(&module);

    // Compilation should succeed now that Int32 is supported
    assert!(result.is_ok(), "Compilation failed: {:?}", result.err());

    // Verify the output is valid WASM
    let wasm_bytes = result.unwrap();
    assert!(wasm_bytes.len() >= 8, "WASM output too short");
    assert_eq!(&wasm_bytes[0..4], b"\0asm", "Invalid WASM magic number");
}

#[test]
fn test_wasm_compiler_default() {
    let _compiler = WasmCompiler::default();

    // Default compiler should be created successfully
}

// ============================================
// 5. Error Type Tests
// ============================================

#[test]
fn test_wasm_error_new() {
    let error = WasmError::new("Test error");
    assert_eq!(error.message, "Test error");
}

#[test]
fn test_wasm_error_display() {
    let error = WasmError::new("Test error");
    let display = format!("{}", error);

    assert!(display.contains("WASM error"));
    assert!(display.contains("Test error"));
}

#[test]
fn test_wasm_error_from_io() {
    use std::io;

    let io_error = io::Error::new(io::ErrorKind::NotFound, "File not found");
    let wasm_error: WasmError = io_error.into();

    assert!(wasm_error.message.contains("I/O error"));
    assert!(wasm_error.message.contains("File not found"));
}

// ============================================
// 6. Future: Full Pipeline Tests
// ============================================

// These tests are placeholders for when the full compilation pipeline is implemented

#[test]
fn test_compile_and_execute_simple_function() {
    let source = r#"
fun add(a: i64, b: i64) -> i64 {
    return a + b
}
docs { Adds two integers. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    // Compile to WASM
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    // Load into runtime
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Call the function
    let result = wasm_module
        .call("add", &[5i64.into(), 3i64.into()])
        .expect("Call failed");

    // Verify result - WASM returns i64
    assert_eq!(result.first().and_then(|v| v.i64()), Some(8));
}

#[test]
fn test_compile_and_execute_left_assoc_arithmetic() {
    // Additive and multiplicative operators associate to the left:
    // `10 - 1 - 1` is `(10 - 1) - 1` = 8, not `10 - (1 - 1)` = 10.
    let source = r#"
fun sub_chain() -> i64 {
    return 10 - 1 - 1
}
fun sub_add(a: i64, b: i64, c: i64) -> i64 {
    return a - b + c
}
fun div_mul(a: i64, b: i64, c: i64) -> i64 {
    return a / b * c
}
fun div_chain(a: i64, b: i64, c: i64) -> i64 {
    return a / b / c
}
docs { Left-associative arithmetic. }
"#;
    let runtime = WasmRuntime::new().expect("Failed to create runtime");

    // Single-declaration AST path.
    let module = parse_file(source).expect("Failed to parse");
    let wasm_bytes = WasmCompiler::new()
        .compile(&module)
        .expect("Compilation failed");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");
    let result = wasm_module.call("sub_chain", &[]).expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(8));

    // Whole-file path (free functions go through HIR emission).
    let file = parse_dol_file(source).expect("Failed to parse");
    let wasm_bytes = WasmCompiler::new()
        .compile_file(&file)
        .expect("Compilation failed");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let mut call = |name: &str, args: &[i64]| {
        let args: Vec<_> = args.iter().map(|&a| a.into()).collect();
        wasm_module
            .call(name, &args)
            .expect("Call failed")
            .first()
            .and_then(|v| v.i64())
    };

    assert_eq!(call("sub_chain", &[]), Some(8));
    assert_eq!(call("sub_add", &[10, 2, 3]), Some(11));
    assert_eq!(call("div_mul", &[12, 3, 2]), Some(8));
    assert_eq!(call("div_chain", &[100, 10, 2]), Some(5));
}

#[test]
fn test_compile_and_execute_gene_method_with_field_access() {
    let source = r#"
gen Counter {
    value: i64

    fun increment() -> i64 {
        return value + 1
    }
}
docs { A counter with increment method. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    // Compile to WASM
    let mut compiler = WasmCompiler::new().with_optimization(true);
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    // Load into runtime
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // The method now takes an implicit 'self' parameter (i32 pointer to Counter instance)
    // For this test, we pass 0 as the self pointer (memory address of a Counter)
    // The value at that address will be read (likely 0 from uninitialized memory)
    // So value + 1 should return 1
    let result = wasm_module
        .call("Counter.increment", &[0i32.into()])
        .expect("Call failed");

    // The result should be value (0) + 1 = 1
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));
}

#[test]
fn test_compile_and_execute_gene_method_simple() {
    // Test gene method that doesn't require field access
    let source = r#"
gen Math {
    fun add(a: i64, b: i64) -> i64 {
        return a + b
    }

    fun multiply(x: i64, y: i64) -> i64 {
        return x * y
    }
}
docs { Simple math operations. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    // Compile to WASM
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    // Load into runtime
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Call Math.add
    let result = wasm_module
        .call("Math.add", &[5i64.into(), 3i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(8));

    // Call Math.multiply
    let result = wasm_module
        .call("Math.multiply", &[6i64.into(), 7i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(42));
}

#[test]
fn test_compile_with_control_flow() {
    let source = r#"
fun max(a: i64, b: i64) -> i64 {
    if a > b {
        return a
    }
    return b
}
docs { Returns the maximum of two integers. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Test with a > b
    let result = wasm_module
        .call("max", &[10i64.into(), 5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(10));

    // Test with a < b
    let result = wasm_module
        .call("max", &[3i64.into(), 7i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(7));
}

#[test]
fn test_compile_with_pattern_matching() {
    let source = r#"
fun classify(x: i64) -> i64 {
    match x {
        0 => 100,
        1 => 200,
        _ => 300,
    }
}
docs { Classifies an integer. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Test each case
    let result = wasm_module
        .call("classify", &[0i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(100));

    let result = wasm_module
        .call("classify", &[1i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(200));

    let result = wasm_module
        .call("classify", &[42i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(300));
}

// ============================================
// 7. Performance and Stress Tests
// ============================================

#[test]
fn test_wasm_runtime_many_modules() {
    let minimal_wasm = vec![
        0x00, 0x61, 0x73, 0x6D, // Magic number
        0x01, 0x00, 0x00, 0x00, // Version
    ];

    let runtime = WasmRuntime::new().expect("Failed to create runtime");

    // Load the same module multiple times
    for _ in 0..10 {
        let result = runtime.load(&minimal_wasm);
        assert!(result.is_ok(), "Failed to load module");
    }
}

// ============================================
// 8. Loop and Variable Reassignment Tests
// ============================================

#[test]
fn test_compile_and_execute_while_loop_sum() {
    // Test while loop with variable reassignment: sum of 0+1+2+3+4 = 10
    let source = r#"
fun test_while_sum(n: i64) -> i64 {
    let total: i64 = 0
    let i: i64 = 0
    while i < n {
        total = total + i
        i = i + 1
    }
    return total
}
docs { Sums integers from 0 to n-1 using a while loop. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // test_while_sum(5) should return 0+1+2+3+4 = 10
    let result = wasm_module
        .call("test_while_sum", &[5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(10));

    // test_while_sum(1) should return 0
    let result = wasm_module
        .call("test_while_sum", &[1i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));

    // test_while_sum(0) should return 0 (never enters loop)
    let result = wasm_module
        .call("test_while_sum", &[0i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));
}

#[test]
fn test_compile_and_execute_for_loop_sum() {
    // Test for loop: sum of 0..n
    let source = r#"
fun test_for_sum(n: i64) -> i64 {
    let total: i64 = 0
    for i in 0..n {
        total = total + i
    }
    return total
}
docs { Sums integers from 0 to n-1 using a for loop. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // test_for_sum(5) should return 0+1+2+3+4 = 10
    let result = wasm_module
        .call("test_for_sum", &[5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(10));
}

#[test]
fn test_compile_and_execute_loop_with_break() {
    // Test infinite loop with break
    let source = r#"
fun test_loop_break(target: i64) -> i64 {
    let counter: i64 = 0
    loop {
        counter = counter + 1
        if counter >= target {
            break
        }
    }
    return counter
}
docs { Counts up until reaching target using loop with break. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // test_loop_break(5) should return 5
    let result = wasm_module
        .call("test_loop_break", &[5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(5));
}

#[test]
fn test_compile_and_execute_variable_reassignment() {
    // Test basic variable reassignment
    let source = r#"
fun test_reassign(x: i64) -> i64 {
    let a: i64 = x
    a = a + 10
    a = a * 2
    return a
}
docs { Tests variable reassignment. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // test_reassign(5) should return (5 + 10) * 2 = 30
    let result = wasm_module
        .call("test_reassign", &[5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(30));
}

#[test]
fn test_compile_and_execute_factorial() {
    // Test for loop computing factorial
    let source = r#"
fun factorial(n: i64) -> i64 {
    let result: i64 = 1
    for i in 1..n {
        result = result * i
    }
    return result
}
docs { Computes factorial of n-1 using for loop. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // factorial(5) = 1*2*3*4 = 24 (range is exclusive: 1..5 means 1,2,3,4)
    let result = wasm_module
        .call("factorial", &[5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(24));

    // factorial(1) = 1 (empty range)
    let result = wasm_module
        .call("factorial", &[1i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));
}

// ============================================
// 8. Gene Inheritance Tests
// ============================================

#[test]
fn test_compile_gene_inheritance_layout() {
    use metadol::Parser;

    // Parse a file with parent and child genes
    let source = r#"
module inheritance_test @ 0.1.0

gen Animal {
    age: i64

    fun get_age() -> i64 {
        return age
    }
}

gen Dog extends Animal {
    breed_id: i64

    fun bark_count() -> i64 {
        return age * 2
    }
}
"#;

    let mut parser = Parser::new(source);
    let dol_file = parser.parse_file().expect("Failed to parse");

    // Compile the file - should handle inheritance ordering
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler
        .compile_file(&dol_file)
        .expect("Compilation failed");

    // Verify WASM is valid
    assert!(wasm_bytes.len() > 8, "WASM should have content");
    assert_eq!(&wasm_bytes[0..4], b"\0asm", "Should have WASM magic");

    // Load and verify the module
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load WASM");

    // Test parent method - pass 0 as self pointer (memory starts at 0, initialized to 0)
    // age (at offset 0) will be 0, so get_age() returns 0
    let result = wasm_module
        .call("Animal.get_age", &[0i32.into()])
        .expect("Call Animal.get_age failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));
}

#[test]
fn test_compile_gene_inheritance_child_access_parent_field() {
    use metadol::Parser;

    let source = r#"
module inheritance_test @ 0.1.0

gen Animal {
    age: i64
}

gen Dog extends Animal {
    breed_id: i64

    fun bark_count() -> i64 {
        return age * 2
    }
}
"#;

    let mut parser = Parser::new(source);
    let dol_file = parser.parse_file().expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler
        .compile_file(&dol_file)
        .expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load WASM");

    // Dog layout: age at offset 0 (inherited), breed_id at offset 8
    // Memory starts at 0, so age = 0
    // bark_count() returns age * 2 = 0 * 2 = 0
    let result = wasm_module
        .call("Dog.bark_count", &[0i32.into()])
        .expect("Call Dog.bark_count failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));
}

#[test]
fn test_compile_gene_inheritance_reverse_order() {
    use metadol::Parser;

    // Child is declared BEFORE parent - should still work due to topological sort
    let source = r#"
module inheritance_test @ 0.1.0

gen Dog extends Animal {
    breed_id: i64

    fun get_breed() -> i64 {
        return breed_id
    }
}

gen Animal {
    age: i64

    fun get_age() -> i64 {
        return age
    }
}
"#;

    let mut parser = Parser::new(source);
    let dol_file = parser.parse_file().expect("Failed to parse");

    // This should still compile - the compiler should sort genes by dependency
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler
        .compile_file(&dol_file)
        .expect("Compilation failed with reverse order");

    // Verify module is loadable
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let _wasm_module = runtime.load(&wasm_bytes).expect("Failed to load WASM");
}

#[test]
#[ignore] // Remove this when performance testing is needed
fn test_wasm_compilation_performance() {
    use std::time::Instant;

    let source = r#"
gen LargeGene {
    field1: i64
    field2: i64
    field3: i64
    field4: i64
    field5: i64

    fun method1() -> i64 { return field1 }
    fun method2() -> i64 { return field2 }
    fun method3() -> i64 { return field3 }
    fun method4() -> i64 { return field4 }
    fun method5() -> i64 { return field5 }
}
docs { A large gen for performance testing. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new().with_optimization(true);

    let start = Instant::now();
    let _result = compiler.compile(&module);
    let duration = start.elapsed();

    // Compilation should complete in reasonable time (< 5 seconds)
    assert!(
        duration.as_secs() < 5,
        "Compilation took too long: {:?}",
        duration
    );
}

// ============================================
// 10. Enum Type Tests
// ============================================

#[test]
fn test_enum_variant_access() {
    // Test accessing enum variants which should compile to i32 constants
    // Note: Functions return the enum type (which maps to i32 in WASM)
    let source = r#"
fun get_node() -> AccountType {
    return AccountType.Node
}
docs { Function returning enum variant discriminant. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    // Create compiler and register the enum
    let mut compiler = WasmCompiler::new();
    compiler.register_enum(
        "AccountType",
        vec![
            "Node".to_string(),
            "RevivalPool".to_string(),
            "Treasury".to_string(),
        ],
    );

    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    // Load into runtime
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Test enum variant - should return discriminant index 0
    let result = wasm_module.call("get_node", &[]).expect("Call failed");
    assert_eq!(
        result.first().and_then(|v| v.i32()),
        Some(0),
        "Node should be index 0"
    );
}

#[test]
fn test_enum_variant_revival_pool() {
    // Test second enum variant
    let source = r#"
fun get_revival_pool() -> AccountType {
    return AccountType.RevivalPool
}
docs { Function returning RevivalPool variant. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    compiler.register_enum(
        "AccountType",
        vec![
            "Node".to_string(),
            "RevivalPool".to_string(),
            "Treasury".to_string(),
        ],
    );

    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module
        .call("get_revival_pool", &[])
        .expect("Call failed");
    assert_eq!(
        result.first().and_then(|v| v.i32()),
        Some(1),
        "RevivalPool should be index 1"
    );
}

#[test]
fn test_enum_variant_treasury() {
    // Test third enum variant
    let source = r#"
fun get_treasury() -> AccountType {
    return AccountType.Treasury
}
docs { Function returning Treasury variant. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    compiler.register_enum(
        "AccountType",
        vec![
            "Node".to_string(),
            "RevivalPool".to_string(),
            "Treasury".to_string(),
        ],
    );

    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module.call("get_treasury", &[]).expect("Call failed");
    assert_eq!(
        result.first().and_then(|v| v.i32()),
        Some(2),
        "Treasury should be index 2"
    );
}

#[test]
fn test_enum_type_mapping() {
    // Test that enum types are correctly mapped to i32 in function signatures
    let source = r#"
fun compare_account_type(a: AccountType, b: AccountType) -> i32 {
    if a == b {
        return 1
    }
    return 0
}
docs { Compare two account types. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    // Create compiler and register the enum
    let mut compiler = WasmCompiler::new();
    compiler.register_enum(
        "AccountType",
        vec![
            "Node".to_string(),
            "RevivalPool".to_string(),
            "Treasury".to_string(),
        ],
    );

    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    // Load into runtime
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Test comparing same enum values
    // Note: DOL `i32` return type maps to WASM i64 for uniformity
    let result = wasm_module
        .call("compare_account_type", &[0i32.into(), 0i32.into()])
        .expect("Call failed");
    assert_eq!(
        result.first().and_then(|v| v.i64()),
        Some(1),
        "Same values should be equal"
    );

    // Test comparing different enum values
    let result = wasm_module
        .call("compare_account_type", &[0i32.into(), 1i32.into()])
        .expect("Call failed");
    assert_eq!(
        result.first().and_then(|v| v.i64()),
        Some(0),
        "Different values should not be equal"
    );
}

#[test]
fn test_multiple_enums() {
    // Test with multiple enum types registered
    // Note: Functions return enum types (which map to i32 in WASM)
    let source = r#"
fun get_cpu_resource() -> ResourceType {
    return ResourceType.Cpu
}
docs { Gets CPU resource type. }

fun get_storage_resource() -> ResourceType {
    return ResourceType.Storage
}
docs { Gets storage resource type. }

fun get_admin_role() -> Role {
    return Role.Admin
}
docs { Gets admin role. }
"#;
    let file = parse_dol_file(source).expect("Failed to parse");

    // Create compiler and register multiple enums
    let mut compiler = WasmCompiler::new();
    compiler.register_enum(
        "ResourceType",
        vec![
            "Cpu".to_string(),
            "Memory".to_string(),
            "Gpu".to_string(),
            "Storage".to_string(),
            "Bandwidth".to_string(),
        ],
    );
    compiler.register_enum(
        "Role",
        vec!["Admin".to_string(), "User".to_string(), "Guest".to_string()],
    );

    let wasm_bytes = compiler.compile_file(&file).expect("Compilation failed");

    // Load into runtime
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Test ResourceType variants
    let result = wasm_module
        .call("get_cpu_resource", &[])
        .expect("Call failed");
    assert_eq!(
        result.first().and_then(|v| v.i32()),
        Some(0),
        "Cpu should be index 0"
    );

    let result = wasm_module
        .call("get_storage_resource", &[])
        .expect("Call failed");
    assert_eq!(
        result.first().and_then(|v| v.i32()),
        Some(3),
        "Storage should be index 3"
    );

    // Test Role variants
    let result = wasm_module
        .call("get_admin_role", &[])
        .expect("Call failed");
    assert_eq!(
        result.first().and_then(|v| v.i32()),
        Some(0),
        "Admin should be index 0"
    );
}

#[test]
fn test_enum_registry_api() {
    // Test the enum registry API on the compiler
    let mut compiler = WasmCompiler::new();

    // Should not have any enums initially
    assert!(!compiler.has_enum("AccountType"));

    // Register an enum
    compiler.register_enum(
        "AccountType",
        vec![
            "Node".to_string(),
            "RevivalPool".to_string(),
            "Treasury".to_string(),
        ],
    );

    // Should now have the enum
    assert!(compiler.has_enum("AccountType"));
    assert!(!compiler.has_enum("UnknownType"));

    // Should be able to get variant indices
    assert_eq!(
        compiler.get_enum_variant_index("AccountType", "Node"),
        Some(0)
    );
    assert_eq!(
        compiler.get_enum_variant_index("AccountType", "RevivalPool"),
        Some(1)
    );
    assert_eq!(
        compiler.get_enum_variant_index("AccountType", "Treasury"),
        Some(2)
    );

    // Unknown variants should return None
    assert_eq!(
        compiler.get_enum_variant_index("AccountType", "Unknown"),
        None
    );
    assert_eq!(compiler.get_enum_variant_index("UnknownType", "Node"), None);
}

// ============================================
// 12. String Type Tests
// ============================================

#[test]
fn test_compile_string_literal_returns_pointer() {
    // Test that string literals compile to return an i32 pointer
    let source = r#"
fun get_greeting() -> string {
    return "Hello, World!"
}
docs { Returns a greeting string. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let result = compiler.compile(&module);

    assert!(
        result.is_ok(),
        "string literal compilation failed: {:?}",
        result.err()
    );

    let wasm_bytes = result.unwrap();

    // Verify the output is valid WASM
    assert!(wasm_bytes.len() >= 8, "WASM output too short");
    assert_eq!(&wasm_bytes[0..4], b"\0asm", "Invalid WASM magic number");

    // Load and execute
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // The function returns a pointer (i32) to the string in memory
    let result = wasm_module.call("get_greeting", &[]).expect("Call failed");

    // Verify we get an i32 pointer back (the address where the string is stored)
    let ptr = result
        .first()
        .and_then(|v| v.i32())
        .expect("Expected i32 result");
    // The string should be at offset 0 in the data section
    assert_eq!(ptr, 0, "Expected string pointer at offset 0");
}

#[test]
#[ignore] // Requires get_memory() implementation
fn test_string_literal_in_data_section() {
    // Test that string data is properly stored in the WASM data section
    let source = r#"
fun get_message() -> string {
    return "Test"
}
docs { Returns a test string. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    // Load into runtime
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Call the function to get the string pointer
    let result = wasm_module.call("get_message", &[]).expect("Call failed");

    let ptr = result
        .first()
        .and_then(|v| v.i32())
        .expect("Expected i32 result");
    assert_eq!(ptr, 0, "Expected string at offset 0");

    // TODO: Implement get_memory() on WasmModule to verify string data
    // For now, just verify the pointer was returned
}

#[test]
fn test_multiple_string_literals() {
    // Test that multiple string literals are properly stored and deduplicated
    let source = r#"
fun get_hello() -> string {
    return "hello"
}
docs { Returns hello. }

fun get_world() -> string {
    return "world"
}
docs { Returns world. }

fun get_hello_again() -> string {
    return "hello"
}
docs { Returns hello again. }
"#;
    let file = parse_dol_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile_file(&file).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Get pointers for all three strings
    let hello_ptr = wasm_module
        .call("get_hello", &[])
        .expect("Call failed")
        .first()
        .and_then(|v| v.i32())
        .expect("Expected i32");

    let world_ptr = wasm_module
        .call("get_world", &[])
        .expect("Call failed")
        .first()
        .and_then(|v| v.i32())
        .expect("Expected i32");

    let hello_again_ptr = wasm_module
        .call("get_hello_again", &[])
        .expect("Call failed")
        .first()
        .and_then(|v| v.i32())
        .expect("Expected i32");

    // "hello" should be deduplicated - both functions return the same pointer
    assert_eq!(
        hello_ptr, hello_again_ptr,
        "Duplicate strings should have same pointer"
    );

    // "world" should be at a different offset than "hello"
    assert_ne!(
        hello_ptr, world_ptr,
        "Different strings should have different pointers"
    );
}

#[test]
fn test_string_type_in_function_parameter() {
    // Test that String type is accepted as a function parameter
    let source = r#"
fun identity(s: string) -> string {
    return s
}
docs { Returns the input string. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let result = compiler.compile(&module);

    assert!(
        result.is_ok(),
        "string parameter compilation failed: {:?}",
        result.err()
    );
}

#[test]
#[ignore] // Requires get_memory() implementation
fn test_empty_string_literal() {
    // Test that empty string literals work correctly
    let source = r#"
fun get_empty() -> string {
    return ""
}
docs { Returns an empty string. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Call the function
    let result = wasm_module.call("get_empty", &[]).expect("Call failed");

    // Should return a pointer
    let ptr = result
        .first()
        .and_then(|v| v.i32())
        .expect("Expected i32 result");
    assert_eq!(ptr, 0, "Expected empty string at offset 0");

    // TODO: Implement get_memory() on WasmModule to verify empty string length
}

// ============================================
// 13. Hello World Spirit End-to-End Tests
// ============================================

/// This test demonstrates the complete DOL → WASM → Execution pipeline
/// for a "Hello World" Spirit - the minimal viable Spirit in the Univrs ecosystem.
#[test]
fn test_hello_world_spirit_e2e() {
    // A minimal Spirit with state and behavior
    // Uses parse_file for single declaration (currently supported)
    let source = r#"
fun spirit_main(input: i64) -> i64 {
    return input * 2
}
docs { Spirit main entry point - doubles input. }
"#;

    let module = parse_file(source).expect("Failed to parse Hello Spirit");

    // Compile to WASM
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler
        .compile(&module)
        .expect("Failed to compile Hello Spirit to WASM");

    // Verify valid WASM module
    assert!(wasm_bytes.len() > 8, "WASM should have content");
    assert_eq!(&wasm_bytes[0..4], b"\0asm", "Should have WASM magic number");

    // Load into runtime
    let runtime = WasmRuntime::new().expect("Failed to create WASM runtime");
    let mut wasm_module = runtime
        .load(&wasm_bytes)
        .expect("Failed to load Spirit WASM");

    // Execute spirit_main - the entry point
    let result = wasm_module
        .call("spirit_main", &[21i64.into()])
        .expect("Call spirit_main failed");
    assert_eq!(
        result.first().and_then(|v| v.i64()),
        Some(42),
        "Spirit should double input: 21 * 2 = 42"
    );
}

/// Test a Spirit with fibonacci computation
#[test]
fn test_spirit_with_computation() {
    let source = r#"
fun fibonacci(n: i64) -> i64 {
    if n <= 1 {
        return n
    }
    let a: i64 = 0
    let b: i64 = 1
    let i: i64 = 2
    while i <= n {
        let temp: i64 = a + b
        a = b
        b = temp
        i = i + 1
    }
    return b
}
docs { Computes nth Fibonacci number iteratively. }
"#;

    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Test Fibonacci: fib(10) = 55
    let result = wasm_module
        .call("fibonacci", &[10i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(55));

    // Test Fibonacci: fib(7) = 13
    let result = wasm_module
        .call("fibonacci", &[7i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(13));
}

/// Test Spirit with ENR-like entropy calculation
#[test]
fn test_spirit_enr_entropy() {
    let source = r#"
fun calculate_entropy_cost(hops: i64, base_cost: i64) -> i64 {
    return hops * base_cost
}
docs { Calculate entropy cost based on hop count. }
"#;

    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Test entropy calculation: 5 hops * 10 cost = 50
    let result = wasm_module
        .call("calculate_entropy_cost", &[5i64.into(), 10i64.into()])
        .expect("Call failed");
    assert_eq!(
        result.first().and_then(|v| v.i64()),
        Some(50),
        "5 hops * 10 cost = 50"
    );
}

/// Test Spirit with complex control flow
#[test]
fn test_spirit_control_flow() {
    let source = r#"
fun process_request(request_type: i64, value: i64) -> i64 {
    match request_type {
        0 => {
            // Echo request
            return value
        },
        1 => {
            // Double request
            return value * 2
        },
        2 => {
            // Square request
            return value * value
        },
        _ => {
            // Unknown request
            return 0
        },
    }
}
docs { Process different request types. }
"#;

    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Test echo: type 0, value 42 -> 42
    let result = wasm_module
        .call("process_request", &[0i64.into(), 42i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(42));

    // Test double: type 1, value 21 -> 42
    let result = wasm_module
        .call("process_request", &[1i64.into(), 21i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(42));

    // Test square: type 2, value 7 -> 49
    let result = wasm_module
        .call("process_request", &[2i64.into(), 7i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(49));

    // Test unknown: type 99, value 100 -> 0
    let result = wasm_module
        .call("process_request", &[99i64.into(), 100i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));
}

// ============================================
// F64 Field Type Coverage Tests
// ============================================

/// Test member access with F64 field type
#[test]
fn test_member_access_f64_field() {
    use metadol::wasm::layout::{FieldLayout, GeneLayout, WasmFieldType};

    let source = r#"
fun get_temperature() -> f64 {
    let sensor = Sensor { temperature: 98.6, humidity: 0.65 }
    return sensor.temperature
}
docs { Gets the temperature from a sensor. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    // Create Sensor layout with F64 fields
    let sensor_layout = GeneLayout {
        name: "Sensor".to_string(),
        fields: vec![
            FieldLayout::primitive("temperature", 0, WasmFieldType::F64),
            FieldLayout::primitive("humidity", 8, WasmFieldType::F64),
        ],
        total_size: 16,
        alignment: 8,
    };

    // Create compiler and register the layout
    let mut compiler = WasmCompiler::new();
    compiler.register_gene_layout(sensor_layout);

    // Compile to WASM
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    // Validate by loading into runtime
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Call the function
    let result = wasm_module
        .call("get_temperature", &[])
        .expect("Call failed");

    // Verify F64 result - should be 98.6
    let temp = result
        .first()
        .and_then(|v| v.f64())
        .expect("Expected f64 result");
    assert!((temp - 98.6).abs() < 0.001, "Expected 98.6, got {}", temp);
}

/// Test struct literal with F64 fields and member access
#[test]
fn test_struct_literal_f64_field() {
    use metadol::wasm::layout::{FieldLayout, GeneLayout, WasmFieldType};

    let source = r#"
fun get_humidity() -> f64 {
    let sensor = Sensor { temperature: 72.5, humidity: 0.45 }
    return sensor.humidity
}
docs { Gets humidity from a sensor. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    // Create Sensor layout with F64 fields
    let sensor_layout = GeneLayout {
        name: "Sensor".to_string(),
        fields: vec![
            FieldLayout::primitive("temperature", 0, WasmFieldType::F64),
            FieldLayout::primitive("humidity", 8, WasmFieldType::F64),
        ],
        total_size: 16,
        alignment: 8,
    };

    let mut compiler = WasmCompiler::new();
    compiler.register_gene_layout(sensor_layout);

    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module.call("get_humidity", &[]).expect("Call failed");

    // Verify F64 result - should be 0.45
    let humidity = result
        .first()
        .and_then(|v| v.f64())
        .expect("Expected f64 result");
    assert!(
        (humidity - 0.45).abs() < 0.001,
        "Expected 0.45, got {}",
        humidity
    );
}

/// Test struct literal with mixed I64 and F64 fields
#[test]
fn test_struct_literal_mixed_i64_f64() {
    use metadol::wasm::layout::{FieldLayout, GeneLayout, WasmFieldType};

    let source = r#"
fun get_average_temp() -> f64 {
    let reading = WeatherReading { timestamp: 1704312000, temperature: 72.5, pressure: 1013.25 }
    return reading.pressure
}
docs { Gets pressure from a weather reading with mixed field types. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    // Create WeatherReading layout with mixed I64 and F64 fields
    let reading_layout = GeneLayout {
        name: "WeatherReading".to_string(),
        fields: vec![
            FieldLayout::primitive("timestamp", 0, WasmFieldType::I64),
            FieldLayout::primitive("temperature", 8, WasmFieldType::F64),
            FieldLayout::primitive("pressure", 16, WasmFieldType::F64),
        ],
        total_size: 24,
        alignment: 8,
    };

    let mut compiler = WasmCompiler::new();
    compiler.register_gene_layout(reading_layout);

    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module
        .call("get_average_temp", &[])
        .expect("Call failed");

    // Verify F64 result - should be 1013.25
    let pressure = result
        .first()
        .and_then(|v| v.f64())
        .expect("Expected f64 result");
    assert!(
        (pressure - 1013.25).abs() < 0.001,
        "Expected 1013.25, got {}",
        pressure
    );
}

// ============================================
// Unary Operator Coverage Tests
// ============================================

/// Test unary negation operator
#[test]
fn test_unary_negation() {
    let source = r#"
fun negate(x: i64) -> i64 {
    return -x
}
docs { Negates an integer. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Test negating positive number
    let result = wasm_module
        .call("negate", &[42i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(-42));

    // Test negating negative number (double negation)
    let result = wasm_module
        .call("negate", &[(-100i64).into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(100));

    // Test negating zero
    let result = wasm_module
        .call("negate", &[0i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));
}

/// Test unary negation in expressions
#[test]
fn test_unary_negation_in_expression() {
    let source = r#"
fun subtract_via_negation(a: i64, b: i64) -> i64 {
    return a + -b
}
docs { Subtracts b from a using negation. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // 10 + (-3) = 7
    let result = wasm_module
        .call("subtract_via_negation", &[10i64.into(), 3i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(7));
}

/// Test unary not operator (boolean negation)
#[test]
fn test_unary_not() {
    let source = r#"
fun invert(x: i64) -> i64 {
    if !x {
        return 1
    }
    return 0
}
docs { Returns 1 if x is falsy (0), 0 otherwise. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // !0 is true, so return 1
    let result = wasm_module
        .call("invert", &[0i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));

    // !42 is false (42 != 0), so return 0
    let result = wasm_module
        .call("invert", &[42i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));

    // !1 is false, so return 0
    let result = wasm_module
        .call("invert", &[1i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));
}

// ============================================
// Additional Expression Coverage Tests
// ============================================

/// Test nested struct field access
#[test]
fn test_nested_field_access() {
    use metadol::wasm::layout::{FieldLayout, GeneLayout, WasmFieldType};

    let source = r#"
fun sum_coordinates() -> i64 {
    let p1 = Point { x: 10, y: 20 }
    let p2 = Point { x: 5, y: 15 }
    return p1.x + p2.y
}
docs { Sums x from one point and y from another. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let point_layout = GeneLayout {
        name: "Point".to_string(),
        fields: vec![
            FieldLayout::primitive("x", 0, WasmFieldType::I64),
            FieldLayout::primitive("y", 8, WasmFieldType::I64),
        ],
        total_size: 16,
        alignment: 8,
    };

    let mut compiler = WasmCompiler::new();
    compiler.register_gene_layout(point_layout);

    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module
        .call("sum_coordinates", &[])
        .expect("Call failed");

    // 10 + 15 = 25
    assert_eq!(result.first().and_then(|v| v.i64()), Some(25));
}

/// Test multiple struct literals in same function
#[test]
fn test_multiple_struct_literals() {
    use metadol::wasm::layout::{FieldLayout, GeneLayout, WasmFieldType};

    let source = r#"
fun distance_squared() -> i64 {
    let start = Point { x: 0, y: 0 }
    let end = Point { x: 3, y: 4 }
    let dx = end.x - start.x
    let dy = end.y - start.y
    return dx * dx + dy * dy
}
docs { Calculates squared distance between two points. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let point_layout = GeneLayout {
        name: "Point".to_string(),
        fields: vec![
            FieldLayout::primitive("x", 0, WasmFieldType::I64),
            FieldLayout::primitive("y", 8, WasmFieldType::I64),
        ],
        total_size: 16,
        alignment: 8,
    };

    let mut compiler = WasmCompiler::new();
    compiler.register_gene_layout(point_layout);

    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module
        .call("distance_squared", &[])
        .expect("Call failed");

    // 3^2 + 4^2 = 9 + 16 = 25
    assert_eq!(result.first().and_then(|v| v.i64()), Some(25));
}

/// Test struct field in conditional
#[test]
fn test_struct_field_in_conditional() {
    use metadol::wasm::layout::{FieldLayout, GeneLayout, WasmFieldType};

    let source = r#"
fun is_origin() -> i64 {
    let p = Point { x: 0, y: 0 }
    if p.x == 0 {
        if p.y == 0 {
            return 1
        }
    }
    return 0
}
docs { Checks if point is at origin. }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let point_layout = GeneLayout {
        name: "Point".to_string(),
        fields: vec![
            FieldLayout::primitive("x", 0, WasmFieldType::I64),
            FieldLayout::primitive("y", 8, WasmFieldType::I64),
        ],
        total_size: 16,
        alignment: 8,
    };

    let mut compiler = WasmCompiler::new();
    compiler.register_gene_layout(point_layout);

    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module.call("is_origin", &[]).expect("Call failed");

    // Point is at origin, should return 1
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));
}

/// Test double negation
#[test]
fn test_double_negation() {
    let source = r#"
fun double_negate(x: i64) -> i64 {
    return -(-x)
}
docs { Double negates a number (returns original). }
"#;
    let module = parse_file(source).expect("Failed to parse");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Double negation should return original value
    let result = wasm_module
        .call("double_negate", &[42i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(42));

    let result = wasm_module
        .call("double_negate", &[(-17i64).into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(-17));
}

// ============================================
// 10. Layout Module Unit Tests
// ============================================

/// Test WasmFieldType::size for all variants
#[test]
fn test_wasm_field_type_size() {
    use metadol::wasm::layout::WasmFieldType;

    assert_eq!(WasmFieldType::I32.size(), 4);
    assert_eq!(WasmFieldType::I64.size(), 8);
    assert_eq!(WasmFieldType::F32.size(), 4);
    assert_eq!(WasmFieldType::F64.size(), 8);
    assert_eq!(WasmFieldType::Ptr.size(), 4);
}

/// Test WasmFieldType::alignment for all variants
#[test]
fn test_wasm_field_type_alignment() {
    use metadol::wasm::layout::WasmFieldType;

    assert_eq!(WasmFieldType::I32.alignment(), 4);
    assert_eq!(WasmFieldType::I64.alignment(), 8);
    assert_eq!(WasmFieldType::F32.alignment(), 4);
    assert_eq!(WasmFieldType::F64.alignment(), 8);
    assert_eq!(WasmFieldType::Ptr.alignment(), 4);
}

/// Test WasmFieldType::alignment_log2 for all variants
#[test]
fn test_wasm_field_type_alignment_log2() {
    use metadol::wasm::layout::WasmFieldType;

    // log2(4) = 2, log2(8) = 3
    assert_eq!(WasmFieldType::I32.alignment_log2(), 2);
    assert_eq!(WasmFieldType::I64.alignment_log2(), 3);
    assert_eq!(WasmFieldType::F32.alignment_log2(), 2);
    assert_eq!(WasmFieldType::F64.alignment_log2(), 3);
    assert_eq!(WasmFieldType::Ptr.alignment_log2(), 2);
}

/// Test WasmFieldType Display trait
#[test]
fn test_wasm_field_type_display() {
    use metadol::wasm::layout::WasmFieldType;

    assert_eq!(format!("{}", WasmFieldType::I32), "i32");
    assert_eq!(format!("{}", WasmFieldType::I64), "i64");
    assert_eq!(format!("{}", WasmFieldType::F32), "f32");
    assert_eq!(format!("{}", WasmFieldType::F64), "f64");
    assert_eq!(format!("{}", WasmFieldType::Ptr), "ptr");
}

/// Test WasmFieldType::to_val_type for WASM encoding
#[test]
fn test_wasm_field_type_to_val_type() {
    use metadol::wasm::layout::WasmFieldType;

    // I32 and Ptr both map to ValType::I32
    assert_eq!(WasmFieldType::I32.to_val_type(), wasm_encoder::ValType::I32);
    assert_eq!(WasmFieldType::Ptr.to_val_type(), wasm_encoder::ValType::I32);
    assert_eq!(WasmFieldType::I64.to_val_type(), wasm_encoder::ValType::I64);
    assert_eq!(WasmFieldType::F32.to_val_type(), wasm_encoder::ValType::F32);
    assert_eq!(WasmFieldType::F64.to_val_type(), wasm_encoder::ValType::F64);
}

/// Test FieldLayout::primitive constructor
#[test]
fn test_field_layout_primitive() {
    use metadol::wasm::layout::{FieldLayout, WasmFieldType};

    let field = FieldLayout::primitive("x", 0, WasmFieldType::F64);

    assert_eq!(field.name, "x");
    assert_eq!(field.offset, 0);
    assert_eq!(field.size, 8);
    assert_eq!(field.alignment, 8);
    assert_eq!(field.wasm_type, WasmFieldType::F64);
    assert!(!field.is_reference);
    assert!(field.nested_layout.is_none());
}

/// Test FieldLayout::reference constructor
#[test]
fn test_field_layout_reference() {
    use metadol::wasm::layout::{FieldLayout, WasmFieldType};

    let field = FieldLayout::reference("other", 16);

    assert_eq!(field.name, "other");
    assert_eq!(field.offset, 16);
    assert_eq!(field.size, 4);
    assert_eq!(field.alignment, 4);
    assert_eq!(field.wasm_type, WasmFieldType::Ptr);
    assert!(field.is_reference);
    assert!(field.nested_layout.is_none());
}

/// Test FieldLayout::inline constructor
#[test]
fn test_field_layout_inline() {
    use metadol::wasm::layout::{FieldLayout, GeneLayout, WasmFieldType};

    let inner_layout = GeneLayout {
        name: "Inner".to_string(),
        fields: vec![FieldLayout::primitive("val", 0, WasmFieldType::I32)],
        total_size: 4,
        alignment: 4,
    };

    let field = FieldLayout::inline("nested", 8, inner_layout);

    assert_eq!(field.name, "nested");
    assert_eq!(field.offset, 8);
    assert_eq!(field.size, 4);
    assert_eq!(field.alignment, 4);
    assert!(!field.is_reference);
    assert!(field.nested_layout.is_some());
    assert_eq!(field.nested_layout.as_ref().unwrap().name, "Inner");
}

/// Test GeneLayout::new constructor
#[test]
fn test_gene_layout_new() {
    use metadol::wasm::layout::GeneLayout;

    let layout = GeneLayout::new("TestGene");

    assert_eq!(layout.name, "TestGene");
    assert!(layout.fields.is_empty());
    assert_eq!(layout.total_size, 0);
    assert_eq!(layout.alignment, 1);
}

/// Test GeneLayout::default
#[test]
fn test_gene_layout_default() {
    use metadol::wasm::layout::GeneLayout;

    let layout = GeneLayout::default();

    assert_eq!(layout.name, "");
    assert!(layout.fields.is_empty());
    assert_eq!(layout.total_size, 0);
    assert_eq!(layout.alignment, 1);
}

/// Test GeneLayout::get_field and get_field_offset
#[test]
fn test_gene_layout_get_field() {
    use metadol::wasm::layout::{FieldLayout, GeneLayout, WasmFieldType};

    let layout = GeneLayout {
        name: "Point".to_string(),
        fields: vec![
            FieldLayout::primitive("x", 0, WasmFieldType::F64),
            FieldLayout::primitive("y", 8, WasmFieldType::F64),
        ],
        total_size: 16,
        alignment: 8,
    };

    // Test get_field
    let x_field = layout.get_field("x");
    assert!(x_field.is_some());
    assert_eq!(x_field.unwrap().offset, 0);

    let y_field = layout.get_field("y");
    assert!(y_field.is_some());
    assert_eq!(y_field.unwrap().offset, 8);

    let z_field = layout.get_field("z");
    assert!(z_field.is_none());

    // Test get_field_offset
    assert_eq!(layout.get_field_offset("x"), Some(0));
    assert_eq!(layout.get_field_offset("y"), Some(8));
    assert_eq!(layout.get_field_offset("z"), None);
}

/// Test GeneLayout::type_id
#[test]
fn test_gene_layout_type_id() {
    use metadol::wasm::layout::GeneLayout;

    let layout1 = GeneLayout::new("Point");
    let layout2 = GeneLayout::new("Point");
    let layout3 = GeneLayout::new("Vector");

    // Same name should produce same type_id
    assert_eq!(layout1.type_id(), layout2.type_id());

    // Different name should produce different type_id
    assert_ne!(layout1.type_id(), layout3.type_id());

    // Type IDs should be non-zero for non-empty names
    assert_ne!(layout1.type_id(), 0);
}

/// Test GeneLayout::has_references and pointer_offsets
#[test]
fn test_gene_layout_references() {
    use metadol::wasm::layout::{FieldLayout, GeneLayout, WasmFieldType};

    // Layout without references
    let no_refs = GeneLayout {
        name: "NoRefs".to_string(),
        fields: vec![
            FieldLayout::primitive("a", 0, WasmFieldType::I64),
            FieldLayout::primitive("b", 8, WasmFieldType::I64),
        ],
        total_size: 16,
        alignment: 8,
    };
    assert!(!no_refs.has_references());
    assert!(no_refs.pointer_offsets().is_empty());

    // Layout with references
    let with_refs = GeneLayout {
        name: "WithRefs".to_string(),
        fields: vec![
            FieldLayout::primitive("val", 0, WasmFieldType::I64),
            FieldLayout::reference("next", 8),
            FieldLayout::reference("prev", 12),
        ],
        total_size: 16,
        alignment: 8,
    };
    assert!(with_refs.has_references());
    let offsets = with_refs.pointer_offsets();
    assert_eq!(offsets.len(), 2);
    assert!(offsets.contains(&8));
    assert!(offsets.contains(&12));
}

/// Test GeneLayout::field_count and is_empty
#[test]
fn test_gene_layout_field_count() {
    use metadol::wasm::layout::{FieldLayout, GeneLayout, WasmFieldType};

    let empty = GeneLayout::new("Empty");
    assert!(empty.is_empty());
    assert_eq!(empty.field_count(), 0);

    let with_fields = GeneLayout {
        name: "Point".to_string(),
        fields: vec![
            FieldLayout::primitive("x", 0, WasmFieldType::F64),
            FieldLayout::primitive("y", 8, WasmFieldType::F64),
        ],
        total_size: 16,
        alignment: 8,
    };
    assert!(!with_fields.is_empty());
    assert_eq!(with_fields.field_count(), 2);
}

/// Test GeneLayoutRegistry operations
#[test]
fn test_gene_layout_registry() {
    use metadol::wasm::layout::{FieldLayout, GeneLayout, GeneLayoutRegistry, WasmFieldType};

    let mut registry = GeneLayoutRegistry::new();

    // Initially empty
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
    assert!(!registry.contains("Point"));
    assert!(registry.get("Point").is_none());

    // Register a layout
    let point = GeneLayout {
        name: "Point".to_string(),
        fields: vec![
            FieldLayout::primitive("x", 0, WasmFieldType::F64),
            FieldLayout::primitive("y", 8, WasmFieldType::F64),
        ],
        total_size: 16,
        alignment: 8,
    };
    registry.register(point);

    assert!(!registry.is_empty());
    assert_eq!(registry.len(), 1);
    assert!(registry.contains("Point"));

    let retrieved = registry.get("Point");
    assert!(retrieved.is_some());
    assert_eq!(retrieved.unwrap().total_size, 16);

    // Register another layout
    let vector = GeneLayout {
        name: "Vector".to_string(),
        fields: vec![
            FieldLayout::primitive("dx", 0, WasmFieldType::F64),
            FieldLayout::primitive("dy", 8, WasmFieldType::F64),
        ],
        total_size: 16,
        alignment: 8,
    };
    registry.register(vector);

    assert_eq!(registry.len(), 2);

    // Iterate
    let names: Vec<_> = registry.iter().map(|(n, _)| n.clone()).collect();
    assert!(names.contains(&"Point".to_string()));
    assert!(names.contains(&"Vector".to_string()));

    // Remove
    let removed = registry.remove("Point");
    assert!(removed.is_some());
    assert_eq!(removed.unwrap().name, "Point");
    assert!(!registry.contains("Point"));
    assert_eq!(registry.len(), 1);

    // Clear
    registry.clear();
    assert!(registry.is_empty());
    assert_eq!(registry.len(), 0);
}

// ============================================
// 11. Alloc Module Unit Tests
// ============================================

/// Test BumpAllocator::new and accessor methods
#[test]
fn test_bump_allocator_new() {
    use metadol::wasm::alloc::BumpAllocator;

    let allocator = BumpAllocator::new(0, 1);

    assert_eq!(allocator.heap_base_global(), 0);
    assert_eq!(allocator.heap_end_global(), 1);

    // Test with different indices
    let allocator2 = BumpAllocator::new(5, 10);
    assert_eq!(allocator2.heap_base_global(), 5);
    assert_eq!(allocator2.heap_end_global(), 10);
}

/// Test alloc module constants
#[test]
fn test_alloc_constants() {
    use metadol::wasm::alloc::{
        DEFAULT_HEAP_START, DEFAULT_MEMORY_PAGES, MAX_MEMORY_PAGES, PAGE_SIZE,
    };

    assert_eq!(DEFAULT_MEMORY_PAGES, 1);
    assert_eq!(MAX_MEMORY_PAGES, 256);
    assert_eq!(PAGE_SIZE, 65536);
    assert_eq!(DEFAULT_HEAP_START, 1024);

    // Validate relationships
    assert!(DEFAULT_HEAP_START < PAGE_SIZE);
    assert!(DEFAULT_MEMORY_PAGES <= MAX_MEMORY_PAGES);
}

/// Test BumpAllocator::emit_globals generates valid WASM
#[test]
fn test_bump_allocator_emit_globals() {
    use metadol::wasm::alloc::BumpAllocator;
    use wasm_encoder::Module;

    let mut module = Module::new();
    BumpAllocator::emit_globals(&mut module, 1024);

    // Module should encode without panic
    let bytes = module.finish();
    assert!(!bytes.is_empty());

    // Should start with WASM magic number
    assert_eq!(&bytes[0..4], b"\0asm");
}

/// Test BumpAllocator::emit_globals_with_end
#[test]
fn test_bump_allocator_emit_globals_with_end() {
    use metadol::wasm::alloc::BumpAllocator;
    use wasm_encoder::Module;

    let mut module = Module::new();
    // 4 pages = 256KB
    BumpAllocator::emit_globals_with_end(&mut module, 2048, 4 * 65536);

    let bytes = module.finish();
    assert!(!bytes.is_empty());
    assert_eq!(&bytes[0..4], b"\0asm");
}

/// Test BumpAllocator::emit_memory_section
#[test]
fn test_bump_allocator_emit_memory_section() {
    use metadol::wasm::alloc::BumpAllocator;
    use wasm_encoder::Module;

    let mut module = Module::new();
    BumpAllocator::emit_memory_section(&mut module, 2); // 2 pages = 128KB

    let bytes = module.finish();
    assert!(!bytes.is_empty());
    assert_eq!(&bytes[0..4], b"\0asm");
}

/// Test BumpAllocator::emit_alloc_function generates instructions
#[test]
fn test_bump_allocator_emit_alloc_function() {
    use metadol::wasm::alloc::BumpAllocator;

    let instructions = BumpAllocator::emit_alloc_function();

    // Should have a non-trivial number of instructions
    assert!(instructions.len() > 10);

    // First instruction should be GlobalGet(0) to load heap base
    assert!(matches!(
        instructions[0],
        wasm_encoder::Instruction::GlobalGet(0)
    ));

    // Last instruction should be End
    assert!(matches!(
        instructions.last(),
        Some(wasm_encoder::Instruction::End)
    ));
}

/// Test BumpAllocator::build_alloc_function creates a complete function
#[test]
fn test_bump_allocator_build_alloc_function() {
    use metadol::wasm::alloc::BumpAllocator;

    let function = BumpAllocator::build_alloc_function();

    // Function should encode without error
    let mut func_section = wasm_encoder::CodeSection::new();
    func_section.function(&function);
    // If it encodes without panic, the function is valid
}

/// Test BumpAllocator::alloc_type_signature
#[test]
fn test_bump_allocator_alloc_type_signature() {
    use metadol::wasm::alloc::BumpAllocator;

    let (params, results) = BumpAllocator::alloc_type_signature();

    // alloc(size: i32, align: i32) -> i32
    assert_eq!(params.len(), 2);
    assert_eq!(params[0], wasm_encoder::ValType::I32);
    assert_eq!(params[1], wasm_encoder::ValType::I32);

    assert_eq!(results.len(), 1);
    assert_eq!(results[0], wasm_encoder::ValType::I32);
}

// ============================================
// 12. Runtime Module Additional Tests
// ============================================

/// Test WasmRuntime::default implementation
#[test]
fn test_wasm_runtime_default() {
    // Default implementation should not panic
    let runtime = WasmRuntime::default();
    drop(runtime);
}

/// Test WasmModule::instance accessor
#[test]
fn test_wasm_module_instance() {
    let source = r#"
fun get_value() -> i64 {
    return 42
}
docs { Returns 42. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Test instance accessor - get instance and verify we can access it
    let instance = wasm_module.instance();

    // We can't easily test exports without borrowing issues,
    // but we can verify the instance exists
    let _ = instance;

    // Verify module still works
    let result = wasm_module.call("get_value", &[]).expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(42));
}

/// Test WasmModule::store_mut accessor
#[test]
fn test_wasm_module_store_mut() {
    let source = r#"
fun add(a: i64, b: i64) -> i64 {
    return a + b
}
docs { Adds two numbers. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Access store_mut - it should work (the store data is () which is unit type)
    {
        let store = wasm_module.store_mut();
        // Store should be usable - accessing data doesn't panic
        let _data = store.data();
    }

    // Call function to verify module still works after accessing store
    let result = wasm_module
        .call("add", &[10i64.into(), 32i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(42));
}

/// Test WasmRuntime::load_file with non-existent file
#[test]
fn test_wasm_runtime_load_file_error() {
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let result = runtime.load_file("/nonexistent/path/module.wasm");

    // Should fail with file not found error
    assert!(result.is_err());
}

/// Test WasmRuntime::load_file with valid WASM file
#[test]
fn test_wasm_runtime_load_file() {
    use std::io::Write;

    // Create a valid WASM module
    let source = r#"
fun double(x: i64) -> i64 {
    return x * 2
}
docs { Doubles a number. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    // Write to temp file
    let temp_path = "/tmp/test_load_file.wasm";
    let mut file = std::fs::File::create(temp_path).expect("Failed to create temp file");
    file.write_all(&wasm_bytes)
        .expect("Failed to write WASM bytes");
    drop(file);

    // Load from file
    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime
        .load_file(temp_path)
        .expect("Failed to load from file");

    // Verify it works
    let result = wasm_module
        .call("double", &[21i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(42));

    // Cleanup
    std::fs::remove_file(temp_path).ok();
}

// ============================================
// 13. Compiler Coverage Tests
// ============================================

/// Test boolean literal compilation
#[test]
fn test_bool_literal_compilation() {
    let source = r#"
fun get_true() -> i64 {
    if true {
        return 1
    }
    return 0
}
docs { Returns 1. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module.call("get_true", &[]).expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));
}

/// Test boolean false literal
#[test]
fn test_bool_false_literal() {
    let source = r#"
fun get_false() -> i64 {
    if false {
        return 1
    }
    return 0
}
docs { Returns 0. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module.call("get_false", &[]).expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));
}

/// Test match expression with wildcards
#[test]
fn test_match_with_wildcard() {
    let source = r#"
fun classify(x: i64) -> i64 {
    match x {
        0 => 100,
        1 => 200,
        _ => 999,
    }
}
docs { Classifies value. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // Test specific cases
    let result = wasm_module
        .call("classify", &[0i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(100));

    let result = wasm_module
        .call("classify", &[1i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(200));

    // Wildcard case
    let result = wasm_module
        .call("classify", &[42i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(999));
}

/// Test if-else with returns
#[test]
fn test_if_else_with_returns() {
    let source = r#"
fun sign(x: i64) -> i64 {
    if x > 0 {
        return 1
    }
    if x < 0 {
        return -1
    }
    return 0
}
docs { Returns sign of number. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module
        .call("sign", &[5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));

    let result = wasm_module
        .call("sign", &[(-7i64).into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(-1));

    let result = wasm_module
        .call("sign", &[0i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));
}

/// Test while loop
#[test]
fn test_while_loop() {
    let source = r#"
fun sum_to(n: i64) -> i64 {
    let result = 0
    let i = 0
    while i <= n {
        result = result + i
        i = i + 1
    }
    return result
}
docs { Sum of 0 to n. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // sum(0..5) = 0+1+2+3+4+5 = 15
    let result = wasm_module
        .call("sum_to", &[5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(15));
}

/// Test for loop with range literals
#[test]
fn test_for_loop_range_literal() {
    let source = r#"
fun sum_five() -> i64 {
    let total = 0
    for i in 0..5 {
        total = total + i
    }
    return total
}
docs { Sum 0 to 4. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    // sum(0..5) = 0+1+2+3+4 = 10
    let result = wasm_module.call("sum_five", &[]).expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(10));
}

/// Test modulo operator
#[test]
fn test_modulo_operator() {
    let source = r#"
fun is_even(x: i64) -> i64 {
    if x % 2 == 0 {
        return 1
    }
    return 0
}
docs { Returns 1 if even. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module
        .call("is_even", &[4i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));

    let result = wasm_module
        .call("is_even", &[7i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));
}

/// Test division operator
#[test]
fn test_division_operator() {
    let source = r#"
fun divide(a: i64, b: i64) -> i64 {
    return a / b
}
docs { Divides a by b. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module
        .call("divide", &[42i64.into(), 6i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(7));
}

/// Test logical AND operator
#[test]
fn test_logical_and() {
    let source = r#"
fun both_positive(a: i64, b: i64) -> i64 {
    if a > 0 && b > 0 {
        return 1
    }
    return 0
}
docs { Returns 1 if both positive. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module
        .call("both_positive", &[5i64.into(), 3i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));

    let result = wasm_module
        .call("both_positive", &[5i64.into(), (-3i64).into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));
}

/// Test logical OR operator
#[test]
fn test_logical_or() {
    let source = r#"
fun either_positive(a: i64, b: i64) -> i64 {
    if a > 0 || b > 0 {
        return 1
    }
    return 0
}
docs { Returns 1 if either positive. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module
        .call("either_positive", &[(-5i64).into(), 3i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));

    let result = wasm_module
        .call("either_positive", &[(-5i64).into(), (-3i64).into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));
}

/// Test less than or equal operator
#[test]
fn test_lte_operator() {
    let source = r#"
fun is_lte(a: i64, b: i64) -> i64 {
    if a <= b {
        return 1
    }
    return 0
}
docs { Returns 1 if a <= b. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module
        .call("is_lte", &[5i64.into(), 5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));

    let result = wasm_module
        .call("is_lte", &[4i64.into(), 5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));

    let result = wasm_module
        .call("is_lte", &[6i64.into(), 5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));
}

/// Test greater than or equal operator
#[test]
fn test_gte_operator() {
    let source = r#"
fun is_gte(a: i64, b: i64) -> i64 {
    if a >= b {
        return 1
    }
    return 0
}
docs { Returns 1 if a >= b. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module
        .call("is_gte", &[5i64.into(), 5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));

    let result = wasm_module
        .call("is_gte", &[6i64.into(), 5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));

    let result = wasm_module
        .call("is_gte", &[4i64.into(), 5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));
}

/// Test not equal operator
#[test]
fn test_not_equal_operator() {
    let source = r#"
fun is_ne(a: i64, b: i64) -> i64 {
    if a != b {
        return 1
    }
    return 0
}
docs { Returns 1 if a != b. }
"#;
    let module = parse_file(source).expect("Failed to parse");
    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile(&module).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load module");

    let result = wasm_module
        .call("is_ne", &[5i64.into(), 5i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(0));

    let result = wasm_module
        .call("is_ne", &[5i64.into(), 6i64.into()])
        .expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(1));
}

// ============================================
// Gene Constructor Tests
// ============================================

/// Test that gene constructors are exported and callable
#[test]
fn test_gene_constructor_export() {
    let source = r#"
        /// A 2D point gen
        gen Point {
            x: i64
            y: i64
        }

        /// Function that uses a Point
        pub fun get_point_sum() -> i64 {
            let p = Point { x: 10, y: 20 }
            p.x + p.y
        }
    "#;

    let file = parse_dol_file(source).expect("Parse failed");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile_file(&file).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load WASM");

    // Test the regular function that uses struct literals
    let result = wasm_module.call("get_point_sum", &[]).expect("Call failed");
    assert_eq!(result.first().and_then(|v| v.i64()), Some(30));

    // The constructor new_Point should be exported
    // It takes two i64 parameters (x, y) and returns i32 (pointer)
    let result = wasm_module
        .call("new_Point", &[100i64.into(), 200i64.into()])
        .expect("Call new_Point failed");

    // Should return a valid pointer (non-null)
    let ptr = result
        .first()
        .and_then(|v| v.i32())
        .expect("Expected i32 pointer result");
    assert!(ptr >= 0, "Pointer should be non-negative");
}

/// Test gene constructor with different field types
#[test]
fn test_gene_constructor_with_floats() {
    let source = r#"
        /// A 2D vector with float components
        gen Vector2D {
            dx: f64
            dy: f64
        }

        /// Create and use a vector
        pub fun test_vector() -> f64 {
            let v = Vector2D { dx: 3.0, dy: 4.0 }
            v.dx + v.dy
        }
    "#;

    let file = parse_dol_file(source).expect("Parse failed");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile_file(&file).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load WASM");

    // Test the function
    let result = wasm_module.call("test_vector", &[]).expect("Call failed");
    let sum = result.first().and_then(|v| v.f64()).expect("Expected f64");
    assert!((sum - 7.0).abs() < 0.0001, "Expected 7.0, got {}", sum);

    // Call constructor directly with f64 parameters
    // Note: wasmtime uses f64 bits for F64 args
    let result = wasm_module.call(
        "new_Vector2D",
        &[
            wasmtime::Val::F64(1.5f64.to_bits()),
            wasmtime::Val::F64(2.5f64.to_bits()),
        ],
    );

    // Constructor should work
    assert!(
        result.is_ok(),
        "new_Vector2D constructor should be callable: {:?}",
        result.err()
    );
}

/// Test multiple genes with constructors
#[test]
fn test_multiple_gene_constructors() {
    let source = r#"
        /// A 2D point
        gen Point {
            x: i64
            y: i64
        }

        /// A 3D point
        gen Point3D {
            x: i64
            y: i64
            z: i64
        }

        /// Sum coordinates of both points
        pub fun test_both() -> i64 {
            let p2 = Point { x: 1, y: 2 }
            let p3 = Point3D { x: 10, y: 20, z: 30 }
            p2.x + p2.y + p3.x + p3.y + p3.z
        }
    "#;

    let file = parse_dol_file(source).expect("Parse failed");

    let mut compiler = WasmCompiler::new();
    let wasm_bytes = compiler.compile_file(&file).expect("Compilation failed");

    let runtime = WasmRuntime::new().expect("Failed to create runtime");
    let mut wasm_module = runtime.load(&wasm_bytes).expect("Failed to load WASM");

    // Test the combined function
    let result = wasm_module.call("test_both", &[]).expect("Call failed");
    assert_eq!(
        result.first().and_then(|v| v.i64()),
        Some(63),
        "1+2+10+20+30 = 63"
    );

    // Both constructors should be exported
    let result = wasm_module
        .call("new_Point", &[5i64.into(), 6i64.into()])
        .expect("new_Point should be exported");
    assert!(result.first().and_then(|v| v.i32()).is_some());

    let result = wasm_module
        .call("new_Point3D", &[1i64.into(), 2i64.into(), 3i64.into()])
        .expect("new_Point3D should be exported");
    assert!(result.first().and_then(|v| v.i32()).is_some());
}

// ============================================
// Spirit Pipeline: compile_source -> real WASM
// ============================================
//
// `metadol::compile_source` is the Spirit compilation entry point. These tests
// pin that it produces executable WASM from the real compiler, never the
// empty 8-byte placeholder module (magic + version, no sections).

mod spirit_pipeline {
    use metadol::wasm::WasmRuntime;
    use metadol::{compile_source, CompilerError};

    /// Length of the old placeholder: `\0asm` + version, no sections.
    const PLACEHOLDER_LEN: usize = 8;

    #[test]
    fn compile_source_produces_executable_function() {
        let source = r#"
module math @ 1.0.0

fun add(a: i64, b: i64) -> i64 {
    return a + b
}
"#;
        let compiled = compile_source(source, "math.dol").expect("compile_source failed");

        let runtime = WasmRuntime::new().expect("runtime");
        let mut module = runtime.load(&compiled.wasm).expect("module must validate");
        let result = module
            .call("add", &[2i64.into(), 3i64.into()])
            .expect("`add` must be exported");
        assert_eq!(result[0].i64(), Some(5));
    }

    #[test]
    fn compile_source_never_returns_placeholder_for_functions() {
        // Negative oracle: a module with a function must not compile to an
        // empty module.
        let source = r#"
module ident @ 1.0.0

fun id(x: i64) -> i64 {
    return x
}
"#;
        let compiled = compile_source(source, "ident.dol").expect("compile_source failed");
        assert!(
            compiled.wasm.len() > PLACEHOLDER_LEN,
            "compile_source returned the {}-byte placeholder module",
            compiled.wasm.len()
        );
    }

    #[test]
    fn compile_source_compiles_control_flow() {
        let source = r#"
module loops @ 1.0.0

fun sum_to(n: i64) -> i64 {
    let total: i64 = 0
    for i in 0..n {
        total = total + i
    }
    return total
}
"#;
        let compiled = compile_source(source, "loops.dol").expect("compile_source failed");
        let runtime = WasmRuntime::new().expect("runtime");
        let mut module = runtime.load(&compiled.wasm).expect("module must validate");
        let result = module.call("sum_to", &[10i64.into()]).expect("call");
        assert_eq!(result[0].i64(), Some(45));
    }

    #[test]
    fn compile_source_compiles_gene_constructor_and_method() {
        let source = r#"
module counters @ 1.0.0

gen Counter {
    count: i64

    fun doubled() -> i64 {
        return count * 2
    }
}
"#;
        let compiled = compile_source(source, "counters.dol").expect("compile_source failed");
        let runtime = WasmRuntime::new().expect("runtime");
        let mut module = runtime.load(&compiled.wasm).expect("module must validate");
        let ptr = module
            .call("new_Counter", &[21i64.into()])
            .expect("constructor must be exported");
        let result = module
            .call("Counter.doubled", &[ptr[0].clone()])
            .expect("method must be exported");
        assert_eq!(result[0].i64(), Some(42));
    }

    #[test]
    fn compile_source_reports_unsupported_code_as_error() {
        // Negative oracle: unsupported constructs must surface as a WASM
        // error, not silently produce an empty module. (Typed lambdas compile
        // through the HIR emitter; an untyped lambda parameter is still
        // unsupported on both paths.)
        let source = r#"
module lambdas @ 1.0.0

fun make() -> i64 {
    let f = |x| x + 1
    return 0
}
"#;
        match compile_source(source, "lambdas.dol") {
            Err(CompilerError::WasmError(_)) => {}
            other => panic!("expected CompilerError::WasmError, got {:?}", other),
        }
    }
}

// ============================================
// Fixed WASM codegen bugs (regression tests)
// ============================================
//
// Each program below once compiled to a wrong or invalid module.

mod known_bugs {
    use metadol::parse_dol_file;
    use metadol::wasm::{WasmCompiler, WasmModule, WasmRuntime};

    fn compile_and_load(source: &str) -> WasmModule {
        let file = parse_dol_file(source).expect("parse");
        let wasm = WasmCompiler::new()
            .compile_file(&file)
            .unwrap_or_else(|e| panic!("compile failed: {}", e.message));
        WasmRuntime::new()
            .expect("runtime")
            .load(&wasm)
            .unwrap_or_else(|e| panic!("emitted WASM is invalid: {}", e.message))
    }

    #[test]
    fn let_inside_if_block() {
        let mut m = compile_and_load(
            r#"
module p @ 0.1.0
fun f(x: i64) -> i64 {
    let r: i64 = 0
    if x > 0 {
        let t: i64 = x * 2
        r = t
    }
    return r
}
"#,
        );
        assert_eq!(m.call("f", &[4i64.into()]).unwrap()[0].i64(), Some(8));
    }

    #[test]
    fn negate_float() {
        let mut m = compile_and_load(
            r#"
module p @ 0.1.0
fun f(x: f64) -> f64 {
    return -x
}
"#,
        );
        assert_eq!(m.call("f", &[1.5f64.into()]).unwrap()[0].f64(), Some(-1.5));
    }

    #[test]
    fn untyped_float_let() {
        let mut m = compile_and_load(
            r#"
module p @ 0.1.0
fun f(x: f64) -> f64 {
    let y = x * 2.0
    return y
}
"#,
        );
        assert_eq!(m.call("f", &[1.5f64.into()]).unwrap()[0].f64(), Some(3.0));
    }

    #[test]
    fn if_expression_yielding_float() {
        let mut m = compile_and_load(
            r#"
module p @ 0.1.0
fun f(c: bool, x: f64) -> f64 {
    if c { x } else { 0.0 }
}
"#,
        );
        assert_eq!(
            m.call("f", &[1i32.into(), 2.5f64.into()]).unwrap()[0].f64(),
            Some(2.5)
        );
    }

    #[test]
    fn value_function_ending_in_loop() {
        let mut m = compile_and_load(
            r#"
module p @ 0.1.0
fun f(n: i64) -> i64 {
    let i: i64 = 0
    loop {
        i = i + 1
        if i >= n { return i }
    }
}
"#,
        );
        assert_eq!(m.call("f", &[3i64.into()]).unwrap()[0].i64(), Some(3));
    }

    #[test]
    fn non_void_call_as_statement() {
        let mut m = compile_and_load(
            r#"
module p @ 0.1.0
fun helper(x: i64) -> i64 { return x + 1 }
fun g(x: i64) {
    helper(x)
}
"#,
        );
        assert!(m.call("g", &[1i64.into()]).is_ok());
    }

    #[test]
    fn shadowed_local_with_different_type() {
        let mut m = compile_and_load(
            r#"
module p @ 0.1.0
fun f(x: i64) -> f64 {
    let a: i64 = x
    while a > 0 {
        let a: f64 = 1.5
    }
    return 2.0
}
"#,
        );
        assert_eq!(m.call("f", &[0i64.into()]).unwrap()[0].f64(), Some(2.0));
    }

    /// Fixed (B3, RFC 0004 D2 item 4): the heap starts after string data.
    #[test]
    fn heap_does_not_overlap_string_data() {
        let big = "B".repeat(1500);
        let source = format!(
            r#"
module p @ 0.1.0
gen Point {{ x: i64  y: i64 }}
fun make() -> i64 {{
    let s: string = "{big}"
    let p = Point {{ x: 7, y: 9 }}
    return p.x
}}
"#
        );
        let mut m = compile_and_load(&source);
        assert_eq!(m.call("make", &[]).unwrap()[0].i64(), Some(7));

        // String data starts after the 4-byte length prefix at offset 0.
        let instance = *m.instance();
        let memory = instance
            .get_memory(&mut *m.store_mut(), "memory")
            .expect("memory export");
        let data = memory.data(&*m.store_mut());
        assert!(
            data[4..4 + 1500].iter().all(|&b| b == b'B'),
            "allocation overwrote static string data"
        );
    }
}

// ============================================
// HIR → WASM collections
// ============================================

/// Lists, tuples and `for x in <list>` on the HIR path. The AST emitter
/// rejects list/tuple literals, so each test also checks the function was
/// emitted through HIR.
mod hir_collections {
    use metadol::parse_dol_file;
    use metadol::wasm::{WasmCompiler, WasmRuntime};
    use wasmtime::Val;

    fn i(v: i64) -> Val {
        Val::I64(v)
    }

    fn compile(source: &str) -> Result<(Vec<u8>, Vec<String>), String> {
        let file = parse_dol_file(source).expect("parse");
        let mut compiler = WasmCompiler::new();
        let wasm = compiler.compile_file(&file).map_err(|e| e.message)?;
        Ok((wasm, compiler.hir_routed_functions().to_vec()))
    }

    /// Compile, assert `func` was HIR-routed, and return the module bytes.
    fn compile_routed(source: &str, func: &str) -> Vec<u8> {
        let (wasm, routed) = compile(source).unwrap_or_else(|e| panic!("compile failed: {e}"));
        assert!(
            routed.iter().any(|f| f == func),
            "`{func}` was not emitted through HIR (routed: {routed:?})"
        );
        wasm
    }

    fn try_run(wasm: &[u8], func: &str, args: &[Val]) -> Result<String, String> {
        let mut module = WasmRuntime::new()
            .expect("runtime")
            .load(wasm)
            .unwrap_or_else(|e| panic!("emitted WASM is invalid: {}", e.message));
        let result = module.call(func, args).map_err(|e| e.message)?;
        Ok(match result.first() {
            Some(Val::I64(v)) => format!("i64:{v}"),
            Some(Val::I32(v)) => format!("i32:{v}"),
            Some(Val::F64(bits)) => format!("f64:{}", f64::from_bits(*bits)),
            Some(other) => format!("{other:?}"),
            None => "void".to_string(),
        })
    }

    fn run(wasm: &[u8], func: &str, args: &[Val]) -> String {
        try_run(wasm, func, args).unwrap_or_else(|e| panic!("call {func} failed: {e}"))
    }

    // lists

    #[test]
    fn list_declare_index_and_len() {
        let source = r#"
    fun pick(k: i64) -> i64 {
        let xs = [10, 20, 30]
        return xs[k] + xs.len()
    }
    "#;
        let wasm = compile_routed(source, "pick");
        assert_eq!(run(&wasm, "pick", &[i(0)]), "i64:13");
        assert_eq!(run(&wasm, "pick", &[i(2)]), "i64:33");
    }

    #[test]
    fn list_of_floats_and_bools() {
        let source = r#"
    fun fsel(k: i64) -> f64 {
        let fs = [1.5, 2.25]
        let flags = [false, true]
        if flags[k] {
            return fs[k] * 2.0
        }
        return fs[k]
    }
    "#;
        let wasm = compile_routed(source, "fsel");
        assert_eq!(run(&wasm, "fsel", &[i(0)]), "f64:1.5");
        assert_eq!(run(&wasm, "fsel", &[i(1)]), "f64:4.5");
    }

    #[test]
    fn list_index_out_of_bounds_traps() {
        let source = r#"
    fun oob(k: i64) -> i64 {
        let xs = [1, 2, 3]
        return xs[k]
    }
    "#;
        let wasm = compile_routed(source, "oob");
        assert_eq!(run(&wasm, "oob", &[i(2)]), "i64:3");
        assert!(
            try_run(&wasm, "oob", &[i(3)]).is_err(),
            "index == len must trap"
        );
        assert!(
            try_run(&wasm, "oob", &[i(-1)]).is_err(),
            "negative index must trap"
        );
    }

    #[test]
    fn list_values_alias_the_same_header() {
        let source = r#"
    fun alias() -> i64 {
        let xs = [4, 5]
        let ys = xs
        xs = [7, 8, 9]
        return ys[1] * 100 + xs.len()
    }
    "#;
        let wasm = compile_routed(source, "alias");
        assert_eq!(run(&wasm, "alias", &[]), "i64:503");
    }

    #[test]
    fn heap_exhaustion_traps_instead_of_writing_to_null() {
        // Each iteration allocates a header (8 B) + 3 × i64 (24 B). 10_000
        // iterations need ~320 KB; the single-page heap must run out and trap.
        let source = r#"
    fun churn(n: i64) -> i64 {
        let total = 0
        let k = 0
        while k < n {
            let xs = [k, k, k]
            total = total + xs[0]
            k = k + 1
        }
        return total
    }
    "#;
        let wasm = compile_routed(source, "churn");
        assert_eq!(run(&wasm, "churn", &[i(4)]), "i64:6");
        assert!(try_run(&wasm, "churn", &[i(10_000)]).is_err());
    }

    #[test]
    fn mixed_element_list_is_not_emitted() {
        let source = "fun mixed() -> i64 {\n let xs = [1, 2.0]\n return 0\n}\n";
        // The HIR emitter rejects it and the AST emitter has no list support, so
        // compilation fails rather than producing a miscompiled list.
        assert!(compile(source).is_err());
    }

    // tuples

    #[test]
    fn tuple_declare_and_access() {
        let source = r#"
    fun tup(a: i64) -> i64 {
        let t = (a, 2.5, a * 3)
        return t.0 + t.2
    }
    "#;
        let wasm = compile_routed(source, "tup");
        assert_eq!(run(&wasm, "tup", &[i(5)]), "i64:20");
    }

    #[test]
    fn tuple_with_mixed_scalars() {
        let source = r#"
    fun tmix(flag: bool) -> f64 {
        let t = (flag, 1.25, 7)
        if t.0 {
            return t.1 * 4.0
        }
        return t.1
    }
    "#;
        let wasm = compile_routed(source, "tmix");
        assert_eq!(run(&wasm, "tmix", &[Val::I32(1)]), "f64:5");
        assert_eq!(run(&wasm, "tmix", &[Val::I32(0)]), "f64:1.25");
    }

    #[test]
    fn tuple_reassign_same_shape() {
        let source = r#"
    fun swap(a: i64, b: i64) -> i64 {
        let t = (a, b)
        t = (t.1, t.0)
        return t.0 * 10 + t.1
    }
    "#;
        let wasm = compile_routed(source, "swap");
        assert_eq!(run(&wasm, "swap", &[i(1), i(2)]), "i64:21");
    }

    #[test]
    fn tuple_field_out_of_range_is_not_emitted() {
        let source = "fun bad() -> i64 {\n let t = (1, 2)\n return t.2\n}\n";
        assert!(compile(source).is_err());
    }

    #[test]
    fn nested_collections_are_not_emitted() {
        // Nested collections are deferred: the HIR emitter rejects them.
        let source = "fun nested() -> i64 {\n let t = ([1, 2], 3)\n return t.1\n}\n";
        assert!(compile(source).is_err());
        let source = "fun nested2() -> i64 {\n let xs = [(1, 2)]\n return 0\n}\n";
        assert!(compile(source).is_err());
    }

    // for-in-list

    #[test]
    fn for_in_list_sums_every_element() {
        let source = r#"
    fun total() -> i64 {
        let xs = [3, 4, 5, 6]
        let s = 0
        for x in xs {
            s = s + x
        }
        return s
    }
    "#;
        let wasm = compile_routed(source, "total");
        assert_eq!(run(&wasm, "total", &[]), "i64:18");
    }

    #[test]
    fn for_in_list_literal_with_continue_and_break() {
        let source = r#"
    fun walk(stop: i64) -> i64 {
        let s = 0
        for x in [1, 2, 3, 4, 5, 6] {
            if x == stop {
                break
            }
            if x % 2 == 0 {
                continue
            }
            s = s + x
        }
        return s
    }
    "#;
        let wasm = compile_routed(source, "walk");
        // odd elements before `stop`: 1 + 3 + 5
        assert_eq!(run(&wasm, "walk", &[i(100)]), "i64:9");
        assert_eq!(run(&wasm, "walk", &[i(4)]), "i64:4");
        assert_eq!(run(&wasm, "walk", &[i(1)]), "i64:0");
    }

    #[test]
    fn nested_for_in_lists() {
        let source = r#"
    fun grid() -> f64 {
        let rows = [1.0, 2.0]
        let cols = [10.0, 20.0, 30.0]
        let acc = 0.0
        for r in rows {
            for c in cols {
                acc = acc + r * c
            }
        }
        return acc
    }
    "#;
        let wasm = compile_routed(source, "grid");
        assert_eq!(run(&wasm, "grid", &[]), "f64:180");
    }
}

// ============================================
// HIR → WASM differential tests
// ============================================

/// Differential oracle for the HIR function-body emitter.
///
/// `compile_file` routes free functions (no gene context) through
/// `src/wasm/hir_emit.rs`; `with_hir_emitter(false)` forces the AST emitter.
/// Every fixture is compiled both ways and must execute to the same results,
/// and to the pinned expected value (so a bug shared by both paths still fails).
mod hir_differential {
    use metadol::parse_dol_file;
    use metadol::wasm::{WasmCompiler, WasmRuntime};
    use wasmtime::Val;

    struct Fixture {
        source: &'static str,
        func: &'static str,
        /// (arguments, expected result rendered with `{:?}`)
        calls: Vec<(Vec<Val>, &'static str)>,
    }

    fn i(v: i64) -> Val {
        Val::I64(v)
    }

    fn f(v: f64) -> Val {
        Val::F64(v.to_bits())
    }

    fn compile(source: &str, hir: bool) -> (Vec<u8>, Vec<String>) {
        let file = parse_dol_file(source).expect("parse");
        let mut compiler = WasmCompiler::new().with_hir_emitter(hir);
        let wasm = compiler
            .compile_file(&file)
            .unwrap_or_else(|e| panic!("compile (hir={hir}) failed: {}", e.message));
        (wasm, compiler.hir_routed_functions().to_vec())
    }

    fn run(wasm: &[u8], func: &str, args: &[Val]) -> String {
        let mut module = WasmRuntime::new()
            .expect("runtime")
            .load(wasm)
            .unwrap_or_else(|e| panic!("emitted WASM is invalid: {}", e.message));
        let result = module
            .call(func, args)
            .unwrap_or_else(|e| panic!("call {func} failed: {}", e.message));
        match result.first() {
            Some(Val::I64(v)) => format!("i64:{v}"),
            Some(Val::I32(v)) => format!("i32:{v}"),
            Some(Val::F64(bits)) => format!("f64:{}", f64::from_bits(*bits)),
            Some(other) => format!("{other:?}"),
            None => "void".to_string(),
        }
    }

    fn fixtures() -> Vec<Fixture> {
        vec![
            Fixture {
                source: "fun add(a: i64, b: i64) -> i64 {\n    return a + b\n}\n",
                func: "add",
                calls: vec![(vec![i(5), i(3)], "i64:8")],
            },
            Fixture {
                source: r#"
fun max(a: i64, b: i64) -> i64 {
    if a > b {
        return a
    }
    return b
}
"#,
                func: "max",
                calls: vec![(vec![i(10), i(5)], "i64:10"), (vec![i(3), i(7)], "i64:7")],
            },
            Fixture {
                source: r#"
fun test_while_sum(n: i64) -> i64 {
    let total: i64 = 0
    let i: i64 = 0
    while i < n {
        total = total + i
        i = i + 1
    }
    return total
}
"#,
                func: "test_while_sum",
                calls: vec![
                    (vec![i(5)], "i64:10"),
                    (vec![i(1)], "i64:0"),
                    (vec![i(0)], "i64:0"),
                ],
            },
            Fixture {
                source: r#"
fun sum_to(n: i64) -> i64 {
    let result = 0
    let i = 0
    while i <= n {
        result = result + i
        i = i + 1
    }
    return result
}
"#,
                func: "sum_to",
                calls: vec![(vec![i(5)], "i64:15"), (vec![i(100)], "i64:5050")],
            },
            Fixture {
                source: r#"
fun test_loop_break(target: i64) -> i64 {
    let counter: i64 = 0
    loop {
        counter = counter + 1
        if counter >= target {
            break
        }
    }
    return counter
}
"#,
                func: "test_loop_break",
                calls: vec![(vec![i(5)], "i64:5"), (vec![i(1)], "i64:1")],
            },
            Fixture {
                source: r#"
fun test_reassign(x: i64) -> i64 {
    let a: i64 = x
    a = a + 10
    a = a * 2
    return a
}
"#,
                func: "test_reassign",
                calls: vec![(vec![i(5)], "i64:30")],
            },
            Fixture {
                source: r#"
fun sign(x: i64) -> i64 {
    if x > 0 {
        return 1
    }
    if x < 0 {
        return -1
    }
    return 0
}
"#,
                func: "sign",
                calls: vec![
                    (vec![i(5)], "i64:1"),
                    (vec![i(-7)], "i64:-1"),
                    (vec![i(0)], "i64:0"),
                ],
            },
            Fixture {
                source:
                    "fun subtract_via_negation(a: i64, b: i64) -> i64 {\n    return a + -b\n}\n",
                func: "subtract_via_negation",
                calls: vec![(vec![i(10), i(3)], "i64:7")],
            },
            Fixture {
                source: r#"
fun invert(x: i64) -> i64 {
    if !(x != 0) {
        return 1
    }
    return 0
}
"#,
                func: "invert",
                calls: vec![(vec![i(0)], "i64:1"), (vec![i(42)], "i64:0")],
            },
            Fixture {
                source: r#"
fun is_even(x: i64) -> i64 {
    if x % 2 == 0 {
        return 1
    }
    return 0
}
"#,
                func: "is_even",
                calls: vec![(vec![i(4)], "i64:1"), (vec![i(7)], "i64:0")],
            },
            Fixture {
                source: "fun divide(a: i64, b: i64) -> i64 {\n    return a / b\n}\n",
                func: "divide",
                calls: vec![(vec![i(42), i(6)], "i64:7")],
            },
            Fixture {
                source: r#"
fun both_positive(a: i64, b: i64) -> i64 {
    if a > 0 && b > 0 {
        return 1
    }
    return 0
}
"#,
                func: "both_positive",
                calls: vec![(vec![i(5), i(3)], "i64:1"), (vec![i(5), i(-3)], "i64:0")],
            },
            Fixture {
                source: r#"
fun either_positive(a: i64, b: i64) -> i64 {
    if a > 0 || b > 0 {
        return 1
    }
    return 0
}
"#,
                func: "either_positive",
                calls: vec![(vec![i(-5), i(3)], "i64:1"), (vec![i(-5), i(-3)], "i64:0")],
            },
            Fixture {
                source: r#"
fun cmp(a: i64, b: i64) -> i64 {
    let r: i64 = 0
    if a <= b {
        r = r + 1
    }
    if a >= b {
        r = r + 10
    }
    if a != b {
        r = r + 100
    }
    return r
}
"#,
                func: "cmp",
                calls: vec![
                    (vec![i(5), i(5)], "i64:11"),
                    (vec![i(4), i(5)], "i64:101"),
                    (vec![i(6), i(5)], "i64:110"),
                ],
            },
            Fixture {
                // Nested loops with `continue` and `break`: loops must iterate
                // (sum over odd i in 1..=n of i).
                source: r#"
fun odd_triangle(n: i64) -> i64 {
    let count: i64 = 0
    let i: i64 = 0
    while i < n {
        i = i + 1
        if i % 2 == 0 {
            continue
        }
        let j: i64 = 0
        loop {
            j = j + 1
            if j > i {
                break
            }
            count = count + 1
        }
    }
    return count
}
"#,
                func: "odd_triangle",
                calls: vec![
                    (vec![i(5)], "i64:9"),
                    (vec![i(6)], "i64:9"),
                    (vec![i(0)], "i64:0"),
                ],
            },
            Fixture {
                source: r#"
fun square(x: i64) -> i64 {
    return x * x
}

fun sum_squares(n: i64) -> i64 {
    let total: i64 = 0
    let i: i64 = 1
    while i <= n {
        total = total + square(i)
        i = i + 1
    }
    return total
}
"#,
                func: "sum_squares",
                calls: vec![(vec![i(3)], "i64:14"), (vec![i(10)], "i64:385")],
            },
            Fixture {
                source: r#"
fun fib(n: i64) -> i64 {
    if n < 2 {
        return n
    }
    return fib(n - 1) + fib(n - 2)
}
"#,
                func: "fib",
                calls: vec![(vec![i(10)], "i64:55"), (vec![i(1)], "i64:1")],
            },
            Fixture {
                source: r#"
fun gcd(a: i64, b: i64) -> i64 {
    let x: i64 = a
    let y: i64 = b
    while y != 0 {
        let t: i64 = y
        y = x % y
        x = t
    }
    return x
}
"#,
                func: "gcd",
                calls: vec![(vec![i(48), i(18)], "i64:6"), (vec![i(17), i(5)], "i64:1")],
            },
            Fixture {
                source: r#"
fun pick(c: i64, a: i64, b: i64) -> i64 {
    if c > 0 { a } else { b }
}
"#,
                func: "pick",
                calls: vec![
                    (vec![i(1), i(7), i(9)], "i64:7"),
                    (vec![i(0), i(7), i(9)], "i64:9"),
                ],
            },
            Fixture {
                source: "fun scale(x: f64, k: f64) -> f64 {\n    return x * k + 0.5\n}\n",
                func: "scale",
                calls: vec![(vec![f(1.5), f(2.0)], "f64:3.5")],
            },
        ]
    }

    #[test]
    fn hir_emitter_matches_ast_emitter_on_shared_fixtures() {
        for fx in fixtures() {
            let (ast_wasm, ast_routed) = compile(fx.source, false);
            let (hir_wasm, hir_routed) = compile(fx.source, true);

            assert!(
                ast_routed.is_empty(),
                "{}: with_hir_emitter(false) must not route through HIR",
                fx.func
            );
            assert!(
                hir_routed.iter().any(|n| n == fx.func),
                "{}: expected HIR routing, got {:?}",
                fx.func,
                hir_routed
            );

            for (args, expected) in &fx.calls {
                let ast = run(&ast_wasm, fx.func, args);
                let hir = run(&hir_wasm, fx.func, args);
                assert_eq!(hir, ast, "{}{:?}: HIR != AST", fx.func, args);
                assert_eq!(hir, *expected, "{}{:?}: wrong result", fx.func, args);
            }
        }
    }

    /// Gene methods stay on the AST emitter; the free functions around them
    /// are emitted through HIR.
    #[test]
    fn gene_methods_stay_on_ast_emitter() {
        let source = r#"
gen Counter {
    value: i64

    fun get() -> i64 {
        return value
    }
}

fun classify(x: i64) -> i64 {
    match x {
        0 => 100,
        _ => 300,
    }
}

fun sum_range(n: i64) -> i64 {
    let total: i64 = 0
    for i in 0..n {
        total = total + i
    }
    return total
}

fun greet() -> string {
    return "hi"
}

fun double(x: i64) -> i64 {
    return x * 2
}
"#;
        let (wasm, routed) = compile(source, true);
        assert_eq!(routed, ["classify", "sum_range", "greet", "double"]);
        assert_eq!(run(&wasm, "classify", &[i(0)]), "i64:100");
        assert_eq!(run(&wasm, "sum_range", &[i(5)]), "i64:10");
        assert_eq!(run(&wasm, "double", &[i(21)]), "i64:42");
    }

    /// Lambdas exist only on the HIR path (the AST emitter rejects them), so
    /// these are HIR-only: each fixture must route every function through HIR
    /// and produce the pinned result.
    fn assert_hir_lambda(source: &str, routed: &[&str], func: &str, calls: &[(Vec<Val>, &str)]) {
        let (wasm, hir_routed) = compile(source, true);
        for name in routed {
            assert!(
                hir_routed.iter().any(|n| n == name),
                "{name}: expected HIR routing, got {hir_routed:?}"
            );
        }
        for (args, expected) in calls {
            assert_eq!(run(&wasm, func, args), *expected, "{func}{args:?}");
        }
    }

    #[test]
    fn non_capturing_lambda_called_indirectly() {
        let source = r#"
fun apply_double(x: i64) -> i64 {
    let f = |y: i64| -> i64 { y * 2 }
    let g = |a: i64, b: i64| a - b
    return g(f(x), f(1))
}
"#;
        assert_hir_lambda(
            source,
            &["apply_double"],
            "apply_double",
            &[(vec![i(5)], "i64:8"), (vec![i(0)], "i64:-2")],
        );
    }

    #[test]
    fn lambda_passed_to_higher_order_function() {
        let source = r#"
fun twice(g: (i64) -> i64, x: i64) -> i64 {
    return g(g(x))
}

fun use_twice(x: i64) -> i64 {
    return twice(|y: i64| -> i64 { y + 3 }, x) + twice(|y: i64| y * y, 2)
}
"#;
        assert_hir_lambda(
            source,
            &["twice", "use_twice"],
            "use_twice",
            &[(vec![i(1)], "i64:23"), (vec![i(10)], "i64:32")],
        );
    }

    #[test]
    fn capturing_closure() {
        let source = r#"
fun scaled_sum(x: i64, k: i64) -> i64 {
    let offset = k * 10
    let add = |y: i64| -> i64 { y + offset + x }
    return add(1) + add(2)
}
"#;
        assert_hir_lambda(
            source,
            &["scaled_sum"],
            "scaled_sum",
            &[(vec![i(5), i(1)], "i64:33"), (vec![i(0), i(0)], "i64:3")],
        );
    }

    /// A closure capturing another closure, and a capturing lambda lifted
    /// from inside a lambda body (captures resolve through the middle lambda).
    #[test]
    fn nested_closures() {
        let source = r#"
fun nested(x: i64, a: i64, b: i64) -> i64 {
    let f = |y: i64| y + a
    let g = |y: i64| -> i64 {
        let h = |z: i64| z * b
        h(f(y))
    }
    return g(x)
}
"#;
        assert_hir_lambda(
            source,
            &["nested"],
            "nested",
            &[
                (vec![i(1), i(2), i(3)], "i64:9"),
                (vec![i(0), i(0), i(7)], "i64:0"),
            ],
        );
    }

    #[test]
    fn closure_escapes_its_defining_function() {
        let source = r#"
fun make_adder(n: i64) -> (i64) -> i64 {
    return |y: i64| y + n
}

fun use_adders(x: i64) -> i64 {
    let add10 = make_adder(10)
    let add100 = make_adder(100)
    return add10(x) + add100(x)
}
"#;
        assert_hir_lambda(
            source,
            &["make_adder", "use_adders"],
            "use_adders",
            &[(vec![i(1)], "i64:112")],
        );
    }

    /// Lambdas and collections together: closures capture a list and a tuple
    /// (including the fused `xs.len` / `t.1` names), a lambda builds a tuple,
    /// and a closure is called inside `for x in xs`.
    #[test]
    fn closures_over_collections() {
        let source = r#"
fun mix(k: i64) -> i64 {
    let xs = [1, 2, 3]
    let t = (10, 20)
    let at = |j: i64| xs[j] * k + xs.len()
    let second = |j: i64| t.1 + j
    let pair = |j: i64| (j, j * 2)
    let p = pair(4)
    let total: i64 = 0
    for x in xs {
        total = total + second(x)
    }
    return at(2) + total + p.1
}
"#;
        // at(2) = 3k + 3; total = 21 + 22 + 23 = 66; p.1 = 8
        assert_hir_lambda(
            source,
            &["mix"],
            "mix",
            &[(vec![i(1)], "i64:80"), (vec![i(2)], "i64:83")],
        );
    }
}

// ============================================
// Allocation failure is a defined failure (RFC 0.2.2 §6.5, B1/B2)
// ============================================

/// The bump allocator returns 0 for any request whose aligned end exceeds
/// HEAP_END or wraps 2^32, leaves HEAP_BASE unchanged on failure, and every
/// compiler-generated allocation traps on a null result instead of writing
/// through address 0.
mod allocation_failure {
    use metadol::parse_dol_file;
    use metadol::wasm::alloc::BumpAllocator;
    use metadol::wasm::WasmCompiler;
    use wasmtime::{Engine, Extern, Instance, Linker, Module, Store, Val};

    const HEAP_START: u32 = 1024;
    const HEAP_END: u32 = 65536;

    /// A module with only the bump allocator, exporting `alloc` and the
    /// HEAP_BASE global.
    struct Alloc {
        store: Store<()>,
        inst: Instance,
    }

    impl Alloc {
        fn new(heap_start: u32, heap_end: u32) -> Self {
            use wasm_encoder::{
                CodeSection, ExportKind, ExportSection, FunctionSection, Module as WModule,
                TypeSection,
            };
            let mut m = WModule::new();
            let mut types = TypeSection::new();
            let (params, results) = BumpAllocator::alloc_type_signature();
            types.function(params, results);
            m.section(&types);
            let mut funcs = FunctionSection::new();
            funcs.function(0);
            m.section(&funcs);
            BumpAllocator::emit_memory_section(&mut m, 1);
            BumpAllocator::emit_globals_with_end(&mut m, heap_start, heap_end);
            let mut exports = ExportSection::new();
            exports.export("alloc", ExportKind::Func, 0);
            exports.export("heap_base", ExportKind::Global, 0);
            m.section(&exports);
            let mut code = CodeSection::new();
            code.function(&BumpAllocator::build_alloc_function());
            m.section(&code);

            let engine = Engine::default();
            let module = Module::new(&engine, m.finish()).expect("valid allocator module");
            let mut store = Store::new(&engine, ());
            let inst = Instance::new(&mut store, &module, &[]).expect("instantiate");
            Self { store, inst }
        }

        fn alloc(&mut self, size: u32, align: u32) -> u32 {
            let f = self
                .inst
                .get_typed_func::<(i32, i32), i32>(&mut self.store, "alloc")
                .unwrap();
            f.call(&mut self.store, (size as i32, align as i32))
                .expect("alloc never traps") as u32
        }

        fn heap_base(&mut self) -> u32 {
            let Some(Extern::Global(g)) = self.inst.get_export(&mut self.store, "heap_base") else {
                panic!("no heap_base export")
            };
            g.get(&mut self.store).unwrap_i32() as u32
        }
    }

    #[test]
    fn alloc_exactly_at_limit_succeeds_and_one_byte_over_returns_null() {
        let mut a = Alloc::new(HEAP_START, HEAP_END);
        assert_eq!(a.alloc(HEAP_END - HEAP_START + 1, 1), 0, "one byte over");
        assert_eq!(a.heap_base(), HEAP_START);
        assert_eq!(a.alloc(HEAP_END - HEAP_START, 1), HEAP_START, "exact fit");
        assert_eq!(a.heap_base(), HEAP_END);
        assert_eq!(a.alloc(1, 1), 0);
        assert_eq!(a.heap_base(), HEAP_END);
    }

    #[test]
    fn huge_size_returns_null_and_leaves_heap_base() {
        let mut a = Alloc::new(HEAP_START, HEAP_END);
        assert_eq!(a.alloc(64, 8), 1024);
        // 1088 + (2^32 - 64) wraps to 1024, which is below HEAP_END.
        assert_eq!(a.alloc(u32::MAX - 63, 8), 0);
        assert_eq!(a.heap_base(), 1088, "HEAP_BASE must not move on failure");
        for size in [u32::MAX, u32::MAX - 1087, 1 << 31] {
            assert_eq!(a.alloc(size, 8), 0, "size {size:#x}");
            assert_eq!(a.heap_base(), 1088, "size {size:#x}");
        }
    }

    #[test]
    fn alignment_induced_wrap_returns_null() {
        // Cursor near 2^32: (2^32 - 3) + 7 wraps during the align-up.
        let mut a = Alloc::new(u32::MAX - 2, u32::MAX);
        assert_eq!(a.alloc(16, 8), 0);
        assert_eq!(a.heap_base(), u32::MAX - 2);
        // A huge alignment wraps the align-up from an ordinary cursor.
        let mut b = Alloc::new(HEAP_START, HEAP_END);
        assert_eq!(b.alloc(8, 1 << 31), 0);
        assert_eq!(b.alloc(8, u32::MAX), 0);
        assert_eq!(b.heap_base(), HEAP_START);
    }

    #[test]
    fn small_alloc_after_failed_huge_alloc_does_not_overlap() {
        let mut a = Alloc::new(HEAP_START, HEAP_END);
        let first = a.alloc(64, 8);
        assert_eq!(first, 1024);
        assert_eq!(a.alloc(u32::MAX - 63, 8), 0);
        let next = a.alloc(8, 8);
        assert_eq!(next, first + 64, "next allocation follows the live one");
        assert_eq!(a.heap_base(), first + 72);
    }

    /// Compile and instantiate a source that declares `host_log`, so its
    /// string literal lands in the data segment at address 0.
    fn instantiate_with_string(src: &str) -> (Store<()>, Instance) {
        let file = parse_dol_file(src).expect("parse");
        let wasm = WasmCompiler::new().compile_file(&file).expect("compile");
        let engine = Engine::default();
        let module = Module::new(&engine, &wasm).expect("valid module");
        let mut linker = Linker::new(&engine);
        linker
            .func_wrap("vudo", "host_log", |_: i32, _: i32, _: i32| -> i32 { 0 })
            .unwrap();
        let mut store = Store::new(&engine, ());
        let inst = linker.instantiate(&mut store, &module).unwrap();
        (store, inst)
    }

    const STRING_DATA: &[u8] = b"static string data";

    /// Calls `name` until it traps; returns the number of successful calls
    /// and the trap message. Panics if a call returns a null pointer.
    fn call_until_trap(
        store: &mut Store<()>,
        inst: &Instance,
        name: &str,
        args: &[Val],
        has_result: bool,
    ) -> (usize, String) {
        let f = inst.get_func(&mut *store, name).unwrap();
        let mut out = [Val::I64(0)];
        let n = usize::from(has_result);
        for ok in 0..100_000 {
            match f.call(&mut *store, args, &mut out[..n]) {
                Ok(()) => {
                    if let Val::I32(p) = out[0] {
                        assert_ne!(p, 0, "`{name}` returned a null pointer");
                    }
                }
                Err(e) => return (ok, format!("{e:?}")),
            }
        }
        panic!("`{name}` never trapped");
    }

    #[test]
    fn gene_constructor_traps_on_exhaustion_without_writing_address_zero() {
        let src = "gen Point { x: i64\n y: i64 }\n\
                   sex fun host_log(level: i64, msg: string) -> i64\n\
                   sex fun hello() -> i64 { return host_log(1, \"static string data\") }";
        let (mut s, i) = instantiate_with_string(src);
        let mem = i.get_memory(&mut s, "memory").unwrap();
        let before = mem.data(&s)[0..64].to_vec();
        assert_eq!(&before[4..4 + STRING_DATA.len()], STRING_DATA);

        let args = [Val::I64(-1), Val::I64(-1)];
        let (ok, err) = call_until_trap(&mut s, &i, "new_Point", &args, true);
        // A module with records reserves the record stack (ADR-021) after
        // its 24 bytes of string data, so the heap starts after it.
        let heap_start = 24 + metadol::wasm::RECORD_STACK_BYTES;
        assert_eq!(ok, (HEAP_END - heap_start) as usize / 16);
        assert!(err.contains("unreachable"), "{err}");
        // Calling again after exhaustion traps again and still writes nothing.
        let (ok, _) = call_until_trap(&mut s, &i, "new_Point", &args, true);
        assert_eq!(ok, 0);
        assert_eq!(&mem.data(&s)[0..64], &before[..], "string data clobbered");
    }

    #[test]
    fn struct_literal_traps_on_record_stack_overflow_without_writing_address_zero() {
        // A struct literal is a value on the record stack (ADR-021): a call
        // frees it when it returns, so only nesting can exhaust the stack.
        let src = "gen Point { x: i64\n y: i64 }\n\
                   sex fun host_log(level: i64, msg: string) -> i64\n\
                   sex fun hello() -> i64 { return host_log(1, \"static string data\") }\n\
                   fun f() -> i64 { let p = Point { x: -1, y: -1 }\n return p.x }\n\
                   fun deep(n: i64) -> i64 { let p = Point { x: n, y: n }\n if n == 0 { return 0 }\n return deep(n - 1) + p.x - p.y }";
        let (mut s, i) = instantiate_with_string(src);
        let mem = i.get_memory(&mut s, "memory").unwrap();
        let before = mem.data(&s)[0..64].to_vec();
        assert_eq!(&before[4..4 + STRING_DATA.len()], STRING_DATA);

        // Called again and again, a literal never runs out.
        let f = i.get_typed_func::<(), i64>(&mut s, "f").unwrap();
        for _ in 0..100_000 {
            assert_eq!(f.call(&mut s, ()).unwrap(), -1);
        }
        // 16 KiB of record stack holds 1,024 nested 16-byte Points.
        let deep = i.get_typed_func::<i64, i64>(&mut s, "deep").unwrap();
        assert_eq!(deep.call(&mut s, 1000).unwrap(), 0);
        let err = format!("{:?}", deep.call(&mut s, 5000).unwrap_err());
        assert!(err.contains("unreachable"), "{err}");
        // The string data (and address 0) are untouched; the record stack
        // starts at byte 24.
        assert_eq!(&mem.data(&s)[0..24], &before[..24], "string data clobbered");
    }
}

// ============================================
// Exact i32 at the ABI boundary (RFC 0004 D2 item 2)
// ============================================

/// A DOL `i32` param or result is an exact WASM `i32` in the exported
/// signature, on both emitters. Inside the module DOL integers stay i64; the
/// export adapter sign-extends `i32` params and wraps `i32` results.
mod exact_i32_boundary {
    use metadol::parse_dol_file;
    use metadol::wasm::WasmCompiler;
    use wasmtime::{Engine, ExternType, Instance, Module, Store};

    const SRC: &str = r#"
sex var COUNT: i64 = 0

fun w32(a: i32) -> i32 { return a + 1 }
fun twice(a: i32) -> i32 { return w32(a) * 2 }
fun mixed(a: i32, b: i64) -> i64 { return a as i64 + b }
sex fun init() -> i32 {
    COUNT = 0
    return 0
}
sex fun tick() -> i32 {
    COUNT = COUNT + 1
    return 0
}
sex fun count() -> i64 { return COUNT }
"#;

    fn build(hir: bool) -> Vec<u8> {
        let file = parse_dol_file(SRC).expect("parse");
        WasmCompiler::new()
            .with_hir_emitter(hir)
            .compile_file(&file)
            .expect("compile")
    }

    fn sig(module: &Module, name: &str) -> (Vec<String>, Vec<String>) {
        let Some(ExternType::Func(f)) = module.get_export(name) else {
            panic!("no export `{name}`")
        };
        (
            f.params().map(|t| t.to_string()).collect(),
            f.results().map(|t| t.to_string()).collect(),
        )
    }

    fn check(hir: bool) {
        let engine = Engine::default();
        let module = Module::new(&engine, build(hir)).expect("valid module");
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(sig(&module, "w32"), (s(&["i32"]), s(&["i32"])));
        assert_eq!(sig(&module, "twice"), (s(&["i32"]), s(&["i32"])));
        assert_eq!(sig(&module, "mixed"), (s(&["i32", "i64"]), s(&["i64"])));
        assert_eq!(sig(&module, "init"), (s(&[]), s(&["i32"])));
        assert_eq!(sig(&module, "tick"), (s(&[]), s(&["i32"])));
        assert_eq!(sig(&module, "count"), (s(&[]), s(&["i64"])));

        let mut store = Store::new(&engine, ());
        let inst = Instance::new(&mut store, &module, &[]).unwrap();
        let w32 = inst.get_typed_func::<i32, i32>(&mut store, "w32").unwrap();
        assert_eq!(w32.call(&mut store, 41).unwrap(), 42);
        assert_eq!(w32.call(&mut store, -5).unwrap(), -4);
        // The result wraps to 32 bits at the boundary.
        assert_eq!(w32.call(&mut store, i32::MAX).unwrap(), i32::MIN);
        let twice = inst
            .get_typed_func::<i32, i32>(&mut store, "twice")
            .unwrap();
        assert_eq!(twice.call(&mut store, -3).unwrap(), -4);
        let mixed = inst
            .get_typed_func::<(i32, i64), i64>(&mut store, "mixed")
            .unwrap();
        assert_eq!(
            mixed.call(&mut store, (-1, 1 << 40)).unwrap(),
            (1 << 40) - 1
        );

        let init = inst.get_typed_func::<(), i32>(&mut store, "init").unwrap();
        let tick = inst.get_typed_func::<(), i32>(&mut store, "tick").unwrap();
        let count = inst.get_typed_func::<(), i64>(&mut store, "count").unwrap();
        assert_eq!(init.call(&mut store, ()).unwrap(), 0);
        for _ in 0..3 {
            assert_eq!(tick.call(&mut store, ()).unwrap(), 0);
        }
        assert_eq!(count.call(&mut store, ()).unwrap(), 3);
    }

    #[test]
    fn i32_exports_are_exact_on_hir() {
        check(true);
    }

    /// Since L1b the AST emitter refuses sized integers rather than not
    /// wrap them.
    #[test]
    fn i32_functions_are_refused_on_ast() {
        let file = parse_dol_file(SRC).expect("parse");
        let err = WasmCompiler::new()
            .with_hir_emitter(false)
            .compile_file(&file)
            .expect_err("i32 on the AST emitter");
        assert!(
            err.message.contains("only the HIR emitter"),
            "{}",
            err.message
        );
    }

    /// Gene methods still go through the AST emitter, which since L1b
    /// refuses sized integers rather than not wrap them; the reason names
    /// why the HIR emitter could not take the method.
    #[test]
    fn gene_method_with_i32_is_refused_until_methods_use_hir() {
        let src = "gen Acc { total: i64\n fun add(n: i32) -> i32 { return (total + n as i64) as i32 } }\n";
        let file = parse_dol_file(src).expect("parse");
        let err = WasmCompiler::new()
            .compile_file(&file)
            .expect_err("gene method with i32");
        assert!(
            err.message.contains("only the HIR emitter"),
            "{}",
            err.message
        );
    }
}

// ============================================
// Raw memory intrinsics (RFC 0004 D2 item 3)
// ============================================

/// `mem_load_*` / `mem_store_*` read and write little-endian values at an
/// address; `mem_alloc` takes a buffer from the bump heap (0 on failure).
/// Addresses are DOL integers and must lie in `[0, 2^31)` (§10.4), else the
/// access traps instead of wrapping to another address.
mod memory_intrinsics {
    use metadol::parse_dol_file;
    use metadol::wasm::WasmCompiler;
    use wasmtime::{Engine, Instance, Module, Store, TypedFunc};

    const SRC: &str = r#"
fun fill(p: i64) -> i64 {
    mem_store_i64(p, -2)
    mem_store_i32(p + 8, 4294967295)
    mem_store_u8(p + 12, 511)
    mem_store_u8(p + 13, 7)
    mem_store_f32(p + 16, 1.5)
    mem_store_f32(p + 20, 3)
    return mem_load_i64(p) + mem_load_i32(p + 8) * 10 + mem_load_u8(p + 12) * 100
}
fun load_f32(p: i64) -> f64 {
    let v: f64 = mem_load_f32(p)
    return v * 2.0
}
fun load_i64(p: i64) -> i64 { return mem_load_i64(p) }
fun buf() -> i64 { return mem_alloc(64, 8) }
fun huge() -> i64 { return mem_alloc(1000000000, 8) }
"#;

    struct Run {
        store: Store<()>,
        inst: Instance,
    }

    impl Run {
        fn new(src: &str) -> (Run, Vec<String>) {
            let file = parse_dol_file(src).expect("parse");
            let mut compiler = WasmCompiler::new();
            let wasm = compiler.compile_file(&file).expect("compile");
            let routed = compiler.hir_routed_functions().to_vec();
            let engine = Engine::default();
            let module = Module::new(&engine, &wasm).expect("valid module");
            let mut store = Store::new(&engine, ());
            let inst = Instance::new(&mut store, &module, &[]).expect("instantiate");
            (Run { store, inst }, routed)
        }

        fn func<P: wasmtime::WasmParams, R: wasmtime::WasmResults>(
            &mut self,
            name: &str,
        ) -> TypedFunc<P, R> {
            self.inst.get_typed_func(&mut self.store, name).unwrap()
        }

        fn mem(&mut self) -> Vec<u8> {
            let m = self.inst.get_memory(&mut self.store, "memory").unwrap();
            m.data(&self.store).to_vec()
        }
    }

    /// An f64 survives memory bit for bit, so a world can keep f64 state and
    /// hash it. Storing as one type and loading as the other reinterprets.
    #[test]
    fn f64_round_trips_exactly() {
        let (mut r, _) = Run::new(
            r#"
fun bits(p: i64, x: f64) -> i64 {
    mem_store_f64(p, x)
    return mem_load_i64(p)
}
fun from_bits(p: i64, b: i64) -> f64 {
    mem_store_i64(p, b)
    return mem_load_f64(p)
}
fun three(p: i64) -> f64 {
    mem_store_f64(p, 3)
    return mem_load_f64(p) * 0.5
}
"#,
        );
        for x in [0.1, -0.0, 1e-310, f64::MAX, f64::INFINITY, -2.5] {
            let b = r.func::<(i64, f64), i64>("bits");
            assert_eq!(b.call(&mut r.store, (64, x)).unwrap(), x.to_bits() as i64);
            let f = r.func::<(i64, i64), f64>("from_bits");
            let y = f.call(&mut r.store, (64, x.to_bits() as i64)).unwrap();
            assert_eq!(y.to_bits(), x.to_bits());
        }
        let three = r.func::<i64, f64>("three");
        assert_eq!(three.call(&mut r.store, 64).unwrap(), 1.5);
    }

    #[test]
    fn float_built_ins_match_rust() {
        let (mut r, _) = Run::new(
            r#"
fun root(x: f64) -> f64 { return f64_sqrt(x) }
fun up(n: i64) -> f64 { return f64_from_i64(n) }
fun down(x: f64) -> i64 { return f64_to_i64(x * 2.0) }
"#,
        );
        for x in [2.0, 0.1, 1e300, 5e-324] {
            let f = r.func::<f64, f64>("root");
            assert_eq!(f.call(&mut r.store, x).unwrap(), x.sqrt());
        }
        for n in [0, -7, (1 << 53) + 1, i64::MIN, i64::MAX] {
            let f = r.func::<i64, f64>("up");
            assert_eq!(f.call(&mut r.store, n).unwrap(), n as f64);
        }
        for x in [1.9, -1.9, 0.0, 1e300, -1e300, f64::NAN] {
            let f = r.func::<f64, i64>("down");
            assert_eq!(f.call(&mut r.store, x).unwrap(), (x * 2.0) as i64);
        }
    }

    /// The type of `half(x)` and of a global is f64, wherever they stand.
    #[test]
    fn f64_calls_and_globals_work_in_arithmetic() {
        let (mut r, _) = Run::new(
            r#"
sex var SUM: f64 = 0.5
fun half(x: f64) -> f64 { return x * 0.5 }
sex fun add(x: f64) -> f64 {
    SUM = SUM + half(x) * 2.0
    return f64_sqrt(half(SUM) + half(SUM))
}
"#,
        );
        let add = r.func::<f64, f64>("add");
        assert_eq!(add.call(&mut r.store, 3.5).unwrap(), 2.0);
    }

    #[test]
    fn float_built_in_names_are_reserved_and_typed() {
        for (src, want) in [
            ("fun f64_sqrt(x: f64) -> f64 { return x }", "reserved float"),
            ("fun f(n: i64) -> f64 { return f64_sqrt(n) }", "cannot take"),
            (
                "fun f(x: f64) -> f64 { return f64_sqrt(x, x) }",
                "1 argument",
            ),
        ] {
            let file = parse_dol_file(src).expect("parse");
            let err = WasmCompiler::new().compile_file(&file).unwrap_err();
            assert!(err.to_string().contains(want), "{src}: {err}");
        }
    }

    #[test]
    fn loads_and_stores_round_trip_little_endian() {
        let (mut r, routed) = Run::new(SRC);
        assert!(routed.iter().any(|f| f == "fill"), "{routed:?}");
        let p = r.func::<(), i64>("buf").call(&mut r.store, ()).unwrap();
        assert!(p >= 1024 && p % 8 == 0, "{p}");
        let fill = r.func::<i64, i64>("fill");
        assert_eq!(fill.call(&mut r.store, p).unwrap(), -2 - 10 + 255 * 100);
        let p = p as usize;
        let mem = r.mem();
        assert_eq!(&mem[p..p + 8], &(-2i64).to_le_bytes());
        assert_eq!(&mem[p + 8..p + 12], &[0xFF; 4]);
        assert_eq!(&mem[p + 12..p + 14], &[0xFF, 7]);
        assert_eq!(&mem[p + 16..p + 20], &1.5f32.to_le_bytes());
        assert_eq!(&mem[p + 20..p + 24], &3.0f32.to_le_bytes());
        let load_f32 = r.func::<i64, f64>("load_f32");
        assert_eq!(load_f32.call(&mut r.store, p as i64 + 16).unwrap(), 3.0);
    }

    #[test]
    fn mem_alloc_bumps_and_returns_zero_when_exhausted() {
        let (mut r, _) = Run::new(SRC);
        let buf = r.func::<(), i64>("buf");
        let a = buf.call(&mut r.store, ()).unwrap();
        let b = buf.call(&mut r.store, ()).unwrap();
        assert_eq!(b, a + 64);
        let huge = r.func::<(), i64>("huge");
        assert_eq!(huge.call(&mut r.store, ()).unwrap(), 0);
        // A failed request leaves the heap usable.
        assert_eq!(buf.call(&mut r.store, ()).unwrap(), b + 64);
    }

    /// Negative oracle: an address outside `[0, 2^31)` traps; it never
    /// wraps onto a valid address such as 8.
    #[test]
    fn out_of_range_addresses_trap() {
        let (mut r, _) = Run::new(SRC);
        let load = r.func::<i64, i64>("load_i64");
        for addr in [(1i64 << 32) + 8, -8, 1 << 31] {
            let err = load.call(&mut r.store, addr).unwrap_err();
            assert!(
                format!("{err:?}").contains("unreachable"),
                "{addr}: {err:?}"
            );
        }
        // In range but past linear memory: the WASM bounds check traps.
        assert!(load.call(&mut r.store, 70_000).is_err());
        assert_eq!(load.call(&mut r.store, 2000).unwrap(), 0);
    }

    /// Negative oracle: intrinsic names are reserved.
    #[test]
    fn intrinsic_names_are_reserved_and_arity_checked() {
        for src in [
            "fun mem_load_i32(p: i64) -> i64 { return p }",
            "fun f(p: i64) -> i64 { return mem_load_i32(p, 1) }",
            "fun f(p: i64) -> i64 { return mem_alloc(8) }",
        ] {
            let file = parse_dol_file(src).expect("parse");
            let err = WasmCompiler::new().compile_file(&file).unwrap_err();
            assert!(err.message.contains("mem_"), "{src}: {}", err.message);
        }
    }
}

// ============================================
// Reserved static region and heap sizing (RFC 0004 D2 item 4, B3)
// ============================================

/// `mem_static("name", size, align)` reserves a zero-initialized buffer in a
/// static region between the string data and the heap, at a compile-time
/// address. The heap starts after both, and its end follows the configured
/// memory size (`with_memory_pages`).
mod static_region {
    use metadol::parse_dol_file;
    use metadol::wasm::WasmCompiler;
    use wasmtime::{Engine, ExternType, Instance, Module, Store};

    const SRC: &str = r#"
fun hash_ptr() -> i64 { return mem_static("state_hash", 32, 8) }
fun hash_ptr_again() -> i64 { return mem_static("state_hash", 32, 8) }
fun scratch_ptr() -> i64 { return mem_static("scratch", 100, 16) }
fun heap() -> i64 { return mem_alloc(8, 8) }
fun big() -> i64 { return mem_alloc(150000, 8) }
"#;

    fn compile(src: &str, pages: Option<u32>) -> Result<Vec<u8>, String> {
        let file = parse_dol_file(src).expect("parse");
        let mut c = WasmCompiler::new();
        if let Some(p) = pages {
            c = c.with_memory_pages(p);
        }
        c.compile_file(&file).map_err(|e| e.message)
    }

    fn run(wasm: &[u8]) -> (Store<()>, Instance) {
        let engine = Engine::default();
        let module = Module::new(&engine, wasm).expect("valid module");
        let mut store = Store::new(&engine, ());
        let inst = Instance::new(&mut store, &module, &[]).unwrap();
        (store, inst)
    }

    fn call(s: &mut Store<()>, i: &Instance, name: &str) -> i64 {
        let f = i.get_typed_func::<(), i64>(&mut *s, name).unwrap();
        f.call(&mut *s, ()).unwrap()
    }

    #[test]
    fn static_buffers_are_stable_disjoint_and_below_the_heap() {
        let (mut s, i) = run(&compile(SRC, None).unwrap());
        let h = call(&mut s, &i, "hash_ptr");
        assert_eq!(
            h,
            call(&mut s, &i, "hash_ptr_again"),
            "same name, same buffer"
        );
        let sc = call(&mut s, &i, "scratch_ptr");
        assert!(h > 0 && h % 8 == 0 && sc % 16 == 0, "{h} {sc}");
        assert!(h + 32 <= sc || sc + 100 <= h, "overlap: {h} {sc}");
        let heap = call(&mut s, &i, "heap");
        assert!(
            heap >= h + 32 && heap >= sc + 100,
            "heap {heap} overlaps statics"
        );
        let mem = i.get_memory(&mut s, "memory").unwrap();
        assert!(mem.data(&s)[h as usize..h as usize + 32]
            .iter()
            .all(|&b| b == 0));
        // One page by default: 150 000 bytes do not fit.
        assert_eq!(call(&mut s, &i, "big"), 0);
    }

    #[test]
    fn memory_pages_are_configurable_and_bound_the_heap() {
        let wasm = compile(SRC, Some(4)).unwrap();
        let engine = Engine::default();
        let module = Module::new(&engine, &wasm).unwrap();
        let Some(ExternType::Memory(m)) = module.get_export("memory") else {
            panic!("no memory export")
        };
        assert_eq!(m.minimum(), 4);
        let (mut s, i) = run(&wasm);
        let p = call(&mut s, &i, "big");
        assert!(p > 0 && p + 150_000 <= 4 * 65536, "{p}");
        assert_eq!(call(&mut s, &i, "big"), 0, "a second one does not fit");
    }

    /// B3: string data over 1 KiB, static buffers and the heap never overlap.
    #[test]
    fn heap_starts_after_large_string_data_and_statics() {
        let long = "x".repeat(3000);
        let src = format!(
            "sex fun host_log(level: i64, msg: string) -> i64\n\
             sex fun hello() -> i64 {{ return host_log(1, \"{long}\") }}\n\
             fun buf() -> i64 {{ return mem_static(\"buf\", 64, 8) }}\n\
             fun heap() -> i64 {{ return mem_alloc(8, 8) }}\n"
        );
        let wasm = compile(&src, None).unwrap();
        let engine = Engine::default();
        let module = Module::new(&engine, &wasm).unwrap();
        let mut linker = wasmtime::Linker::new(&engine);
        linker
            .func_wrap("vudo", "host_log", |_: i32, _: i32, _: i32| -> i32 { 0 })
            .unwrap();
        let mut s = Store::new(&engine, ());
        let i = linker.instantiate(&mut s, &module).unwrap();
        let buf = call(&mut s, &i, "buf");
        assert!(buf >= 4 + 3000, "static buffer {buf} inside string data");
        let heap = call(&mut s, &i, "heap");
        assert!(heap >= buf + 64, "heap {heap} inside static data");
    }

    /// Negative oracle: static data that does not fit is a compile error,
    /// never a silent overlap with the heap or memory end.
    #[test]
    fn oversized_static_region_is_a_compile_error() {
        let src = "fun f() -> i64 { return mem_static(\"big\", 70000, 8) }";
        let err = compile(src, None).unwrap_err();
        assert!(err.contains("page"), "{err}");
        assert!(compile(src, Some(2)).is_ok());
    }

    #[test]
    fn mem_static_arguments_must_be_literals_and_consistent() {
        for src in [
            "fun f(n: i64) -> i64 { return mem_static(\"a\", n, 8) }",
            "fun f() -> i64 { return mem_static(\"a\", 8, 3) }",
            "fun f() -> i64 { return mem_static(\"a\", 0, 8) }",
            "fun f() -> i64 { return mem_static(\"a\", 8, 8) + mem_static(\"a\", 16, 8) }",
        ] {
            let err = compile(src, None).unwrap_err();
            assert!(err.contains("mem_static"), "{src}: {err}");
        }
    }

    /// A `mem_static` call is laid out wherever it appears, also inside an
    /// `as` cast (Design Elixir, orrery_choir): the scan used to skip casts,
    /// so the function fell back to the old emitter.
    #[test]
    fn mem_static_inside_a_cast_is_laid_out() {
        let src = "fun narrow() -> i32 { return mem_static(\"c\", 8, 8) as i32 }\n\
                   fun wide() -> i64 { return mem_static(\"c\", 8, 8) }\n\
                   fun only_cast() -> i64 { return (mem_static(\"d\", 8, 8) as i32) as i64 }\n";
        let file = parse_dol_file(src).expect("parse");
        let mut c = WasmCompiler::new();
        let wasm = c.compile_file(&file).map_err(|e| e.message).unwrap();
        assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
        let (mut s, i) = run(&wasm);
        let narrow = i.get_typed_func::<(), i32>(&mut s, "narrow").unwrap();
        let c_at = call(&mut s, &i, "wide");
        assert!(c_at > 0);
        assert_eq!(i64::from(narrow.call(&mut s, ()).unwrap()), c_at);
        let d_at = call(&mut s, &i, "only_cast");
        assert!(d_at > 0 && d_at != c_at, "{c_at} {d_at}");
    }

    #[test]
    fn invalid_page_counts_are_rejected() {
        for pages in [0, 32769] {
            let err = compile("fun f() -> i64 { return 1 }", Some(pages)).unwrap_err();
            assert!(err.contains("pages"), "{pages}: {err}");
        }
    }
}

// ============================================
// Output validation (RFC 0004 D2 item 5, B7)
// ============================================

/// Every module the compiler returns as `Ok` validates. A source the
/// emitters lower incorrectly is an `Err`, never invalid bytes.
mod output_validation {
    use metadol::wasm::WasmCompiler;
    use metadol::{parse_dol_file, parse_file};

    /// B6 (a trailing if/else whose branches both `return`) on the AST
    /// emitter, which always handles gene methods.
    const IF_ELSE_RETURN: &str =
        "gen A {\n v: i64\n fun pick(c: bool) -> i64 {\n if c { return 1 } else { return 2 }\n }\n}\n";

    #[test]
    fn compile_file_rejects_an_invalid_module() {
        for hir in [true, false] {
            let file = parse_dol_file(IF_ELSE_RETURN).expect("parse");
            let err = WasmCompiler::new()
                .with_hir_emitter(hir)
                .compile_file(&file)
                .unwrap_err();
            assert!(
                err.message.contains("failed validation"),
                "hir={hir}: {}",
                err.message
            );
        }
    }

    /// B4 through the single-declaration `compile` path: f32 params on the
    /// AST emitter.
    #[test]
    fn compile_rejects_an_invalid_module() {
        let decl = parse_file("fun f(a: f32) -> f32 { return a + 1.5 }").expect("parse");
        let err = WasmCompiler::new().compile(&decl).unwrap_err();
        assert!(err.message.contains("failed validation"), "{}", err.message);
    }

    #[test]
    fn valid_modules_are_unchanged() {
        let file = parse_dol_file("fun add(a: i64, b: i64) -> i64 { return a + b }").unwrap();
        let wasm = WasmCompiler::new().compile_file(&file).unwrap();
        assert_eq!(&wasm[0..4], b"\0asm");
    }
}

// ============================================
// hello-dol world Spirit (RFC 0004 D2 exit oracle)
// ============================================

/// `worlds/spirits/hello-dol/hello.dol` compiles to exactly the committed
/// `hello.wasm`, which the native world host runs and pins
/// (`worlds/host/native/tests/spirit_hello_dol.rs`). Rebuild it with
/// `worlds/spirits/hello-dol/build.sh` when the compiler output changes.
mod hello_dol_world {
    use metadol::parse_dol_file;
    use metadol::wasm::WasmCompiler;
    use wasmtime::{Engine, ExternType, Module};

    const SOURCE: &str = include_str!("../worlds/spirits/hello-dol/hello.dol");
    const COMMITTED: &[u8] = include_bytes!("../worlds/spirits/hello-dol/hello.wasm");

    #[test]
    fn compiles_to_the_committed_wasm() {
        let file = parse_dol_file(SOURCE).expect("parse");
        let wasm = WasmCompiler::new().compile_file(&file).expect("compile");
        assert!(
            wasm == COMMITTED,
            "hello.wasm drift: run worlds/spirits/hello-dol/build.sh and commit"
        );
    }

    /// hello.dol carries the SHA-256 library that `bit_builtins` checks
    /// against `sha2` (tests/fixtures/sha256.dol), verbatim.
    #[test]
    fn embeds_the_tested_sha256_library() {
        let lib = include_str!("fixtures/sha256.dol");
        assert!(
            SOURCE.contains(lib),
            "hello.dol's SHA-256 section differs from tests/fixtures/sha256.dol"
        );
    }

    #[test]
    fn imports_only_vudo_world_v1_and_exports_the_world_contract() {
        let module = Module::new(&Engine::default(), COMMITTED).expect("valid module");
        for import in module.imports() {
            assert_eq!(import.module(), "vudo_world_v1", "{}", import.name());
        }
        for (name, result) in [
            ("init", "i32"),
            ("frame", "i32"),
            ("tick", "i32"),
            ("state_hash_ptr", "i32"),
            ("world_tick", "i64"),
        ] {
            let Some(ExternType::Func(f)) = module.get_export(name) else {
                panic!("no export `{name}`")
            };
            assert_eq!(f.params().len(), 0, "{name}");
            let results: Vec<String> = f.results().map(|t| t.to_string()).collect();
            assert_eq!(results, [result], "{name}");
        }
        assert!(matches!(
            module.get_export("memory"),
            Some(ExternType::Memory(_))
        ));
    }
}

// ============================================
// Integer shift and bitwise built-ins (RFC 0004 D3a)
// ============================================

/// `shl`, `shr_u`, `shr_s`, `rotl`, `rotr`, `bit_and`, `bit_or`, `bit_xor`,
/// `bit_not` and the 32-bit `shl32`, `shr_u32`, `shr_s32`, `rotl32`,
/// `rotr32`, `wrap32`, `sext32`, on both emitters. Expected values come
/// from Rust's integer operations, never from the compiler.
mod bit_builtins {
    use metadol::parse_dol_file;
    use metadol::wasm::WasmCompiler;
    use sha2::{Digest, Sha256};
    use wasmtime::{Engine, Instance, Module, Store};

    const BINARY: [&str; 12] = [
        "shl", "shr_u", "shr_s", "rotl", "rotr", "bit_and", "bit_or", "bit_xor", "shl32",
        "shr_u32", "shr_s32", "rotl32",
    ];
    const UNARY: [&str; 3] = ["bit_not", "wrap32", "sext32"];

    /// One wrapper `t_<op>` per built-in, plus `rotr32` used in a nested
    /// expression with arithmetic.
    fn source() -> String {
        let mut src = String::new();
        for op in BINARY {
            src += &format!("fun t_{op}(a: i64, b: i64) -> i64 {{ return {op}(a, b) }}\n");
        }
        for op in UNARY {
            src += &format!("fun t_{op}(a: i64) -> i64 {{ return {op}(a) }}\n");
        }
        src += "fun t_rotr32(a: i64, b: i64) -> i64 { return rotr32(a, b) }\n";
        src += "fun mix(a: i64) -> i64 { return wrap32(bit_xor(rotr32(a, 7), shr_u32(a, 3)) + 1) * 2 }\n";
        src
    }

    fn reference(op: &str, a: i64, b: i64) -> i64 {
        let n = b as u32;
        let (x, x32) = (a, a as u32);
        match op {
            "shl" => x.wrapping_shl(n),
            "shr_u" => (x as u64).wrapping_shr(n) as i64,
            "shr_s" => x.wrapping_shr(n),
            "rotl" => x.rotate_left(n % 64),
            "rotr" => x.rotate_right(n % 64),
            "bit_and" => x & b,
            "bit_or" => x | b,
            "bit_xor" => x ^ b,
            "bit_not" => !x,
            "shl32" => x32.wrapping_shl(n) as i64,
            "shr_u32" => x32.wrapping_shr(n) as i64,
            "shr_s32" => (x32 as i32).wrapping_shr(n) as u32 as i64,
            "rotl32" => x32.rotate_left(n % 32) as i64,
            "rotr32" => x32.rotate_right(n % 32) as i64,
            "wrap32" => x32 as i64,
            "sext32" => x32 as i32 as i64,
            _ => unreachable!("{op}"),
        }
    }

    struct Run {
        store: Store<()>,
        inst: Instance,
    }

    impl Run {
        fn new(src: &str, hir: bool) -> (Run, Vec<String>) {
            let file = parse_dol_file(src).expect("parse");
            let mut compiler = WasmCompiler::new().with_hir_emitter(hir);
            let wasm = compiler
                .compile_file(&file)
                .unwrap_or_else(|e| panic!("compile (hir={hir}): {}", e.message));
            let routed = compiler.hir_routed_functions().to_vec();
            let engine = Engine::default();
            let module = Module::new(&engine, &wasm).expect("valid module");
            let mut store = Store::new(&engine, ());
            let inst = Instance::new(&mut store, &module, &[]).expect("instantiate");
            (Run { store, inst }, routed)
        }

        fn call1(&mut self, name: &str, a: i64) -> i64 {
            let f = self.inst.get_typed_func::<i64, i64>(&mut self.store, name);
            f.unwrap().call(&mut self.store, a).unwrap()
        }

        fn call2(&mut self, name: &str, a: i64, b: i64) -> i64 {
            let f = self
                .inst
                .get_typed_func::<(i64, i64), i64>(&mut self.store, name);
            f.unwrap().call(&mut self.store, (a, b)).unwrap()
        }
    }

    const VALUES: [i64; 10] = [
        0,
        1,
        -1,
        -8,
        0x7FFF_FFFF,
        0x8000_0000,
        0xFFFF_FFFF,
        0x1_2345_6789,
        i64::MIN,
        i64::MAX,
    ];
    /// Counts include 0, the widths, counts past the widths and negatives.
    const COUNTS: [i64; 11] = [0, 1, 7, 31, 32, 33, 63, 64, 65, -1, 100];

    #[test]
    fn every_builtin_matches_rust_on_both_emitters() {
        for hir in [true, false] {
            let (mut run, routed) = Run::new(&source(), hir);
            if hir {
                for op in BINARY.iter().chain(&UNARY).chain(&["rotr32"]) {
                    assert!(
                        routed.contains(&format!("t_{op}")),
                        "t_{op} not routed through HIR: {routed:?}"
                    );
                }
            } else {
                assert!(routed.is_empty(), "{routed:?}");
            }
            for op in BINARY.iter().chain(&["rotr32"]) {
                for a in VALUES {
                    for n in COUNTS.iter().chain(&VALUES) {
                        assert_eq!(
                            run.call2(&format!("t_{op}"), a, *n),
                            reference(op, a, *n),
                            "hir={hir}: {op}({a}, {n})"
                        );
                    }
                }
            }
            for op in UNARY {
                for a in VALUES {
                    assert_eq!(
                        run.call1(&format!("t_{op}"), a),
                        reference(op, a, 0),
                        "hir={hir}: {op}({a})"
                    );
                }
            }
            let mix = |a: i64| {
                let x = a as u32;
                ((x.rotate_right(7) ^ (x >> 3)) as i64 + 1) as u32 as i64 * 2
            };
            for a in VALUES {
                assert_eq!(run.call1("mix", a), mix(a), "hir={hir}: mix({a})");
            }
        }
    }

    /// Spot checks that pin the documented edge semantics independently of
    /// the reference function above.
    #[test]
    fn edge_semantics() {
        for hir in [true, false] {
            let (mut run, _) = Run::new(&source(), hir);
            // Shift counts are taken modulo the width.
            assert_eq!(run.call2("t_shl", 1, 64), 1);
            assert_eq!(run.call2("t_shl", 1, 65), 2);
            assert_eq!(run.call2("t_shl", 1, -1), i64::MIN);
            assert_eq!(run.call2("t_shl32", 1, 32), 1);
            assert_eq!(run.call2("t_shl32", 1, 31), 0x8000_0000);
            // Logical vs arithmetic right shift.
            assert_eq!(run.call2("t_shr_u", -8, 1), i64::MAX - 3);
            assert_eq!(run.call2("t_shr_s", -8, 1), -4);
            assert_eq!(run.call2("t_shr_u32", -8, 1), 0x7FFF_FFFC);
            assert_eq!(run.call2("t_shr_s32", -8, 1), 0xFFFF_FFFC);
            // 32-bit results are canonical u32 values.
            assert_eq!(run.call2("t_rotr32", 1, 1), 0x8000_0000);
            assert_eq!(run.call2("t_rotr32", -1, 5), 0xFFFF_FFFF);
            assert_eq!(run.call2("t_rotl32", 0x8000_0000, 1), 1);
            assert_eq!(run.call1("t_wrap32", 0x1_0000_0005), 5);
            assert_eq!(run.call1("t_wrap32", -1), 0xFFFF_FFFF);
            assert_eq!(run.call1("t_sext32", 0xFFFF_FFFF), -1);
            assert_eq!(run.call1("t_bit_not", 0), -1);
        }
    }

    #[test]
    fn misuse_is_a_compile_error() {
        for (src, want) in [
            ("fun f(a: f64) -> i64 { return shl(a, 1) }", "integer"),
            ("fun f(a: i64) -> i64 { return rotr32(a) }", "argument"),
            ("fun rotr32(a: i64, b: i64) -> i64 { return a }", "reserved"),
        ] {
            let file = parse_dol_file(src).expect("parse");
            let err = WasmCompiler::new().compile_file(&file).unwrap_err();
            assert!(err.message.contains(want), "{src}: {}", err.message);
        }
    }

    /// The DOL library hashing through the bit built-ins.
    const SHA256: &str = include_str!("fixtures/sha256.dol");

    fn dol_sha256(run: &mut Run, msg: &[u8]) -> [u8; 32] {
        let buf = run.call1("buf", 0) as usize;
        let mem = run.inst.get_memory(&mut run.store, "memory").unwrap();
        mem.data_mut(&mut run.store)[buf..buf + msg.len()].copy_from_slice(msg);
        let out = buf + 1024;
        let f = run
            .inst
            .get_typed_func::<(i64, i64, i64), ()>(&mut run.store, "sha256")
            .unwrap();
        f.call(&mut run.store, (buf as i64, msg.len() as i64, out as i64))
            .unwrap();
        let mem = run.inst.get_memory(&mut run.store, "memory").unwrap();
        mem.data(&run.store)[out..out + 32].try_into().unwrap()
    }

    #[test]
    fn sha256_in_dol_matches_sha2() {
        let src = format!(
            "{SHA256}\nfun buf(z: i64) -> i64 {{ return mem_static(\"msg\", 2048, 8) + z }}\n"
        );
        let (mut run, _) = Run::new(&src, true);
        let long: Vec<u8> = (0..1000u32).map(|i| (i * 7 + 3) as u8).collect();
        let vectors: [&[u8]; 7] = [
            b"abc",
            b"",
            // 56 bytes: the padding spills into a second block
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
            // 112 bytes: two data blocks plus a padding block
            b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu",
            &[0xFF; 55],
            &[0x80; 64],
            &long,
        ];
        for msg in vectors {
            let want: [u8; 32] = Sha256::digest(msg).into();
            assert_eq!(dol_sha256(&mut run, msg), want, "len {}", msg.len());
        }
        // FIPS 180-4 "abc" vector, spelled out.
        assert_eq!(
            dol_sha256(&mut run, b"abc")
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}

// ============================================
// One emitter: same program, same value
// ============================================

/// A function must not change meaning because it touches a global. Until the
/// AST emitter is gone, reading a global used to move a function onto it, so
/// every program here runs twice: as written, and with a global assignment
/// added to the function under test.
mod one_emitter {
    use metadol::parse_dol_file;
    use metadol::wasm::WasmCompiler;
    use wasmtime::{Config, Engine, Instance, Module, Store, Trap, Val};

    fn i(v: i64) -> Val {
        Val::I64(v)
    }

    fn f(v: f64) -> Val {
        Val::F64(v.to_bits())
    }

    fn b(v: bool) -> Val {
        Val::I32(v as i32)
    }

    /// Compile, load and call `f`; every failure is reported as text so a
    /// table can show all broken rows at once.
    fn eval(source: &str, args: &[Val]) -> String {
        let file = match parse_dol_file(source) {
            Ok(file) => file,
            Err(e) => return format!("parse error: {e}"),
        };
        let wasm = match WasmCompiler::new().compile_file(&file) {
            Ok(wasm) => wasm,
            Err(e) => return format!("compile error: {}", e.message),
        };
        // Fuel turns an endless loop into a reported row.
        let engine = Engine::new(Config::new().consume_fuel(true)).unwrap();
        let module = match Module::new(&engine, &wasm) {
            Ok(module) => module,
            Err(e) => return format!("invalid module: {e:?}"),
        };
        let mut store = Store::new(&engine, ());
        store.set_fuel(1_000_000).unwrap();
        let instance = Instance::new(&mut store, &module, &[]).expect("instantiate");
        let func = instance.get_func(&mut store, "f").expect("export `f`");
        let mut result = vec![Val::I64(0); func.ty(&store).results().len()];
        if let Err(e) = func.call(&mut store, args, &mut result) {
            return match e.downcast_ref::<Trap>() {
                Some(Trap::OutOfFuel) => "endless loop".to_string(),
                _ => "trap".to_string(),
            };
        }
        match result.first() {
            Some(Val::I64(v)) => format!("{v}"),
            Some(Val::I32(v)) => format!("{v}"),
            Some(Val::F64(bits)) => format!("{:?}", f64::from_bits(*bits)),
            Some(other) => format!("{other:?}"),
            None => "void".to_string(),
        }
    }

    /// `source` with `G = G + 1` as the first statement of `fun f`.
    fn with_global(source: &str) -> String {
        let start = source.find("fun f(").expect("fixture defines `fun f(`");
        let body = start + source[start..].find('{').expect("body") + 1;
        format!(
            "sex var G: i64 = 0\n{}\n    G = G + 1\n{}",
            &source[..body],
            &source[body..]
        )
    }

    fn check(rows: &[(&str, Vec<Val>, &str)]) {
        let mut wrong = Vec::new();
        for (source, args, want) in rows {
            for (kind, program) in [
                ("plain", source.to_string()),
                ("with global", with_global(source)),
            ] {
                let got = eval(&program, args);
                if got != *want {
                    wrong.push(format!(
                        "[{kind}] {args:?}: want {want}, got {got}\n  {source}"
                    ));
                }
            }
        }
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }

    #[test]
    fn logical_operators_short_circuit() {
        let and = "fun f(x: i64) -> i64 {\n if x != 0 && 10 / x > 1 { return 1 }\n return 0\n}\n";
        let or = "fun f(x: i64) -> i64 {\n if x == 0 || 10 / x > 1 { return 1 }\n return 0\n}\n";
        check(&[
            (and, vec![i(0)], "0"),
            (and, vec![i(2)], "1"),
            (and, vec![i(9)], "0"),
            (or, vec![i(0)], "1"),
            (or, vec![i(2)], "1"),
            (or, vec![i(9)], "0"),
        ]);
    }

    #[test]
    fn u64_operators_are_unsigned() {
        let max = || vec![i(-1)];
        check(&[
            (
                "fun f(x: u64) -> u64 {\n return x / 2\n}\n",
                max(),
                "9223372036854775807",
            ),
            ("fun f(x: u64) -> u64 {\n return x % 10\n}\n", max(), "5"),
            ("fun f(x: u64) -> bool {\n return x > 1\n}\n", max(), "1"),
            ("fun f(x: u64) -> bool {\n return x >= 1\n}\n", max(), "1"),
            ("fun f(x: u64) -> bool {\n return x < 1\n}\n", max(), "0"),
            ("fun f(x: u64) -> bool {\n return x <= 1\n}\n", max(), "0"),
            // the literal adopts the other side's type on the left too
            ("fun f(x: u64) -> bool {\n return 1 < x\n}\n", max(), "1"),
            // signedness follows the value through `let` and arithmetic
            (
                "fun f(x: u64) -> u64 {\n let y = x - 1\n return y / 2\n}\n",
                max(),
                "9223372036854775807",
            ),
            // i64 stays signed
            (
                "fun f(x: i64) -> i64 {\n return x / 2\n}\n",
                vec![i(-9)],
                "-4",
            ),
            ("fun f(x: i64) -> bool {\n return x > 1\n}\n", max(), "0"),
        ]);
    }

    #[test]
    fn branches_that_both_return() {
        let int = "fun f(a: i64) -> i64 {\n if a > 0 { return a } else { return 0 - a }\n}\n";
        let float = "fun f(a: f64) -> f64 {\n if a > 0.0 { return a } else { return 0.0 - a }\n}\n";
        check(&[
            (int, vec![i(3)], "3"),
            (int, vec![i(-3)], "3"),
            (float, vec![f(-1.5)], "1.5"),
        ]);
    }

    #[test]
    fn block_scopes() {
        check(&[
            ("fun f(x: i64) -> i64 {\n let a = 1\n if x > 0 {\n let a = 2\n }\n return a\n}\n", vec![i(1)], "1"),
            ("fun f(x: i64) -> i64 {\n let r = 0\n if x > 0 {\n let t = x * 2\n r = t\n }\n return r\n}\n", vec![i(4)], "8"),
            ("fun f(x: i64) -> f64 {\n let a = x\n while a > 0 {\n let a = 1.5\n break\n }\n return 2.0\n}\n", vec![i(1)], "2.0"),
        ]);
    }

    #[test]
    fn floats() {
        check(&[
            (
                "fun f(x: f64) -> f64 {\n return -x\n}\n",
                vec![f(1.5)],
                "-1.5",
            ),
            (
                "fun f(x: f64) -> f64 {\n let y = x * 2.0\n return y\n}\n",
                vec![f(1.5)],
                "3.0",
            ),
            (
                "fun f(c: bool, x: f64) -> f64 {\n if c { x } else { 0.0 }\n}\n",
                vec![b(true), f(2.5)],
                "2.5",
            ),
        ]);
    }

    #[test]
    fn ranges() {
        let sum =
            "fun f(n: i64) -> i64 {\n let s = 0\n for k in 0..n {\n s = s + k\n }\n return s\n}\n";
        // `continue` must still advance the loop variable
        let odd = "fun f(n: i64) -> i64 {\n let s = 0\n for k in 0..n {\n if k % 2 == 0 { continue }\n s = s + k\n }\n return s\n}\n";
        check(&[
            (sum, vec![i(5)], "10"),
            (sum, vec![i(0)], "0"),
            (odd, vec![i(6)], "9"),
        ]);
    }

    #[test]
    fn matches() {
        let int = "fun f(x: i64) -> i64 {\n match x {\n 0 => 100,\n 1 => 200,\n _ => 300,\n }\n}\n";
        let float = "fun f(x: i64) -> f64 {\n match x {\n 0 => 1.5,\n _ => 2.5,\n }\n}\n";
        let bind = "fun f(x: i64) -> i64 {\n match x {\n 0 => 7,\n n => n * 2,\n }\n}\n";
        check(&[
            (int, vec![i(0)], "100"),
            (int, vec![i(1)], "200"),
            (int, vec![i(9)], "300"),
            (float, vec![i(0)], "1.5"),
            (bind, vec![i(21)], "42"),
        ]);
    }

    #[test]
    fn constants() {
        check(&[
            (
                "const N: i64 = 5\nfun f(x: i64) -> i64 {\n return x * N\n}\n",
                vec![i(3)],
                "15",
            ),
            (
                "const H: f64 = 0.5\nfun f(x: f64) -> f64 {\n return x * H\n}\n",
                vec![f(3.0)],
                "1.5",
            ),
        ]);
    }

    #[test]
    fn memory_and_float_builtins() {
        check(&[
            ("fun f(x: i64) -> i64 {\n let p = mem_static(\"b\", 16, 8)\n mem_store_i64(p, x)\n return mem_load_i64(p)\n}\n", vec![i(-7)], "-7"),
            ("fun f(x: i64) -> f64 {\n return f64_sqrt(f64_from_i64(x))\n}\n", vec![i(9)], "3.0"),
            ("fun f(x: i64) -> i64 {\n return mem_load_u8(x)\n}\n", vec![i(-1)], "trap"),
        ]);
    }

    /// Branches that yield strings, and strings passed around as values.
    #[test]
    fn string_values() {
        let source = "fun d(n: i64) -> string {\n if n < 0 { \"minus\" } else { \"plus\" }\n}\nfun f(n: i64) -> bool {\n let s = d(n)\n return s == \"minus\"\n}\n";
        check(&[(source, vec![i(-1)], "1"), (source, vec![i(1)], "0")]);
    }

    /// `call_indirect` needs a table even when the module has no lambda.
    #[test]
    fn function_parameter_without_any_lambda() {
        let source = "fun twice(g: (i64) -> i64, x: i64) -> i64 {\n return g(g(x))\n}\nfun f(x: i64) -> i64 {\n return x\n}\n";
        check(&[(source, vec![i(4)], "4")]);
    }

    /// Guards see the binding, run only when the pattern matched, and fall
    /// through to the later arms.
    #[test]
    fn match_guards() {
        let source = "fun f(x: i64) -> i64 {\n match x {\n 0 => 1,\n n if 10 / n > 4 => n,\n _ => 9,\n }\n}\n";
        check(&[
            (source, vec![i(0)], "1"),
            (source, vec![i(2)], "2"),
            (source, vec![i(5)], "9"),
        ]);
    }

    /// Gene methods still use the AST emitter.
    #[test]
    fn gene_methods_short_circuit() {
        let source = "gen A {\n v: i64\n fun f(x: i64) -> i64 {\n if x != 0 && 10 / x > 1 { return 1 }\n if x == 0 || 10 / x > 5 { return 2 }\n return 0\n }\n}\n";
        let wasm = WasmCompiler::new()
            .compile_file(&parse_dol_file(source).unwrap())
            .unwrap();
        let engine = Engine::default();
        let mut store = Store::new(&engine, ());
        let module = Module::new(&engine, &wasm).unwrap();
        let instance = Instance::new(&mut store, &module, &[]).unwrap();
        let f = instance
            .get_typed_func::<(i32, i64), i64>(&mut store, "A.f")
            .unwrap();
        for (x, want) in [(0, 2), (2, 1), (10, 0)] {
            assert_eq!(f.call(&mut store, (0, x)).unwrap(), want, "x = {x}");
        }
    }

    /// The compiler says which functions fell back to the AST emitter and why.
    #[test]
    fn fallbacks_are_reported_with_a_reason() {
        let source = "gen A {\n v: i64\n fun get() -> i64 {\n return v\n }\n}\nfun f() -> i64 {\n let a = A { v: 1 }\n return a.v\n}\nfun g(x: i64) -> i64 {\n return x\n}\n";
        let mut compiler = WasmCompiler::new();
        compiler
            .compile_file(&parse_dol_file(source).unwrap())
            .unwrap();
        let fallbacks = compiler.ast_fallbacks();
        let names: Vec<&str> = fallbacks.iter().map(|(name, _)| name.as_str()).collect();
        // `f` builds a record and reads a field, which the HIR emitter
        // handles since roadmap L1; gene methods still take the AST path.
        assert_eq!(names, ["A.get"]);
        assert!(fallbacks[0].1.contains("gene method"), "{fallbacks:?}");
    }

    /// If neither emitter can compile a function, the error gives both
    /// reasons: the AST emitter's alone can blame the wrong construct.
    #[test]
    fn compile_error_includes_the_first_emitters_reason() {
        let source = "fun f() -> i64 {\n let g = |y| y\n return g(1)\n}\n";
        let err = WasmCompiler::new()
            .compile_file(&parse_dol_file(source).unwrap())
            .unwrap_err();
        assert!(err.message.contains("type annotation"), "{}", err.message);
    }

    /// Once a warning ("both are treated as signed"); since the type checker
    /// runs first it is Rust's error: different integer types do not mix.
    #[test]
    fn mixed_signedness_is_an_error() {
        let source = "fun f(a: i64, b: u64) -> bool {\n return a < b\n}\n";
        let err = WasmCompiler::new()
            .compile_file(&parse_dol_file(source).unwrap())
            .expect_err("i64 < u64");
        assert!(err.message.contains("as"), "{}", err.message);
    }

    /// Strings and booleans are `i32`s in WASM, so `+` on them once added
    /// pointers: `"a" + "b"` returned "b". It is an error until it works.
    #[test]
    fn arithmetic_on_text_and_booleans_is_an_error() {
        for (body, want) in [
            (r#"fun f() -> string { "a" + "b" }"#, "text"),
            (r#"fun f() -> string { "a" + "b" + "c" }"#, "text"),
            (r#"fun f() -> bool { "b" < "a" }"#, "text"),
            ("fun f() -> bool { true + true }", "boolean"),
            ("fun f(a: i64) -> bool { (a < 1) + (a < 2) }", "boolean"),
            (
                "gen A {\n v: i64\n fun m() -> string { \"a\" + \"b\" }\n}\n",
                "text",
            ),
            (
                "gen A {\n s: string\n fun m() -> string { s + \"b\" }\n}\n",
                "text",
            ),
        ] {
            let result = WasmCompiler::new().compile_file(&parse_dol_file(body).unwrap());
            let err = result.expect_err(body);
            // The emitter says "text"/"boolean"; the type checker, which now
            // runs first, says "String"/"Bool".
            let alias = if want == "text" { "String" } else { "Bool" };
            assert!(
                err.message.contains(want) || err.message.contains(alias),
                "{body}: {}",
                err.message
            );
        }
        // Equality, logic and arithmetic on record fields are unaffected.
        for body in [
            r#"fun f() -> bool { "a" == "b" }"#,
            "fun f() -> bool { true && false }",
            "gen A {\n v: i64\n w: i64\n fun m() -> bool { v + w < w }\n}\n",
        ] {
            let result = WasmCompiler::new().compile_file(&parse_dol_file(body).unwrap());
            assert!(result.is_ok(), "{body}: {}", result.unwrap_err().message);
        }
    }

    /// The AST emitter, which gene methods use, ignored guards and tried the
    /// arms after `_` first. Both are errors there.
    #[test]
    fn gene_method_match_never_picks_the_wrong_arm() {
        for (arms, want) in [
            ("5 if v > 0 => 1, _ => 3", "guard"),
            ("x if x < 0 => 1, _ => 3", "guard"),
            ("_ => 1, 0 => 2", "after `_`"),
        ] {
            let source = format!(
                "gen A {{\n v: i64\n fun c(n: i64) -> i64 {{\n match n {{ {arms} }}\n }}\n}}\n"
            );
            let result = WasmCompiler::new().compile_file(&parse_dol_file(&source).unwrap());
            let err = result.map(|_| ()).expect_err(arms);
            assert!(err.message.contains(want), "{arms}: {}", err.message);
        }
    }

    #[test]
    fn match_yielding_booleans() {
        let source = "fun f(s: i64) -> bool {\n match s { 2 => true, _ => false }\n}\n";
        check(&[(source, vec![i(2)], "1"), (source, vec![i(3)], "0")]);
    }
}

/// Roadmap L1: `as` casts between `i64`, `u64`, `f64` and `bool`, emitted by
/// the HIR emitter with Rust's `as` semantics (expected values are computed
/// with Rust's `as`). Sized integers come with L1b.
mod casts {
    use super::*;
    use wasmtime::{Engine, Instance, Module, Store};

    const SRC: &str = r#"
fun f_to_i() -> i64 {
    let x: f64 = 3.7
    return x as i64
}
fun neg_f_to_i() -> i64 {
    let x: f64 = -3.7
    return x as i64
}
fun nan_to_i() -> i64 {
    let z: f64 = 0.0
    let x: f64 = z / z
    return x as i64
}
fun huge_to_i() -> i64 {
    let x: f64 = 1000000000000000000000000000000.0
    return x as i64
}
fun neg_huge_to_i() -> i64 {
    let x: f64 = -1000000000000000000000000000000.0
    return x as i64
}
fun neg_f_to_u() -> u64 {
    let x: f64 = -1.0
    return x as u64
}
fun huge_to_u() -> u64 {
    let x: f64 = 1000000000000000000000000000000.0
    return x as u64
}
fun i_to_f() -> f64 {
    let n: i64 = -7
    return n as f64
}
fun u_to_f() -> f64 {
    let n: i64 = -1
    let u: u64 = n as u64
    return u as f64
}
fun i_to_u_bits() -> u64 {
    let n: i64 = -1
    return n as u64
}
fun u_compares_unsigned() -> bool {
    let n: i64 = -1
    let u: u64 = n as u64
    return u > 5
}
fun b_to_i() -> i64 {
    let b: bool = true
    return b as i64
}
fun b_to_f() -> f64 {
    let b: bool = false
    return b as f64
}
fun same_type() -> i64 {
    let n: i64 = 42
    return n as i64
}
"#;

    fn compile(src: &str) -> Result<WasmCompiler, String> {
        let file = parse_dol_file(src).expect("parse");
        let mut c = WasmCompiler::new();
        c.compile_file(&file).map_err(|e| e.message)?;
        Ok(c)
    }

    fn instance() -> (Store<()>, Instance) {
        let file = parse_dol_file(SRC).expect("parse");
        let mut c = WasmCompiler::new();
        let wasm = c.compile_file(&file).expect("casts compile");
        assert!(
            c.ast_fallbacks().is_empty(),
            "casts must go through the HIR emitter: {:?}",
            c.ast_fallbacks()
        );
        let engine = Engine::default();
        let module = Module::new(&engine, &wasm).expect("valid module");
        let mut store = Store::new(&engine, ());
        let inst = Instance::new(&mut store, &module, &[]).unwrap();
        (store, inst)
    }

    fn i(s: &mut Store<()>, inst: &Instance, name: &str) -> i64 {
        inst.get_typed_func::<(), i64>(&mut *s, name)
            .unwrap()
            .call(&mut *s, ())
            .unwrap()
    }

    fn f(s: &mut Store<()>, inst: &Instance, name: &str) -> f64 {
        inst.get_typed_func::<(), f64>(&mut *s, name)
            .unwrap()
            .call(&mut *s, ())
            .unwrap()
    }

    #[test]
    fn float_to_integer_truncates_and_saturates_like_rust() {
        let (mut s, inst) = instance();
        let huge = 1e30_f64;
        assert_eq!(i(&mut s, &inst, "f_to_i"), 3.7_f64 as i64);
        assert_eq!(i(&mut s, &inst, "neg_f_to_i"), -3.7_f64 as i64);
        assert_eq!(i(&mut s, &inst, "nan_to_i"), f64::NAN as i64);
        assert_eq!(i(&mut s, &inst, "huge_to_i"), huge as i64);
        assert_eq!(i(&mut s, &inst, "neg_huge_to_i"), -huge as i64);
        assert_eq!(i(&mut s, &inst, "neg_f_to_u") as u64, -1.0_f64 as u64);
        assert_eq!(i(&mut s, &inst, "huge_to_u") as u64, huge as u64);
    }

    #[test]
    fn integer_and_bool_to_float_like_rust() {
        let (mut s, inst) = instance();
        assert_eq!(f(&mut s, &inst, "i_to_f"), -7_i64 as f64);
        assert_eq!(f(&mut s, &inst, "u_to_f"), u64::MAX as f64);
        assert_eq!(f(&mut s, &inst, "b_to_f"), false as u8 as f64);
    }

    #[test]
    fn integer_casts_keep_the_bits_and_change_the_signedness() {
        let (mut s, inst) = instance();
        assert_eq!(i(&mut s, &inst, "i_to_u_bits") as u64, -1_i64 as u64);
        let unsigned = inst
            .get_typed_func::<(), i32>(&mut s, "u_compares_unsigned")
            .unwrap()
            .call(&mut s, ())
            .unwrap();
        assert_eq!(unsigned, 1, "u64::MAX > 5 once the value is a u64");
        assert_eq!(i(&mut s, &inst, "b_to_i"), true as i64);
        assert_eq!(i(&mut s, &inst, "same_type"), 42);
    }

    #[test]
    fn casts_rust_forbids_are_compile_errors() {
        for (src, what) in [
            (
                "fun f() -> bool {\n    let n: i64 = 1\n    return n as bool\n}\n",
                "bool",
            ),
            ("fun f() -> i64 {\n    return \"s\" as i64\n}\n", "string"),
        ] {
            let err = compile(src)
                .err()
                .unwrap_or_else(|| panic!("{what} cast compiled"));
            assert!(err.contains("cast"), "{what}: {err}");
        }
    }

    /// Sized integers are real types now (L1b, see `sized_integers`), so a
    /// cast to one gives that type, which a `let` of another integer type
    /// does not take without its own `as`. `f32` still waits for an exact
    /// f32, so a cast to it stays an error rather than a silent no-op.
    #[test]
    fn a_cast_to_a_sized_type_has_that_type() {
        for ty in ["i8", "i16", "i32", "u8", "u16", "u32"] {
            let src =
                format!("fun f(a: i64) -> i64 {{\n    let b: i64 = a as {ty}\n    return b\n}}\n");
            let err = compile(&src)
                .err()
                .unwrap_or_else(|| panic!("i64 = (a as {ty}) compiled"));
            assert!(err.contains("as"), "{ty}: {err}");
            let ok = format!(
                "fun f(a: i64) -> i64 {{\n    let b: {ty} = a as {ty}\n    return b as i64\n}}\n"
            );
            assert!(compile(&ok).is_ok(), "{ty}");
        }
        let err = compile("fun f(a: i64) -> f64 {\n    return (a as f32) as f64\n}\n")
            .expect_err("cast to f32");
        assert!(err.contains("f32"), "{err}");
    }
}

/// Roadmap L1: records (`gen` with typed fields) in free functions, emitted
/// by the HIR emitter: construct (fields in any order), read and write
/// fields, pass and return by reference.
mod records {
    use super::*;
    use wasmtime::{Engine, Instance, Module, Store};

    const SRC: &str = r#"
gen Point {
    x: i64
    y: i64
}

docs {
    A point.
}

gen Reading {
    count: u64
    level: f64
    ok: bool
}

docs {
    A sensor reading.
}

fun out_of_order() -> i64 {
    let p = Point { y: 2, x: 1 }
    return p.x * 10 + p.y
}
fun write_field() -> i64 {
    let p = Point { x: 1, y: 2 }
    p.x = 7
    return p.x * 10 + p.y
}
fun aliasing() -> i64 {
    let p = Point { x: 1, y: 2 }
    let q = p
    q.x = 9
    return p.x
}
fun make(a: i64, b: i64) -> Point {
    return Point { x: a, y: b }
}
fun sum(p: Point) -> i64 {
    return p.x + p.y
}
fun shift(p: Point, d: i64) {
    p.x = p.x + d
}
fun through_calls() -> i64 {
    let p = make(3, 4)
    shift(p, 10)
    return sum(p)
}
fun reading() -> f64 {
    let n: i64 = -1
    let r = Reading { count: n as u64, level: 2.5, ok: true }
    if r.ok && r.count > 5 {
        return r.level
    }
    return 0.0
}
"#;

    fn compile(src: &str) -> (Vec<u8>, Vec<(String, String)>) {
        let file = parse_dol_file(src).expect("parse");
        let mut c = WasmCompiler::new();
        let wasm = c.compile_file(&file).expect("records compile");
        (wasm, c.ast_fallbacks().to_vec())
    }

    fn instance() -> (Store<()>, Instance) {
        let (wasm, fallbacks) = compile(SRC);
        assert!(
            fallbacks.is_empty(),
            "records must go through the HIR emitter: {fallbacks:?}"
        );
        let engine = Engine::default();
        let module = Module::new(&engine, &wasm).expect("valid module");
        let mut store = Store::new(&engine, ());
        let inst = Instance::new(&mut store, &module, &[]).unwrap();
        (store, inst)
    }

    fn i(s: &mut Store<()>, inst: &Instance, name: &str) -> i64 {
        inst.get_typed_func::<(), i64>(&mut *s, name)
            .unwrap()
            .call(&mut *s, ())
            .unwrap()
    }

    #[test]
    fn construct_read_and_write_fields() {
        let (mut s, inst) = instance();
        assert_eq!(i(&mut s, &inst, "out_of_order"), 12, "fields by name");
        assert_eq!(i(&mut s, &inst, "write_field"), 72);
        assert_eq!(
            i(&mut s, &inst, "aliasing"),
            1,
            "records are values (ADR-021)"
        );
    }

    #[test]
    fn records_pass_and_return_by_value() {
        let (mut s, inst) = instance();
        // `shift(p, 10)` changes its own copy: `p` stays (3, 4), as in Rust
        // (ADR-021).
        assert_eq!(i(&mut s, &inst, "through_calls"), 7);
    }

    #[test]
    fn field_types_keep_their_meaning() {
        let (mut s, inst) = instance();
        let f = inst
            .get_typed_func::<(), f64>(&mut s, "reading")
            .unwrap()
            .call(&mut s, ())
            .unwrap();
        assert_eq!(
            f, 2.5,
            "u64 field compares unsigned, bool and f64 read back"
        );
    }

    #[test]
    fn bad_record_literals_are_rejected_by_the_hir_emitter() {
        for (body, why) in [
            ("let p = Point { x: 1 }\n    return p.x", "missing"),
            (
                "let p = Point { x: 1, y: 2, z: 3 }\n    return p.x",
                "no field",
            ),
            (
                "let p = Point { x: 1, x: 2, y: 3 }\n    return p.x",
                "twice",
            ),
            ("let p = Point { x: 1.5, y: 2 }\n    return p.x", "type"),
            ("let p = Point { x: 1, y: 2 }\n    return p.z", "no field"),
        ] {
            let src = format!(
                "gen Point {{\n    x: i64\n    y: i64\n}}\n\ndocs {{\n    A point.\n}}\n\nfun f() -> i64 {{\n    {body}\n}}\n"
            );
            let file = parse_dol_file(&src).expect("parse");
            let mut c = WasmCompiler::new();
            let _ = c.compile_file(&file);
            let reason = c
                .ast_fallbacks()
                .iter()
                .find(|(f, _)| f == "f")
                .map(|(_, r)| r.clone())
                .unwrap_or_default();
            assert!(reason.contains(why), "{body}: {reason:?}");
        }
    }
}

/// Roadmap L1: sum types declared as `gen X { type: enum { ... } }`, with
/// unit, tuple-like and struct-like variants, built with qualified variant
/// names and taken apart by `match`.
mod sum_types {
    use super::*;
    use wasmtime::{Engine, Instance, Module, Store};

    const SRC: &str = r#"
gen Color {
    type: enum {
        Red,
        Green,
        Blue
    }
}

docs {
    A colour: unit variants only.
}

gen Shape {
    type: enum {
        Circle(i64),
        Rect { w: i64, h: i64 },
        Scaled(f64, i64),
        Empty
    }
}

docs {
    A shape: variants with and without data.
}

fun color_code(c: Color) -> i64 {
    match c {
        Color.Red => 1,
        Color.Green => 2,
        _ => 3
    }
}
fun colors() -> i64 {
    return color_code(Color.Red) * 100 + color_code(Color.Green) * 10 + color_code(Color.Blue)
}
fun area(s: Shape) -> i64 {
    match s {
        Shape.Circle(r) => r * r * 3,
        Shape.Rect { h, w } => w * 10 + h,
        Scaled(_, n) => n,
        Shape.Empty => 0
    }
}
fun shapes() -> i64 {
    let a = Shape.Circle(2)
    let b = Shape.Rect { w: 2, h: 5 }
    let c = Shape.Scaled(1.5, 7)
    return area(a) * 1000 + area(b) * 10 + area(c) + area(Shape.Empty)
}
fun renamed(s: Shape) -> i64 {
    match s {
        Shape.Rect { w: width, h: 5 } => width,
        Shape.Rect { w: _, h: height } => height * 100,
        _ => -1
    }
}
fun guarded(s: Shape) -> i64 {
    match s {
        Shape.Circle(r) if r > 10 => 1,
        Shape.Circle(r) => 2,
        _ => 3
    }
}
fun make(big: bool) -> Shape {
    if big {
        return Shape.Circle(20)
    }
    return Shape.Rect { w: 3, h: 4 }
}
fun through_calls() -> i64 {
    return guarded(make(true)) * 10 + guarded(Shape.Circle(1)) + renamed(make(false)) * 100
}
"#;

    fn instance() -> (Store<()>, Instance) {
        let file = parse_dol_file(SRC).expect("parse");
        let mut c = WasmCompiler::new();
        let wasm = c.compile_file(&file).expect("sum types compile");
        assert!(
            c.ast_fallbacks().is_empty(),
            "sum types must go through the HIR emitter: {:?}",
            c.ast_fallbacks()
        );
        let engine = Engine::default();
        let module = Module::new(&engine, &wasm).expect("valid module");
        let mut store = Store::new(&engine, ());
        let inst = Instance::new(&mut store, &module, &[]).unwrap();
        (store, inst)
    }

    fn i(s: &mut Store<()>, inst: &Instance, name: &str) -> i64 {
        inst.get_typed_func::<(), i64>(&mut *s, name)
            .unwrap()
            .call(&mut *s, ())
            .unwrap()
    }

    #[test]
    fn unit_only_enums_declared_in_dol_compile() {
        let (mut s, inst) = instance();
        assert_eq!(i(&mut s, &inst, "colors"), 123);
    }

    #[test]
    fn payload_variants_construct_and_match() {
        let (mut s, inst) = instance();
        // Circle(2) = 12, Rect{2,5} = 25 (fields by name, any order),
        // Scaled(1.5, 7) = 7 (bare variant name, wildcard), Empty = 0.
        assert_eq!(i(&mut s, &inst, "shapes"), 12 * 1000 + 25 * 10 + 7);
    }

    #[test]
    fn field_patterns_guards_and_calls() {
        let (mut s, inst) = instance();
        // guarded(Circle(20)) = 1, guarded(Circle(1)) = 2,
        // renamed(Rect{3,4}) = 400 (h is not 5, so the second arm).
        assert_eq!(i(&mut s, &inst, "through_calls"), 1 * 10 + 2 + 400 * 100);
    }

    #[test]
    fn bad_variant_use_is_rejected_by_the_hir_emitter() {
        for (body, why) in [
            ("let s = Shape.Circle(1, 2)\n    return 0", "takes 1"),
            ("let s = Shape.Rect { w: 1 }\n    return 0", "missing field"),
            ("let s = Shape.Oval(1)\n    return 0", "no variant"),
            (
                "let s = Shape.Circle(1)\n    match s {\n        Shape.Circle(a, b) => a,\n        _ => 0\n    }",
                "takes 1",
            ),
            (
                "let s = Shape.Circle(1)\n    match s {\n        Color.Red => 1,\n        _ => 0\n    }",
                "not a variant of `Shape`",
            ),
        ] {
            let src = format!(
                "gen Shape {{\n    type: enum {{\n        Circle(i64),\n        Rect {{ w: i64, h: i64 }}\n    }}\n}}\n\ndocs {{\n    A shape.\n}}\n\ngen Color {{\n    type: enum {{\n        Red\n    }}\n}}\n\ndocs {{\n    A colour.\n}}\n\nfun f() -> i64 {{\n    {body}\n}}\n"
            );
            let file = parse_dol_file(&src).expect("parse");
            let mut c = WasmCompiler::new();
            let _ = c.compile_file(&file);
            let reason = c
                .ast_fallbacks()
                .iter()
                .find(|(f, _)| f == "f")
                .map(|(_, r)| r.clone())
                .unwrap_or_default();
            assert!(reason.contains(why), "{body}: {reason:?}");
        }
    }
}

/// Roadmap L1: `Map<K, V>` with integer keys. Maps change in place and
/// iterate in ascending key order (decided 2026-12-21), so a map's state
/// depends only on its contents.
mod maps {
    use super::*;
    use wasmtime::{Engine, Instance, Module, Store};

    const SRC: &str = r#"
gen Pt {
    x: i64
    y: i64
}

docs {
    A point.
}

fun basics() -> i64 {
    let m: Map<i64, i64> = Map.new()
    m.insert(5, 50)
    m.insert(1, 10)
    m.insert(3, 30)
    m.insert(3, 33)
    let a = m.len() * 1000
    let b = m[3] + m.get_or(9, 7)
    let c = if m.contains_key(1) { 100 } else { 0 }
    let d = if m.contains_key(2) { 1 } else { 0 }
    return a + b + c + d
}
fun sorted_keys() -> i64 {
    let m: Map<i64, bool> = Map.new()
    let i = 0
    while i < 20 {
        m.insert((i * 7) % 20 - 10, true)
        i = i + 1
    }
    let acc = 0
    let prev = -100
    let ordered = true
    for k in m.keys() {
        if k <= prev {
            ordered = false
        }
        prev = k
        acc = acc + 1
    }
    if ordered {
        return acc
    }
    return -1
}
fun remove_and_values() -> i64 {
    let m: Map<i64, i64> = Map.new()
    m.insert(2, 20)
    m.insert(1, 10)
    m.insert(3, 30)
    let gone = m.remove(2)
    let missing = m.remove(9)
    let total = 0
    for v in m.values() {
        total = total * 100 + v
    }
    let g = if gone { 1 } else { 0 }
    let x = if missing { 1 } else { 0 }
    return total * 100 + g * 10 + x
}
fun unsigned_keys() -> i64 {
    let m: Map<u64, i64> = Map.new()
    let big: u64 = 9223372036854775807
    m.insert(big + 1, 2)
    m.insert(1, 1)
    let first = 0
    let seen = 0
    for k in m.keys() {
        if seen == 0 {
            first = m[k]
        }
        seen = seen + 1
    }
    return first
}
fun fill(m: Map<i64, Pt>, n: i64) {
    let i = 0
    while i < n {
        m.insert(i, Pt { x: i, y: i * i })
        i = i + 1
    }
}
fun shared() -> i64 {
    let m: Map<i64, Pt> = Map.new()
    fill(m, 40)
    let p = m[6]
    return m.len() * 1000 + p.y
}
fun churn(seed: i64, steps: i64) -> i64 {
    let m: Map<i64, i64> = Map.new()
    let x = seed
    let i = 0
    while i < steps {
        x = (x * 1103515245 + 12345) % 2147483648
        let k = x % 64 - 32
        if x % 3 == 0 {
            m.remove(k)
        } else {
            m.insert(k, i)
        }
        i = i + 1
    }
    let h = m.len()
    for k in m.keys() {
        h = (h * 31 + k + m[k] * 7) % 1000000007
    }
    return h
}
gen Bag {
    items: Map<i64, i64>
    n: i64
}

docs {
    A record holding a map.
}

fun in_a_record() -> i64 {
    let b = Bag { items: Map.new(), n: 0 }
    b.items.insert(2, 5)
    b.items.insert(1, 4)
    let t = 0
    for v in b.items.values() {
        t = t * 10 + v
    }
    return t * 10 + b.items.len()
}
fun missing_key() -> i64 {
    let m: Map<i64, i64> = Map.new()
    m.insert(1, 1)
    return m[2]
}
"#;

    fn instance() -> (Store<()>, Instance) {
        let file = parse_dol_file(SRC).expect("parse");
        let mut c = WasmCompiler::new();
        let wasm = c.compile_file(&file).expect("maps compile");
        assert!(
            c.ast_fallbacks().is_empty(),
            "maps must go through the HIR emitter: {:?}",
            c.ast_fallbacks()
        );
        let engine = Engine::default();
        let module = Module::new(&engine, &wasm).expect("valid module");
        let mut store = Store::new(&engine, ());
        let inst = Instance::new(&mut store, &module, &[]).unwrap();
        (store, inst)
    }

    fn i(s: &mut Store<()>, inst: &Instance, name: &str) -> i64 {
        inst.get_typed_func::<(), i64>(&mut *s, name)
            .unwrap()
            .call(&mut *s, ())
            .unwrap()
    }

    #[test]
    fn insert_overwrite_lookup_and_len() {
        let (mut s, inst) = instance();
        // 3 keys; m[3] = 33 (overwritten), get_or(9, 7) = 7, has 1, not 2
        assert_eq!(i(&mut s, &inst, "basics"), 3000 + 40 + 100);
    }

    #[test]
    fn keys_iterate_in_ascending_order() {
        let (mut s, inst) = instance();
        assert_eq!(i(&mut s, &inst, "sorted_keys"), 20);
    }

    #[test]
    fn remove_reports_presence_and_values_follow_key_order() {
        let (mut s, inst) = instance();
        // values 10, 30 in key order; removed 2 (true), not 9 (false)
        assert_eq!(i(&mut s, &inst, "remove_and_values"), 1030 * 100 + 10);
    }

    #[test]
    fn u64_keys_compare_unsigned() {
        let (mut s, inst) = instance();
        assert_eq!(i(&mut s, &inst, "unsigned_keys"), 1);
    }

    #[test]
    fn maps_are_shared_when_passed_and_grow() {
        let (mut s, inst) = instance();
        assert_eq!(i(&mut s, &inst, "shared"), 40 * 1000 + 36);
    }

    /// The same pseudo-random inserts and removes, replayed on a
    /// `BTreeMap`, give the same contents in the same order.
    #[test]
    fn churn_matches_a_btreemap() {
        fn model(seed: i64, steps: i64) -> i64 {
            let mut m = std::collections::BTreeMap::new();
            let mut x = seed;
            for i in 0..steps {
                x = (x * 1103515245 + 12345) % 2147483648;
                let k = x % 64 - 32;
                if x % 3 == 0 {
                    m.remove(&k);
                } else {
                    m.insert(k, i);
                }
            }
            let mut h = m.len() as i64;
            for (k, v) in &m {
                h = (h * 31 + k + v * 7) % 1000000007;
            }
            h
        }
        let (mut s, inst) = instance();
        let f = inst
            .get_typed_func::<(i64, i64), i64>(&mut s, "churn")
            .unwrap();
        for (seed, steps) in [(1, 0), (1, 1), (7, 10), (42, 200), (99, 1000), (5, 3000)] {
            assert_eq!(
                f.call(&mut s, (seed, steps)).unwrap(),
                model(seed, steps),
                "seed {seed} steps {steps}"
            );
        }
    }

    #[test]
    fn a_map_can_live_in_a_record_field() {
        let (mut s, inst) = instance();
        // values in key order: 4, 5; then len 2
        assert_eq!(i(&mut s, &inst, "in_a_record"), 452);
    }

    #[test]
    fn indexing_a_missing_key_traps() {
        let (mut s, inst) = instance();
        let f = inst
            .get_typed_func::<(), i64>(&mut s, "missing_key")
            .unwrap();
        assert!(f.call(&mut s, ()).is_err());
    }

    #[test]
    fn untyped_map_new_is_rejected() {
        let src = "fun f() -> i64 {\n    let m = Map.new()\n    return 0\n}\n";
        let file = parse_dol_file(src).expect("parse");
        let mut c = WasmCompiler::new();
        let _ = c.compile_file(&file);
        let reason = c
            .ast_fallbacks()
            .iter()
            .find(|(f, _)| f == "f")
            .map(|(_, r)| r.clone())
            .unwrap_or_default();
        assert!(reason.contains("Map.new()"), "{reason:?}");
    }
}

/// `compile_file` runs the type checker before emitting code (2026-12-22
/// decision): an ill-typed `fun` body is a type error naming the function,
/// never a silently wrong module or a "compiler bug" validation failure.
mod compile_file_type_checks {
    use super::*;

    fn type_error(src: &str) -> String {
        let file = parse_dol_file(src).expect("parse");
        let err = WasmCompiler::new()
            .compile_file(&file)
            .expect_err("ill-typed fun must not compile");
        assert!(
            !err.message.contains("compiler bug"),
            "reported as a type error, not a compiler bug: {}",
            err.message
        );
        assert!(err.message.contains("type"), "{}", err.message);
        err.message
    }

    #[test]
    fn returning_bool_from_i64_is_rejected() {
        // Compiled silently before the type checker ran.
        let msg = type_error("fun e(x: bool) -> i64 {\n    return x\n}\n");
        assert!(msg.contains("`e`"), "names the function: {msg}");
    }

    #[test]
    fn a_wrong_argument_type_is_a_type_error() {
        type_error(
            "fun a(x: i64) -> i64 {\n    return x\n}\nfun b() -> i64 {\n    return a(true)\n}\n",
        );
    }

    #[test]
    fn a_let_of_the_wrong_type_is_a_type_error() {
        type_error("fun c() -> i64 {\n    let s: string = 5\n    return 0\n}\n");
    }

    #[test]
    fn a_non_bool_if_condition_is_a_type_error() {
        type_error("fun d() -> i64 {\n    if 3 {\n        return 1\n    }\n    return 0\n}\n");
    }

    #[test]
    fn a_well_typed_body_still_compiles() {
        let src = "fun h(x: i64) -> i64 {\n    return x + 1\n}\n";
        let file = parse_dol_file(src).expect("parse");
        let wasm = WasmCompiler::new().compile_file(&file).expect("compiles");
        assert_eq!(&wasm[0..4], b"\0asm");
    }
}

/// Rust's rules: `&` is bitwise and on integers, a non-short-circuit and on
/// bools, and binds tighter than comparisons; `&&` is logical (short-circuit)
/// and on bools only.
mod bitwise_and_vs_logical_and {
    use super::*;

    fn run_i64(src: &str, func: &str, args: &[i64], hir: bool) -> i64 {
        let file = parse_dol_file(src).expect("parse");
        let wasm = WasmCompiler::new()
            .with_hir_emitter(hir)
            .compile_file(&file)
            .unwrap_or_else(|e| panic!("hir={hir}: {}", e.message));
        let runtime = WasmRuntime::new().expect("runtime");
        let mut module = runtime.load(&wasm).expect("load");
        let args: Vec<wasmtime::Val> = args.iter().map(|a| (*a).into()).collect();
        let out = module.call(func, &args).expect("call");
        out[0]
            .i64()
            .or_else(|| out[0].i32().map(i64::from))
            .unwrap()
    }

    #[test]
    fn ampersand_masks_bits_on_both_emitters() {
        let src = "fun f(a: i64, b: i64) -> i64 {\n    return a & b\n}\n";
        for hir in [true, false] {
            assert_eq!(run_i64(src, "f", &[6, 3], hir), 2);
            assert_eq!(run_i64(src, "f", &[-1, 0xFF], hir), 0xFF);
        }
    }

    #[test]
    fn ampersand_binds_tighter_than_equality() {
        // (x & 1) == 1, not x & (1 == 1)
        let src = "fun odd(x: i64) -> bool {\n    return x & 1 == 1\n}\n";
        for hir in [true, false] {
            assert_eq!(run_i64(src, "odd", &[7], hir), 1, "hir={hir}");
            assert_eq!(run_i64(src, "odd", &[8], hir), 0, "hir={hir}");
        }
    }

    #[test]
    fn double_ampersand_on_integers_is_a_type_error() {
        let src = "fun f(a: i64, b: i64) -> i64 {\n    return a && b\n}\n";
        let err = WasmCompiler::new()
            .compile_file(&parse_dol_file(src).unwrap())
            .expect_err("&& on integers");
        assert!(err.message.contains("type error"), "{}", err.message);
    }

    #[test]
    fn single_ampersand_on_bools_is_and_on_both_emitters() {
        let src = "fun f(a: i64, b: i64) -> bool {\n    return (a > 0) & (b > 0)\n}\n";
        for hir in [true, false] {
            assert_eq!(run_i64(src, "f", &[1, 1], hir), 1, "hir={hir}");
            assert_eq!(run_i64(src, "f", &[1, 0], hir), 0, "hir={hir}");
            assert_eq!(run_i64(src, "f", &[0, 1], hir), 0, "hir={hir}");
        }
    }

    /// Unlike `&&`, `&` evaluates its right side even when the left is false
    /// (Rust's non-short-circuit `&`): here the right side traps.
    #[test]
    fn single_ampersand_on_bools_evaluates_both_sides() {
        let src = "fun f(a: i64) -> bool {\n    return (a > 0) & (10 / a > 1)\n}\n";
        for hir in [true, false] {
            let file = parse_dol_file(src).expect("parse");
            let wasm = WasmCompiler::new()
                .with_hir_emitter(hir)
                .compile_file(&file)
                .unwrap_or_else(|e| panic!("hir={hir}: {}", e.message));
            let runtime = WasmRuntime::new().expect("runtime");
            let mut module = runtime.load(&wasm).expect("load");
            assert!(
                module.call("f", &[0i64.into()]).is_err(),
                "hir={hir}: 10 / 0 must run and trap"
            );
        }
        let short = "fun g(a: i64) -> bool {\n    return a > 0 && 10 / a > 1\n}\n";
        for hir in [true, false] {
            assert_eq!(run_i64(short, "g", &[0], hir), 0, "&& skips the right side");
        }
    }
}

/// `prop` and `decide` (2026-12-22 decision, Lean as the guide): a `prop` is
/// erased at run time, and `decide(p)` compiles to a `bool` exactly when `p`
/// is decidable: comparisons, `&&`, `||`, `!`, `&`, `implies`, and calls to
/// `prop` functions whose bodies are decidable. Quantifiers over unbounded
/// types and opaque `prop` parameters are compile errors, never guesses.
mod prop_and_decide {
    use super::*;

    fn build(src: &str, hir: bool) -> Result<Vec<u8>, String> {
        let file = parse_dol_file(src).expect("parse");
        WasmCompiler::new()
            .with_hir_emitter(hir)
            .compile_file(&file)
            .map_err(|e| e.message)
    }

    fn run(src: &str, func: &str, arg: i64, hir: bool) -> i64 {
        let wasm = build(src, hir).unwrap_or_else(|e| panic!("hir={hir}: {e}"));
        let runtime = WasmRuntime::new().expect("runtime");
        let mut module = runtime.load(&wasm).expect("load");
        let out = module.call(func, &[arg.into()]).expect("call");
        out[0]
            .i64()
            .or_else(|| out[0].i32().map(i64::from))
            .unwrap()
    }

    fn exports(wasm: &[u8]) -> Vec<String> {
        let engine = wasmtime::Engine::default();
        let module = wasmtime::Module::new(&engine, wasm).expect("valid module");
        module.exports().map(|e| e.name().to_string()).collect()
    }

    #[test]
    fn decide_on_a_comparison_is_that_bool() {
        let src = "fun a(x: i64) -> bool {\n    return decide(x > 0 && x < 10)\n}\n";
        for hir in [true, false] {
            assert_eq!(run(src, "a", 5, hir), 1, "hir={hir}");
            assert_eq!(run(src, "a", 10, hir), 0, "hir={hir}");
            assert_eq!(run(src, "a", -1, hir), 0, "hir={hir}");
        }
    }

    #[test]
    fn decide_on_a_prop_function_runs_its_decision_procedure() {
        let src = "fun small(x: i64) -> prop {\n    return x > 0 && x < 10\n}\n\
                   fun c(x: i64) -> bool {\n    return decide(small(x))\n}\n";
        for hir in [true, false] {
            assert_eq!(run(src, "c", 3, hir), 1, "hir={hir}");
            assert_eq!(run(src, "c", 30, hir), 0, "hir={hir}");
            let names = exports(&build(src, hir).unwrap());
            assert!(names.contains(&"c".to_string()), "{names:?}");
            assert!(
                !names.contains(&"small".to_string()),
                "a prop is erased, not a runtime function: {names:?}"
            );
        }
    }

    #[test]
    fn implies_is_decidable() {
        // x > 5 implies x > 3 holds for all x; x > 3 implies x > 5 does not.
        let src = "fun up(x: i64) -> prop {\n    return x > 3 implies x > 5\n}\n\
                   fun g(x: i64) -> bool {\n    return decide(up(x))\n}\n";
        for hir in [true, false] {
            assert_eq!(run(src, "g", 1, hir), 1, "false antecedent, hir={hir}");
            assert_eq!(run(src, "g", 4, hir), 0, "hir={hir}");
            assert_eq!(run(src, "g", 9, hir), 1, "hir={hir}");
        }
    }

    #[test]
    fn a_quantifier_over_i64_is_not_decidable() {
        let src = "fun all_above(x: i64) -> prop {\n    return forall y: i64. y > x\n}\n\
                   fun d(x: i64) -> bool {\n    return decide(all_above(x))\n}\n";
        let err = build(src, true).expect_err("forall over i64");
        assert!(err.contains("not decidable"), "{err}");
        assert!(err.contains("forall"), "{err}");
        assert!(err.contains("`d`"), "names the function: {err}");
    }

    #[test]
    fn an_opaque_prop_parameter_is_not_decidable() {
        let src = "fun f(p: prop) -> bool {\n    return decide(p)\n}\n";
        let err = build(src, true).expect_err("prop param");
        assert!(err.contains("prop"), "{err}");
        assert!(err.contains("`p`"), "{err}");
    }

    #[test]
    fn props_that_are_never_decided_are_erased() {
        // Proof-only content (for Lean) does not stop a module compiling.
        let src = "fun all_above(x: i64) -> prop {\n    return forall y: i64. y > x\n}\n\
                   fun h(x: i64) -> i64 {\n    return x + 1\n}\n";
        for hir in [true, false] {
            assert_eq!(run(src, "h", 1, hir), 2, "hir={hir}");
            let names = exports(&build(src, hir).unwrap());
            assert!(!names.contains(&"all_above".to_string()), "{names:?}");
        }
    }
}

/// Sized integers (roadmap L1b, plan B1/B2). `i8 i16 i32 u8 u16 u32` wrap at
/// their width after every operation, like Rust's `wrapping_*`, and cross
/// the WASM boundary as `i32` (as wasm-bindgen does). Mixing widths is a
/// compile error: write `as`. Expected values are Rust's.
mod sized_integers {
    use super::*;
    use wasmtime::Val;

    fn build(src: &str) -> Result<Vec<u8>, String> {
        let file = parse_dol_file(src).expect("parse");
        WasmCompiler::new()
            .compile_file(&file)
            .map_err(|e| e.message)
    }

    fn call(src: &str, func: &str, args: &[Val]) -> Val {
        let wasm = build(src).unwrap_or_else(|e| panic!("{e}"));
        let runtime = WasmRuntime::new().expect("runtime");
        let mut module = runtime.load(&wasm).expect("load");
        module.call(func, args).expect("call")[0]
    }

    fn i32_of(v: Val) -> i32 {
        v.i32().expect("sized integers cross the boundary as i32")
    }

    #[test]
    fn each_width_wraps_on_add() {
        let cases: [(&str, i32, i32); 6] = [
            ("i8", 127, (127i8).wrapping_add(1) as i32),
            ("u8", 255, (255u8).wrapping_add(1) as i32),
            ("i16", 32767, (32767i16).wrapping_add(1) as i32),
            ("u16", 65535, (65535u16).wrapping_add(1) as i32),
            ("i32", i32::MAX, i32::MAX.wrapping_add(1)),
            ("u32", u32::MAX as i32, u32::MAX.wrapping_add(1) as i32),
        ];
        for (ty, input, want) in cases {
            let src = format!("fun f(a: {ty}) -> {ty} {{\n    return a + 1\n}}\n");
            assert_eq!(i32_of(call(&src, "f", &[Val::I32(input)])), want, "{ty}");
        }
    }

    #[test]
    fn intermediate_values_wrap_not_only_the_result() {
        let src = "fun g(a: i32) -> i64 {\n    let b: i32 = a * 4\n    return b as i64\n}\n";
        let g = |a: i32| call(src, "g", &[Val::I32(a)]).i64().unwrap();
        assert_eq!(g(1 << 30), i64::from((1i32 << 30).wrapping_mul(4)));
        assert_eq!(g(1 << 29), i64::from((1i32 << 29).wrapping_mul(4)));
        let src = "fun h(a: u8, b: u8) -> u8 {\n    return a * b - 1\n}\n";
        let h = |a: i32, b: i32| i32_of(call(src, "h", &[Val::I32(a), Val::I32(b)]));
        assert_eq!(h(16, 16), (16u8).wrapping_mul(16).wrapping_sub(1) as i32);
    }

    #[test]
    fn signed_division_wraps_like_wrapping_div() {
        let src = "fun d(a: i32, b: i32) -> i32 {\n    return a / b\n}\n";
        let d = |a: i32, b: i32| i32_of(call(src, "d", &[Val::I32(a), Val::I32(b)]));
        assert_eq!(d(i32::MIN, -1), i32::MIN.wrapping_div(-1));
        assert_eq!(d(-7, 2), -7 / 2);
    }

    #[test]
    fn unsigned_operations_are_unsigned() {
        let max = u32::MAX as i32;
        let src = "fun d(a: u32, b: u32) -> u32 {\n    return a / b\n}\n";
        assert_eq!(
            i32_of(call(src, "d", &[Val::I32(max), Val::I32(2)])),
            (u32::MAX / 2) as i32
        );
        let src = "fun lt(a: u32, b: u32) -> bool {\n    return a < b\n}\n";
        assert_eq!(i32_of(call(src, "lt", &[Val::I32(max), Val::I32(1)])), 0);
    }

    #[test]
    fn casts_keep_the_low_bits_then_extend() {
        let one = |ty_in: &str, ty_out: &str, arg: Val| {
            let src = format!("fun c(x: {ty_in}) -> {ty_out} {{\n    return x as {ty_out}\n}}\n");
            call(&src, "c", &[arg])
        };
        assert_eq!(i32_of(one("i64", "u8", Val::I64(300))), 300i64 as u8 as i32);
        assert_eq!(i32_of(one("i64", "u8", Val::I64(-1))), -1i64 as u8 as i32);
        assert_eq!(i32_of(one("u8", "i8", Val::I32(200))), 200u8 as i8 as i32);
        assert_eq!(i32_of(one("i8", "u32", Val::I32(-1))), -1i8 as u32 as i32);
        assert_eq!(one("i8", "i64", Val::I32(-1)).i64(), Some(-1));
        assert_eq!(one("u32", "i64", Val::I32(-1)).i64(), Some(u32::MAX as i64));
        assert_eq!(
            i32_of(one("i64", "i16", Val::I64(40000))),
            40000i64 as i16 as i32
        );
    }

    #[test]
    fn float_to_sized_integer_saturates_like_rust() {
        // What Rust's `as` gives, computed at run time.
        fn rust_u8(x: f64) -> u8 {
            x as u8
        }
        for x in [300.7f64, -3.0, f64::NAN] {
            let want = rust_u8(x);
            let src = "fun c(x: f64) -> u8 {\n    return x as u8\n}\n";
            assert_eq!(
                i32_of(call(src, "c", &[Val::F64(x.to_bits())])),
                want as i32,
                "{x}"
            );
        }
        let src = "fun c(x: f64) -> i8 {\n    return x as i8\n}\n";
        assert_eq!(
            i32_of(call(src, "c", &[Val::F64((-1e9f64).to_bits())])),
            -1e9f64 as i8 as i32
        );
    }

    #[test]
    fn arguments_out_of_range_are_brought_into_range_at_the_boundary() {
        // A host passing 300 for a `u8` gets what `300 as u8` gives.
        let src = "fun id(a: u8) -> i64 {\n    return a as i64\n}\n";
        assert_eq!(
            call(src, "id", &[Val::I32(300)]).i64(),
            Some(300i32 as u8 as i64)
        );
    }

    #[test]
    fn mixing_widths_is_a_compile_error() {
        for src in [
            "fun m(a: i32, b: i64) -> i64 {\n    return a + b\n}\n",
            "fun m(a: u8, b: i8) -> i8 {\n    return a + b\n}\n",
            "fun m(a: u16, b: u32) -> bool {\n    return a < b\n}\n",
        ] {
            let err = build(src).expect_err(src);
            assert!(err.contains("as"), "suggests a cast: {err}");
        }
    }

    #[test]
    fn a_literal_out_of_range_is_a_compile_error() {
        assert!(build("fun l() -> u8 {\n    return 300\n}\n").is_err());
        assert!(build("fun l() -> i8 {\n    let x: i8 = 200\n    return x\n}\n").is_err());
        assert!(build("fun l() -> u8 {\n    return -1\n}\n").is_err());
        assert_eq!(
            i32_of(call("fun l() -> u8 {\n    return 255\n}\n", "l", &[])),
            255
        );
        assert_eq!(
            i32_of(call("fun l() -> i8 {\n    return -128\n}\n", "l", &[])),
            -128
        );
    }

    #[test]
    fn the_old_emitter_refuses_sized_arithmetic_rather_than_not_wrap() {
        let src = "fun f(a: u8) -> u8 {\n    return a + 1\n}\n";
        let file = parse_dol_file(src).expect("parse");
        assert!(WasmCompiler::new()
            .with_hir_emitter(false)
            .compile_file(&file)
            .is_err());
    }
}

/// No implicit numeric conversion (decision 2026-12-22, Rust's rule):
/// integers and floats do not mix, and an integer literal is not a float
/// literal (`x * 2` on an `f64` is `x * 2.0`). Write `as`.
mod no_int_float_mixing {
    use super::*;

    fn err(src: &str) -> String {
        WasmCompiler::new()
            .compile_file(&parse_dol_file(src).expect("parse"))
            .expect_err(src)
            .message
    }

    fn ok(src: &str) {
        WasmCompiler::new()
            .compile_file(&parse_dol_file(src).expect("parse"))
            .unwrap_or_else(|e| panic!("{src}: {}", e.message));
    }

    #[test]
    fn mixing_is_an_error_that_suggests_as() {
        for src in [
            "fun f(a: i64, b: f64) -> f64 {\n    return a + b\n}\n",
            "fun f(a: f64, b: u8) -> bool {\n    return a < b\n}\n",
            "fun f(a: i64) -> f64 {\n    return a\n}\n",
            "fun f(a: f64) -> i64 {\n    let x: i64 = a\n    return x\n}\n",
            "fun g(x: f64) -> f64 {\n    return x\n}\nfun f(a: i64) -> f64 {\n    return g(a)\n}\n",
        ] {
            let e = err(src);
            assert!(e.contains("as"), "{src}: {e}");
        }
    }

    #[test]
    fn an_integer_literal_is_not_a_float() {
        for src in [
            "fun f(x: f64) -> f64 {\n    return x * 2\n}\n",
            "fun f(x: f64) -> bool {\n    return x < 1\n}\n",
            "fun f() -> f64 {\n    return 3\n}\n",
            "fun g(x: f64) -> f64 {\n    return x\n}\nfun f() -> f64 {\n    return g(1)\n}\n",
        ] {
            let e = err(src);
            assert!(e.contains(".0"), "suggests a float literal: {src}: {e}");
        }
        assert!(!err("fun f() -> i64 {\n    let x: i64 = 1.5\n    return x\n}\n").is_empty());
    }

    /// Assignment follows the same rule; it once accepted any number.
    #[test]
    fn assignment_does_not_convert() {
        for src in [
            "fun f(a: i32) -> i64 {\n    let x: i64 = 0\n    x = a\n    return x\n}\n",
            "fun f() -> i64 {\n    let x: i64 = 0\n    x = 1.5\n    return x\n}\n",
            "fun f() -> f64 {\n    let x: f64 = 0.0\n    x = 1\n    return x\n}\n",
        ] {
            let e = err(src);
            assert!(e.contains("as") || e.contains(".0"), "{src}: {e}");
        }
        ok("fun f(a: i32) -> i64 {\n    let x: i64 = 0\n    x = a as i64\n    return x\n}\n");
    }

    #[test]
    fn written_conversions_compile() {
        ok("fun f(x: f64) -> f64 {\n    return x * 2.0\n}\n");
        ok("fun f(a: i64, b: f64) -> f64 {\n    return a as f64 + b\n}\n");
        ok("fun f(a: f64) -> i64 {\n    return a as i64\n}\n");
        ok("fun f() -> f64 {\n    let y: f64 = 1.0\n    return y\n}\n");
    }
}

/// Docs are a `dol-check` rule, not a compile rule: the WASM compiler (and so
/// the browser REPL) accepts a gen with no docs block. Negative oracle: a
/// missing docs block never stops a module compiling or running.
mod docs_not_required_to_compile {
    use super::*;

    #[test]
    fn a_gen_without_docs_compiles_and_runs() {
        let src = "gen Point { x: i64  y: i64 }\n\nfun main() -> i64 {\n    let p = Point { x: 2, y: 3 }\n    return p.x + p.y\n}\n";
        let file = parse_dol_file(src).expect("parse");
        let wasm = WasmCompiler::new()
            .compile_file(&file)
            .expect("a missing docs block must not stop compilation");
        let rt = WasmRuntime::new().expect("runtime");
        let mut module = rt.load(&wasm).expect("load");
        let out = module.call("main", &[]).expect("run");
        assert_eq!(out[0].i64(), Some(5));
    }
}

// ============================================
// Deontic norms (roadmap L5, RFC 0008)
// ============================================

/// Roles, actions and norms compile into the world: a prohibited action is
/// refused and logged, an override lifts a prohibition, a missed obligation
/// is logged and sanctioned, and `permit spirit` becomes the
/// `dol.capabilities.v1` section. Expected events come from RFC 0008 §5 and
/// §8 and the commons world's documented script, never from the compiler.
mod deontic_norms {
    use metadol::parse_dol_file;
    use metadol::wasm::WasmCompiler;
    use wasmtime::{Engine, Instance, Linker, Module, Store};

    const SOURCE: &str = include_str!("../worlds/spirits/commons-grazing/commons.dol");
    const COMMITTED: &[u8] = include_bytes!("../worlds/spirits/commons-grazing/commons.wasm");
    const COMMITTED_FREE: &[u8] =
        include_bytes!("../worlds/spirits/commons-grazing/commons-free.wasm");
    const NORMS_START: &str = "// ---- norms ----\n";
    const NORMS_END: &str = "// ---- end of norms ----\n";

    const OBLIGATION_MISSED: u16 = 0x8004;
    const ACTION_REFUSED: u16 = 0x8006;
    const SANCTION_APPLIED: u16 = 0x8007;

    /// commons.dol with everything between the norm markers cut out.
    fn without_norms(src: &str) -> String {
        let a = src.find(NORMS_START).expect("norms start marker");
        let b = src.find(NORMS_END).expect("norms end marker") + NORMS_END.len();
        format!("{}{}", &src[..a], &src[b..])
    }

    fn compile(src: &str) -> (Vec<u8>, Vec<String>) {
        let file = parse_dol_file(src).expect("parses");
        let mut c = WasmCompiler::new();
        let wasm = c
            .compile_file(&file)
            .unwrap_or_else(|e| panic!("compiles: {e}"));
        assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
        (wasm, c.warnings().to_vec())
    }

    fn compile_err(src: &str) -> String {
        let file = match parse_dol_file(src) {
            Ok(f) => f,
            Err(e) => return e.to_string(),
        };
        match WasmCompiler::new().compile_file(&file) {
            Ok(_) => String::new(),
            Err(e) => e.to_string(),
        }
    }

    /// A log record: tick, kind, aux, subject, value.
    type Rec = (u64, u16, u16, u32, [i32; 3]);

    struct World {
        store: Store<()>,
        inst: Instance,
    }

    impl World {
        fn new(wasm: &[u8]) -> World {
            let engine = Engine::default();
            let module = Module::new(&engine, wasm).expect("valid module");
            let mut linker = Linker::new(&engine);
            // No rules in these worlds: every check holds.
            linker
                .func_wrap("vudo_world_v1", "host_rule_check", |_: i32| -> i32 { 1 })
                .unwrap();
            let mut store = Store::new(&engine, ());
            let inst = linker.instantiate(&mut store, &module).expect("links");
            World { store, inst }
        }

        fn call(&mut self, name: &str) -> i32 {
            self.inst
                .get_typed_func::<(), i32>(&mut self.store, name)
                .unwrap_or_else(|_| panic!("exports {name}"))
                .call(&mut self.store, ())
                .unwrap()
        }

        fn bytes(&mut self, ptr: usize, len: usize) -> Vec<u8> {
            let mem = self.inst.get_memory(&mut self.store, "memory").unwrap();
            mem.data(&self.store)[ptr..ptr + len].to_vec()
        }

        fn log(&mut self) -> Vec<Rec> {
            let ptr = self.call("input_log_ptr") as usize;
            let len = self.call("input_log_len") as usize;
            let log = self.bytes(ptr, len);
            assert_eq!(&log[0..4], b"VCIL");
            assert_eq!(u16::from_le_bytes([log[4], log[5]]), 3, "VCIL v3");
            assert_eq!(&log[12..16], &[0; 4], "nothing dropped");
            let n = u32::from_le_bytes(log[8..12].try_into().unwrap()) as usize;
            assert_eq!(len, 48 + 32 * n);
            (0..n)
                .map(|i| {
                    let r = &log[48 + 32 * i..80 + 32 * i];
                    let v = |o: usize| i32::from_le_bytes(r[o..o + 4].try_into().unwrap());
                    assert_eq!(&r[16..20], &[0; 4], "record {i}: reserved");
                    (
                        u64::from_le_bytes(r[0..8].try_into().unwrap()),
                        u16::from_le_bytes([r[8], r[9]]),
                        u16::from_le_bytes([r[10], r[11]]),
                        u32::from_le_bytes(r[12..16].try_into().unwrap()),
                        [v(20), v(24), v(28)],
                    )
                })
                .collect()
        }
    }

    fn events(log: &[Rec]) -> Vec<Rec> {
        log.iter().copied().filter(|r| r.1 & 0x8000 != 0).collect()
    }

    /// The commons state after each tick: (plot 1, plot 2, fines of 2, fines of 3).
    fn run_commons(wasm: &[u8], ticks: u64) -> (Vec<Rec>, Vec<[i64; 4]>) {
        let mut w = World::new(wasm);
        assert_eq!(w.call("init"), 0);
        let mut states = Vec::new();
        for t in 1..=ticks {
            assert_eq!(w.call("tick"), 0, "tick {t}");
            let ptr = w.call("state_bytes_ptr") as usize;
            let b = w.bytes(ptr, 68);
            assert_eq!(&b[20..24], b"CMNS");
            assert_eq!(u64::from_le_bytes(b[28..36].try_into().unwrap()), t);
            let f = |o: usize| i64::from_le_bytes(b[o..o + 8].try_into().unwrap());
            states.push([f(36), f(44), f(52), f(60)]);
        }
        (w.log(), states)
    }

    #[test]
    fn commons_compiles_to_the_committed_wasm() {
        assert!(
            compile(SOURCE).0 == COMMITTED,
            "commons.wasm drift: run worlds/spirits/commons-grazing/build.sh and commit"
        );
        assert!(
            compile(&without_norms(SOURCE)).0 == COMMITTED_FREE,
            "commons-free.wasm drift: run worlds/spirits/commons-grazing/build.sh and commit"
        );
    }

    /// RFC 0008 §11, done when: the refusal at the tick the herder exceeds
    /// the quota, the warden's relief, the missed report at due + 1 with
    /// its sanction, and the fine in the state.
    #[test]
    fn commons_day_refuses_relieves_and_fines_at_the_scripted_ticks() {
        let (log, states) = run_commons(COMMITTED, 20);
        let inputs: Vec<u64> = log.iter().filter(|r| r.1 == 0).map(|r| r.0).collect();
        assert_eq!(
            inputs,
            (1..=20).collect::<Vec<_>>(),
            "one input record per tick"
        );
        assert_eq!(
            events(&log),
            [
                // herder 3 at tick 3: 30 + 20 > 40; commons.quota (1), graze (0)
                (3, ACTION_REFUSED, 0, 1, [3, 0, 0]),
                // herder 3 grazed at tick 4, due 14, never reported
                (15, OBLIGATION_MISSED, 0, 2, [3, 0, 14]),
                (15, SANCTION_APPLIED, 0, 2, [3, 0, 14]),
            ]
        );
        for e in events(&log) {
            let at = log.iter().position(|r| *r == e).unwrap();
            let input = log[..at].iter().rev().find(|r| r.1 == 0).unwrap();
            assert_eq!(input.0, e.0, "{e:?} follows its tick's input record");
        }
        // plot 1: 30 at tick 1, the refused 20 never lands, the warden's 20 does
        assert_eq!(states[0], [30, 0, 0, 0]);
        assert_eq!(states[2], [30, 0, 0, 0], "the quota holds against herder 3");
        assert_eq!(states[3], [30, 10, 0, 0]);
        assert_eq!(
            states[4],
            [50, 10, 0, 0],
            "the warden's relief overrides the quota"
        );
        assert_eq!(
            states[13],
            [50, 10, 0, 0],
            "no fine while the report is not yet due"
        );
        assert_eq!(states[14], [50, 10, 0, 1], "herder 3 fined at tick 15");
        assert_eq!(states[19], [50, 10, 0, 1], "herder 2 reported: never fined");
    }

    /// Same inputs, no norms: none of the norm events, and nothing refused.
    #[test]
    fn commons_without_norms_records_no_norm_event() {
        let (log, states) = run_commons(COMMITTED_FREE, 20);
        assert_eq!(events(&log), []);
        assert_eq!(log.len(), 20);
        assert_eq!(states[19], [70, 10, 0, 0]);
    }

    /// `permit spirit to use world.time.v1 fuel 50_000_000`: deterministic
    /// CBOR `{"fuel_max": 50000000, "host_caps": ["world.time.v1"]}`.
    #[test]
    fn the_host_grant_is_the_capabilities_section() {
        let mut want = vec![0xa2, 0x68];
        want.extend(b"fuel_max");
        want.extend([0x1a, 0x02, 0xfa, 0xf0, 0x80]);
        want.push(0x69);
        want.extend(b"host_caps");
        want.extend([0x81, 0x6d]);
        want.extend(b"world.time.v1");
        let section = |wasm: &[u8]| {
            wasmparser::Parser::new(0)
                .parse_all(wasm)
                .filter_map(|p| match p.unwrap() {
                    wasmparser::Payload::CustomSection(c) if c.name() == "dol.capabilities.v1" => {
                        Some(c.data().to_vec())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(section(COMMITTED), [want]);
        assert!(section(COMMITTED_FREE).is_empty(), "no grant, no section");
    }

    #[test]
    fn roles_are_exported_as_predicates() {
        let mut w = World::new(COMMITTED);
        let mut role = |name: &str, a: i64| {
            w.inst
                .get_typed_func::<i64, i32>(&mut w.store, name)
                .unwrap()
                .call(&mut w.store, a)
                .unwrap()
        };
        assert_eq!(role("dol_role.commons.herder", 2), 1);
        assert_eq!(role("dol_role.commons.herder", 7), 0);
        assert_eq!(role("dol_role.commons.warden", 1), 1);
        assert_eq!(role("dol_role.commons.warden", 2), 0);
    }

    /// A small world: actor 5 is a member; `script(t)` runs at tick t.
    fn world(norms: &str, script: &str) -> String {
        format!(
            r#"sex var T: i64 = 0
sex var PAID: i64 = 0
sex var FINED: i64 = 0

role club.member(a: i64) {{
    holds {{ a == 5 || a == 6 }}
}}

docs {{
    Members of the club.
}}

action enter(by: i64, room: i64) {{
}}

action pay(by: i64, room: i64) {{
    PAID = PAID + 1
}}

{norms}

sex fun script(t: i64) {{
    let ran = true
{script}}}

sex fun tick() -> i32 {{
    T = T + 1
    begin_tick(T)
    script(T)
    check_rules(T)
    return 0
}}

fun fined() -> i64 {{
    return FINED
}}
"#
        )
    }

    fn run(src: &str, ticks: u64) -> (Vec<Rec>, i64) {
        let (wasm, _) = compile(src);
        let mut w = World::new(&wasm);
        for _ in 0..ticks {
            assert_eq!(w.call("tick"), 0);
        }
        let fined = w
            .inst
            .get_typed_func::<(), i64>(&mut w.store, "fined")
            .unwrap()
            .call(&mut w.store, ())
            .unwrap();
        (w.log(), fined)
    }

    const PAY: &str = r#"norm club.pay {
    oblige club.member to pay(by, room) after enter(by, room) within 2 ticks else {
        FINED = FINED + 1
    }
}

docs {
    A member pays for the room they entered within two ticks.
}"#;

    #[test]
    fn an_obligation_is_discharged_only_by_the_same_actor_and_shared_binding() {
        // tick 1: 5 enters room 1 (due 3); tick 2: 5 pays for room 2, 6 pays
        // for room 1; neither discharges it, so it is missed at tick 4.
        let script = "    if t == 1 {\n        ran = enter(5, 1)\n    }\n    if t == 2 {\n        ran = pay(5, 2)\n        ran = pay(6, 1)\n    }\n";
        let (log, fined) = run(&world(PAY, script), 6);
        assert_eq!(
            events(&log),
            [
                (4, OBLIGATION_MISSED, 0, 0, [5, 0, 3]),
                (4, SANCTION_APPLIED, 0, 0, [5, 0, 3]),
            ]
        );
        assert_eq!(fined, 1);
        // paying for room 1 at the due tick discharges it
        let script = "    if t == 1 {\n        ran = enter(5, 1)\n    }\n    if t == 3 {\n        ran = pay(5, 1)\n    }\n";
        let (log, fined) = run(&world(PAY, script), 6);
        assert_eq!(events(&log), []);
        assert_eq!(fined, 0);
    }

    #[test]
    fn paying_after_the_due_tick_does_not_erase_the_miss() {
        let script = "    if t == 1 {\n        ran = enter(5, 1)\n    }\n    if t == 4 {\n        ran = pay(5, 1)\n    }\n";
        let (log, fined) = run(&world(PAY, script), 6);
        assert_eq!(
            events(&log),
            [
                (4, OBLIGATION_MISSED, 0, 0, [5, 0, 3]),
                (4, SANCTION_APPLIED, 0, 0, [5, 0, 3]),
            ]
        );
        assert_eq!(fined, 1);
    }

    #[test]
    fn one_call_discharges_the_oldest_obligation_only() {
        // two entries (due 3 and 4), one payment at tick 3: the tick-1 entry
        // is discharged, the tick-2 entry is missed at tick 5.
        let script = "    if t == 1 {\n        ran = enter(5, 1)\n    }\n    if t == 2 {\n        ran = enter(5, 1)\n    }\n    if t == 3 {\n        ran = pay(5, 1)\n    }\n";
        let (log, _) = run(&world(PAY, script), 6);
        assert_eq!(
            events(&log),
            [
                (5, OBLIGATION_MISSED, 0, 0, [5, 0, 4]),
                (5, SANCTION_APPLIED, 0, 0, [5, 0, 4]),
            ]
        );
    }

    #[test]
    fn a_missed_obligation_without_a_sanction_records_only_the_miss() {
        let norm = "norm club.pay {\n    oblige club.member to pay(by, room) after enter(by, room) within 0 ticks\n}\n\ndocs {\n    Pay on entry.\n}";
        let script = "    if t == 2 {\n        ran = enter(6, 9)\n    }\n";
        let (log, fined) = run(&world(norm, script), 4);
        assert_eq!(events(&log), [(3, OBLIGATION_MISSED, 0, 0, [6, 0, 2])]);
        assert_eq!(fined, 0);
    }

    #[test]
    fn missed_obligations_are_logged_in_due_then_norm_then_creation_order() {
        let norms = format!(
            "{PAY}\n\nnorm club.a_quick {{\n    oblige club.member to pay(by, room) after enter(by, room) within 1 ticks\n}}\n\ndocs {{\n    A faster rule.\n}}"
        );
        // tick 1: 6 enters 1, 5 enters 2. club.a_quick (0) is due 2, club.pay (1) due 3.
        let script =
            "    if t == 1 {\n        ran = enter(6, 1)\n        ran = enter(5, 2)\n    }\n";
        let (log, fined) = run(&world(&norms, script), 5);
        assert_eq!(
            events(&log),
            [
                (3, OBLIGATION_MISSED, 0, 0, [6, 0, 2]),
                (3, OBLIGATION_MISSED, 0, 0, [5, 0, 2]),
                (4, OBLIGATION_MISSED, 0, 1, [6, 0, 3]),
                (4, SANCTION_APPLIED, 0, 1, [6, 0, 3]),
                (4, OBLIGATION_MISSED, 0, 1, [5, 0, 3]),
                (4, SANCTION_APPLIED, 0, 1, [5, 0, 3]),
            ]
        );
        assert_eq!(fined, 2);
    }

    #[test]
    fn a_full_obligation_table_records_the_overflow_at_once() {
        // 4,097 entries in one tick: the last finds the table full.
        let script = "    let i = 0\n    if t == 1 {\n        while i < 4097 {\n            ran = enter(5, i)\n            i = i + 1\n        }\n    }\n";
        let (log, fined) = run(&world(PAY, script), 1);
        assert_eq!(
            events(&log),
            [
                (1, OBLIGATION_MISSED, 1, 0, [5, 0, 3]),
                (1, SANCTION_APPLIED, 0, 0, [5, 0, 3]),
            ]
        );
        assert_eq!(fined, 1);
    }

    #[test]
    fn a_permit_and_a_prohibit_without_overrides_refuse_and_warn() {
        let norms = "norm club.closed {\n    prohibit club.member to enter(by, room) when { room == 2 }\n}\n\ndocs {\n    Room 2 is closed.\n}\n\nnorm club.open {\n    permit club.member to enter(by, room)\n}\n\ndocs {\n    Members may enter.\n}";
        let script =
            "    if t == 1 {\n        ran = enter(6, 2)\n        ran = enter(6, 1)\n    }\n";
        let src = world(norms, script);
        let (_, warnings) = compile(&src);
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("`club.open` (permit) and `club.closed` (prohibit)")),
            "{warnings:?}"
        );
        let (log, _) = run(&src, 1);
        assert_eq!(events(&log), [(1, ACTION_REFUSED, 0, 0, [6, 0, 0])]);
    }

    #[test]
    fn overrides_are_transitive() {
        let norms = "norm club.a {\n    prohibit club.member to enter(by, room)\n}\n\ndocs {\n    No one enters.\n}\n\nnorm club.b {\n    prohibit club.member to enter(by, room) when { by == 6 } overrides club.a\n}\n\ndocs {\n    Only 6 is kept out.\n}\n\nnorm club.c {\n    permit club.member to enter(by, room) when { room == 7 } overrides club.b\n}\n\ndocs {\n    Room 7 is open to all members.\n}";
        // 5 → only club.a applies... and is overridden only if b applies: refused.
        // 6 into 7: a, b, c apply; c removes b and (transitively) a: ran.
        // 6 into 1: a and b apply; b removes a; b refuses.
        let script = "    if t == 1 {\n        ran = enter(5, 1)\n        ran = enter(6, 7)\n        ran = enter(6, 1)\n    }\n";
        let (log, _) = run(&world(norms, script), 1);
        assert_eq!(
            events(&log),
            [
                (1, ACTION_REFUSED, 0, 0, [5, 0, 0]),
                (1, ACTION_REFUSED, 0, 1, [6, 0, 0]),
            ]
        );
    }

    #[test]
    fn an_action_returns_whether_it_ran_and_a_refused_one_triggers_nothing() {
        let norms = format!(
            "{PAY}\n\nnorm club.no_room_3 {{\n    prohibit club.member to enter(by, room) when {{ room == 3 }}\n}}\n\ndocs {{\n    Room 3 is closed.\n}}"
        );
        let script = "    if t == 1 {\n        if enter(5, 3) {\n            FINED = FINED + 100\n        }\n    }\n";
        let (log, fined) = run(&world(&norms, script), 5);
        // club.no_room_3 sorts before club.pay: norm index 0
        assert_eq!(events(&log), [(1, ACTION_REFUSED, 0, 0, [5, 0, 0])]);
        assert_eq!(fined, 0, "refused: returned false, no obligation");
    }

    #[test]
    fn a_negative_actor_is_split_into_low_and_high_words() {
        let norms = "role club.anyone(a: i64) {\n    holds { true }\n}\n\ndocs {\n    Everyone.\n}\n\nnorm club.none {\n    prohibit club.anyone to enter(by, room)\n}\n\ndocs {\n    No one enters.\n}";
        let script = "    if t == 1 {\n        ran = enter(-2, 1)\n    }\n";
        let (log, _) = run(&world(norms, script), 1);
        assert_eq!(events(&log), [(1, ACTION_REFUSED, 0, 0, [-2, -1, 0])]);
    }

    #[test]
    fn norm_mistakes_are_compile_errors() {
        let cases: &[(&str, &str)] = &[
            (
                "norm club.x {\n    prohibit club.member to leave(by)\n}\n\ndocs {\n    D.\n}",
                "`leave` is not an action",
            ),
            (
                "norm club.x {\n    prohibit club.guest to enter(by, room)\n}\n\ndocs {\n    D.\n}",
                "`club.guest` is not a role",
            ),
            (
                "norm club.x {\n    prohibit club.member to enter(by)\n}\n\ndocs {\n    D.\n}",
                "takes 2 parameter(s), the norm names 1",
            ),
            (
                "norm club.x {\n    prohibit club.member to enter(by, by)\n}\n\ndocs {\n    D.\n}",
                "names two parameters",
            ),
            (
                "norm club.x {\n    prohibit club.member to enter(by, room) when { PAID = 1 }\n}\n\ndocs {\n    D.\n}",
                "",
            ),
            (
                "norm club.x {\n    prohibit club.member to enter(by, room) when { pay(by, room) }\n}\n\ndocs {\n    D.\n}",
                "`when`",
            ),
            (
                "norm club.x {\n    oblige club.member to pay(who, room) after enter(by, room) within 2 ticks\n}\n\ndocs {\n    D.\n}",
                "name both actors `by`",
            ),
            (
                "norm club.x {\n    oblige club.member to pay(by, room) after enter(by, room) within 2 ticks else {\n        let r = pay(by, room)\n    }\n}\n\ndocs {\n    D.\n}",
                "a sanction may not call the action `pay`",
            ),
            (
                "norm club.x {\n    prohibit club.member to enter(by, room) overrides club.y\n}\n\ndocs {\n    D.\n}\n\nnorm club.y {\n    permit club.member to enter(by, room) overrides club.x\n}\n\ndocs {\n    D.\n}",
                "through a cycle",
            ),
            (
                "norm club.x {\n    prohibit club.member to enter(by, room) overrides club.y\n}\n\ndocs {\n    D.\n}\n\nnorm club.y {\n    permit club.member to pay(by, room)\n}\n\ndocs {\n    D.\n}",
                "both must govern the same action",
            ),
            (
                "norm club.x {\n    permit spirit to use world.teleport.v1\n}\n\ndocs {\n    D.\n}",
                "`world.teleport.v1` is not a world ABI family",
            ),
            (
                "norm club.x {\n    permit spirit to use world.time.v1\n}\n\ndocs {\n    D.\n}\n\nnorm club.y {\n    permit spirit to use world.render.v1\n}\n\ndocs {\n    D.\n}",
                "one norm per module may",
            ),
            (
                "norm club.x {\n    permit spirit to use world.time.v1 valid from 20 until 10\n}\n\ndocs {\n    D.\n}",
                "is empty",
            ),
        ];
        for (norm, want) in cases {
            let e = compile_err(&world(norm, ""));
            assert!(!e.is_empty(), "accepted:\n{norm}");
            assert!(e.contains(want), "{norm}\n→ {e}");
        }
    }

    #[test]
    fn the_compilers_names_are_reserved_and_props_still_compile() {
        let src = world(PAY, "") + "\nfun dol_ob_scan(t: i64) -> i64 {\n    return t\n}\n";
        assert!(compile_err(&src).contains("`dol_ob_scan`: this name belongs to the compiler"));
        // a decided prop's helper (`dol_decide_…`) is not one of them
        let src = world(PAY, "")
            + "\nfun small(x: i64) -> prop {\n    x < 10\n}\n\nfun is_small(x: i64) -> bool {\n    return decide(small(x))\n}\n";
        compile(&src);
    }

    #[test]
    fn a_world_with_norms_must_begin_and_check_its_ticks() {
        let src = world(PAY, "").replace("    begin_tick(T)\n", "");
        assert!(compile_err(&src).contains("calls `begin_tick(tick)`"));
        let src = world(PAY, "").replace("    check_rules(T)\n", "");
        assert!(compile_err(&src).contains("calls `check_rules(tick)`"));
    }

    #[test]
    fn roles_and_actions_are_typed() {
        for (decl, want) in [
            (
                "role club.odd(a: i64) {\n    holds { a + 1 }\n}\n\ndocs {\n    D.\n}",
                "holds",
            ),
            (
                "role club.odd(a: i32) {\n    holds { a == 1 }\n}\n\ndocs {\n    D.\n}",
                "is an i64 id",
            ),
            (
                "norm club.x {\n    prohibit club.member to enter(by, room) when { room }\n}\n\ndocs {\n    D.\n}",
                "when",
            ),
        ] {
            let e = compile_err(&world(decl, ""));
            assert!(e.contains(want), "{decl}\n→ {e}");
        }
        let e = compile_err(&world("", "").replace(
            "action pay(by: i64, room: i64)",
            "action pay(by: i64, room: bool)",
        ));
        assert!(e.contains("parameter `room` must be i64"), "{e}");
        let e = compile_err(&world("", "").replace(
            "action pay(by: i64, room: i64) {",
            "action pay(by: i64, room: i64) -> i64 {",
        ));
        assert!(e.contains("declares a result"), "{e}");
    }

    #[test]
    fn role_action_and_norm_stay_usable_as_names() {
        let src = "fun norm(role: i64) -> i64 {\n    let action = role + 1\n    return action\n}\n";
        let (wasm, _) = compile(src);
        let engine = Engine::default();
        let module = Module::new(&engine, &wasm).unwrap();
        let mut store = Store::new(&engine, ());
        let inst = Instance::new(&mut store, &module, &[]).unwrap();
        let f = inst.get_typed_func::<i64, i64>(&mut store, "norm").unwrap();
        assert_eq!(f.call(&mut store, 41).unwrap(), 42);
    }
}

// ============================================
// World snapshot and restore (RFC 0009)
// ============================================

/// A world that defines `restored()` gets `snapshot`, `snapshot_ptr`,
/// `scratch_ptr` and `restore`. The snapshot holds named state, so it
/// restores into a changed module; restore is strict and all-or-nothing.
/// Expected bytes come from RFC 0009 §2's layout, never from the compiler.
mod world_snapshot {
    use metadol::parse_dol_file;
    use metadol::wasm::WasmCompiler;
    use wasmtime::{Engine, Instance, Linker, Module, Store};

    const COMMONS: &[u8] = include_bytes!("../worlds/spirits/commons-grazing/commons.wasm");
    const COMMONS_FREE: &[u8] =
        include_bytes!("../worlds/spirits/commons-grazing/commons-free.wasm");

    const INVALID_ARGUMENT: i32 = -2;
    const VERSION_MISMATCH: i32 = -5;

    fn compile(src: &str) -> Vec<u8> {
        let file = parse_dol_file(src).expect("parses");
        let mut c = WasmCompiler::new();
        let wasm = c
            .compile_file(&file)
            .unwrap_or_else(|e| panic!("compiles: {e}"));
        assert!(c.ast_fallbacks().is_empty(), "{:?}", c.ast_fallbacks());
        wasm
    }

    fn compile_err(src: &str) -> String {
        let file = match parse_dol_file(src) {
            Ok(f) => f,
            Err(e) => return e.to_string(),
        };
        match WasmCompiler::new().compile_file(&file) {
            Ok(_) => String::new(),
            Err(e) => e.to_string(),
        }
    }

    struct World {
        store: Store<()>,
        inst: Instance,
    }

    impl World {
        fn new(wasm: &[u8]) -> World {
            let engine = Engine::default();
            let module = Module::new(&engine, wasm).expect("valid module");
            let mut linker = Linker::new(&engine);
            linker
                .func_wrap("vudo_world_v1", "host_rule_check", |_: i32| -> i32 { 1 })
                .unwrap();
            let mut store = Store::new(&engine, ());
            let inst = linker.instantiate(&mut store, &module).expect("links");
            World { store, inst }
        }

        fn call(&mut self, name: &str) -> i32 {
            self.inst
                .get_typed_func::<(), i32>(&mut self.store, name)
                .unwrap_or_else(|_| panic!("exports {name}"))
                .call(&mut self.store, ())
                .unwrap()
        }

        fn call1(&mut self, name: &str, a: i32) -> i32 {
            self.inst
                .get_typed_func::<i32, i32>(&mut self.store, name)
                .unwrap_or_else(|_| panic!("exports {name}"))
                .call(&mut self.store, a)
                .unwrap()
        }

        fn get(&mut self, name: &str) -> i64 {
            self.inst
                .get_typed_func::<(), i64>(&mut self.store, name)
                .unwrap_or_else(|_| panic!("exports {name}"))
                .call(&mut self.store, ())
                .unwrap()
        }

        fn getf(&mut self, name: &str) -> f64 {
            self.inst
                .get_typed_func::<(), f64>(&mut self.store, name)
                .unwrap()
                .call(&mut self.store, ())
                .unwrap()
        }

        fn has(&mut self, name: &str) -> bool {
            self.inst.get_func(&mut self.store, name).is_some()
        }

        fn bytes(&mut self, ptr: usize, len: usize) -> Vec<u8> {
            let mem = self.inst.get_memory(&mut self.store, "memory").unwrap();
            mem.data(&self.store)[ptr..ptr + len].to_vec()
        }

        fn snapshot(&mut self) -> Vec<u8> {
            let n = self.call("snapshot");
            assert!(n >= 32, "snapshot length {n}");
            let p = self.call("snapshot_ptr") as usize;
            self.bytes(p, n as usize)
        }

        /// Writes `snap` into scratch and restores it. A snapshot larger
        /// than any this module accepts gets no scratch (0); `restore` of
        /// that length must refuse it.
        fn restore(&mut self, snap: &[u8]) -> i32 {
            let p = self.call1("scratch_ptr", snap.len() as i32);
            if p == 0 {
                return self.call1("restore", snap.len() as i32);
            }
            let mem = self.inst.get_memory(&mut self.store, "memory").unwrap();
            mem.data_mut(&mut self.store)[p as usize..p as usize + snap.len()]
                .copy_from_slice(snap);
            self.call1("restore", snap.len() as i32)
        }

        fn hash(&mut self) -> Vec<u8> {
            let p = self.call("state_hash_ptr") as usize;
            self.bytes(p, 32)
        }

        fn log(&mut self) -> Vec<(u64, u16)> {
            let p = self.call("input_log_ptr") as usize;
            let n = self.call("input_log_len") as usize;
            let log = self.bytes(p, n);
            let count = u32::from_le_bytes(log[8..12].try_into().unwrap()) as usize;
            (0..count)
                .map(|i| {
                    let r = &log[48 + 32 * i..80 + 32 * i];
                    (
                        u64::from_le_bytes(r[0..8].try_into().unwrap()),
                        u16::from_le_bytes([r[8], r[9]]),
                    )
                })
                .collect()
        }
    }

    /// A world with every kind of scalar state, the hook, and getters.
    /// `extra` adds declarations (more state, a changed type, …).
    fn small(vars: &str) -> String {
        format!(
            r#"{vars}

pub sex fun bump() -> i32 {{
    COUNT = COUNT + 1
    RATE = RATE * 2.0
    if ON {{
        ON = false
    }} else {{
        ON = true
    }}
    return 0
}}

pub sex fun restored() {{
    mem_store_i64(mem_static("derived", 8, 8), COUNT * 10)
}}

pub fun count() -> i64 {{
    return COUNT
}}

pub fun rate() -> f64 {{
    return RATE
}}

pub fun on() -> i64 {{
    if ON {{
        return 1
    }}
    return 0
}}

pub fun derived() -> i64 {{
    return mem_load_i64(mem_static("derived", 8, 8))
}}
"#
        )
    }

    const VARS: &str = "sex var COUNT: i64 = 5\nsex var RATE: f64 = 1\nsex var ON: bool = true\nsex var SMALL: i32 = 7";

    /// One variable entry (RFC 0009 §2).
    fn var(name: &str, code: u32, value: [u8; 8]) -> Vec<u8> {
        let mut e = Vec::new();
        e.extend_from_slice(&(name.len() as u32).to_le_bytes());
        e.extend_from_slice(&code.to_le_bytes());
        e.extend_from_slice(&value);
        e.extend_from_slice(name.as_bytes());
        while e.len() % 8 != 0 {
            e.push(0);
        }
        e
    }

    fn header(vars: u32, obligations: u32, tick: i64, next: i64) -> Vec<u8> {
        let mut h = b"DOLS".to_vec();
        h.extend_from_slice(&1u32.to_le_bytes());
        h.extend_from_slice(&vars.to_le_bytes());
        h.extend_from_slice(&obligations.to_le_bytes());
        h.extend_from_slice(&tick.to_le_bytes());
        h.extend_from_slice(&next.to_le_bytes());
        h
    }

    #[test]
    fn the_snapshot_is_the_named_state_in_the_rfc_layout() {
        let mut w = World::new(&compile(&small(VARS)));
        w.call("bump");
        w.call("bump");
        // Sorted by name: COUNT, ON, RATE, SMALL. Type codes: i64 4, bool
        // 11, f64 10, i32 3. No log and no obligations: tick and next are 0.
        let mut want = header(4, 0, 0, 0);
        want.extend(var("COUNT", 4, 7i64.to_le_bytes()));
        want.extend(var("ON", 11, 1i64.to_le_bytes()));
        want.extend(var("RATE", 10, 4.0f64.to_le_bytes()));
        want.extend(var("SMALL", 3, 7i64.to_le_bytes()));
        assert_eq!(w.snapshot(), want);
    }

    #[test]
    fn restore_sets_every_variable_runs_the_hook_and_round_trips() {
        let wasm = compile(&small(VARS));
        let mut a = World::new(&wasm);
        for _ in 0..3 {
            a.call("bump");
        }
        let snap = a.snapshot();

        let mut b = World::new(&wasm);
        assert_eq!(b.derived_or_zero(), 0);
        assert_eq!(b.restore(&snap), 0);
        assert_eq!(b.get("count"), 8);
        assert_eq!(b.getf("rate"), 8.0);
        assert_eq!(b.get("on"), 0);
        assert_eq!(
            b.get("derived"),
            80,
            "restored() ran after the state was set"
        );
        assert_eq!(b.snapshot(), snap, "snapshot of the restored world");
        // It keeps running from there.
        b.call("bump");
        a.call("bump");
        assert_eq!(b.snapshot(), a.snapshot());
    }

    impl World {
        fn derived_or_zero(&mut self) -> i64 {
            self.get("derived")
        }
    }

    #[test]
    fn a_changed_module_restores_by_name_and_new_state_gets_its_initializer() {
        let mut a = World::new(&compile(&small(VARS)));
        a.call("bump");
        let snap = a.snapshot();
        // The new module declares its state in another order and adds EXTRA.
        let changed = "sex var EXTRA: i64 = 9\nsex var SMALL: i32 = 7\nsex var ON: bool = true\nsex var RATE: f64 = 1\nsex var COUNT: i64 = 5\n\npub sex fun spoil() -> i32 {\n    EXTRA = 100\n    COUNT = 100\n    return 0\n}\n\npub fun extra() -> i64 {\n    return EXTRA\n}";
        let mut b = World::new(&compile(&small(changed)));
        b.call("spoil");
        assert_eq!(b.restore(&snap), 0);
        assert_eq!(b.get("count"), 6);
        assert_eq!(b.get("on"), 0);
        assert_eq!(b.getf("rate"), 2.0);
        assert_eq!(b.get("extra"), 9, "not in the snapshot: its initializer");
    }

    /// Restores `snap` into a world that has run, and checks it was refused
    /// with `status` and nothing changed.
    fn refused(wasm: &[u8], snap: &[u8], status: i32) {
        let mut w = World::new(wasm);
        w.call("bump");
        let before = w.snapshot();
        assert_eq!(w.restore(snap), status);
        assert_eq!(w.snapshot(), before, "a refused restore changes nothing");
        assert_eq!(w.get("derived"), 0, "and does not run the hook");
    }

    #[test]
    fn restore_is_strict_and_all_or_nothing() {
        let wasm = compile(&small(VARS));
        let mut a = World::new(&wasm);
        for _ in 0..3 {
            a.call("bump");
        }
        let snap = a.snapshot();

        // A module without SMALL, and one where SMALL is an i64.
        let dropped = "sex var COUNT: i64 = 5\nsex var RATE: f64 = 1\nsex var ON: bool = true";
        refused(&compile(&small(dropped)), &snap, INVALID_ARGUMENT);
        let retyped =
            "sex var COUNT: i64 = 5\nsex var RATE: f64 = 1\nsex var ON: bool = true\nsex var SMALL: i64 = 7";
        refused(&compile(&small(retyped)), &snap, INVALID_ARGUMENT);

        let at = |s: &mut Vec<u8>, o: usize, v: &[u8]| s[o..o + v.len()].copy_from_slice(v);
        let mut bad = snap.clone();
        at(&mut bad, 0, b"DOLX");
        refused(&wasm, &bad, INVALID_ARGUMENT);
        let mut bad = snap.clone();
        at(&mut bad, 4, &2u32.to_le_bytes());
        refused(&wasm, &bad, VERSION_MISMATCH);
        // ON (the second entry, at 32 + 24) set to 2.
        let mut bad = snap.clone();
        at(&mut bad, 56 + 8, &2i64.to_le_bytes());
        refused(&wasm, &bad, INVALID_ARGUMENT);
        // A nonzero pad byte after "ON".
        let mut bad = snap.clone();
        bad[56 + 16 + 2] = 1;
        refused(&wasm, &bad, INVALID_ARGUMENT);
        // Trailing bytes, a missing tail, a short header.
        let mut bad = snap.clone();
        bad.extend_from_slice(&[0; 8]);
        refused(&wasm, &bad, INVALID_ARGUMENT);
        refused(&wasm, &snap[..snap.len() - 8], INVALID_ARGUMENT);
        refused(&wasm, &snap[..24], INVALID_ARGUMENT);
        // COUNT twice: the first entry repeated in place of the second.
        let mut bad = snap.clone();
        let first = snap[32..56].to_vec();
        at(&mut bad, 56, &first);
        refused(&wasm, &bad, INVALID_ARGUMENT);

        // scratch refuses a negative or oversized length.
        let mut w = World::new(&wasm);
        assert_eq!(w.call1("scratch_ptr", -1), 0);
        assert_eq!(w.call1("scratch_ptr", 1 << 30), 0);
    }

    #[test]
    fn only_a_world_with_restored_gets_the_exports() {
        let src = small(VARS).replace("pub sex fun restored()", "pub sex fun refreshed()");
        let mut w = World::new(&compile(&src));
        for name in ["snapshot", "snapshot_ptr", "scratch_ptr", "restore"] {
            assert!(!w.has(name), "{name} without restored()");
        }
        // Without the hook the names are the author's to use.
        let own = "pub fun snapshot() -> i64 {\n    return 3\n}";
        assert_eq!(World::new(&compile(own)).get("snapshot"), 3);
    }

    #[test]
    fn the_hook_and_the_state_must_fit_a_snapshot() {
        let e = compile_err(&small(VARS).replace("pub sex fun restored()", "pub fun restored()"));
        assert!(e.contains("declare it as `sex fun restored()`"), "{e}");
        let e = compile_err(&small(VARS).replace("restored()", "restored(x: i64)"));
        assert!(e.contains("declare it as `sex fun restored()`"), "{e}");
        let e = compile_err(&format!(
            "{}\npub fun restore(len: i32) -> i32 {{\n    return 0\n}}",
            small(VARS)
        ));
        assert!(e.contains("`restore` is defined by the compiler"), "{e}");
        let e = compile_err(&format!(
            "{}\nfun dol_snap_mine() -> i64 {{\n    return 0\n}}",
            small(VARS)
        ));
        assert!(e.contains("reserved for the snapshot code"), "{e}");
        let e = compile_err(&small(&format!("{VARS}\nsex var NAME: string = \"x\"")));
        assert!(e.contains("scalar `sex var`"), "{e}");
    }

    /// Runs commons to `ticks`, returning the state hash after each tick
    /// (index 0 = after init).
    fn hashes(wasm: &[u8], ticks: u64) -> Vec<Vec<u8>> {
        let mut w = World::new(wasm);
        assert_eq!(w.call("init"), 0);
        let mut out = vec![w.hash()];
        for _ in 0..ticks {
            assert_eq!(w.call("tick"), 0);
            out.push(w.hash());
        }
        out
    }

    fn commons_at(wasm: &[u8], t: u64) -> (World, Vec<u8>) {
        let mut w = World::new(wasm);
        assert_eq!(w.call("init"), 0);
        for _ in 0..t {
            assert_eq!(w.call("tick"), 0);
        }
        let snap = w.snapshot();
        (w, snap)
    }

    /// RFC 0009 §5, done when: a world restored at tick T and run on reaches
    /// the hashes of the uninterrupted run, including an obligation that was
    /// open at T and is missed after it.
    #[test]
    fn commons_restored_at_any_tick_continues_like_the_uninterrupted_run() {
        let whole = hashes(COMMONS, 20);
        let (mut full, _) = commons_at(COMMONS, 20);
        let all = full.log();
        for t in [0u64, 1, 3, 4, 10, 14, 15, 20] {
            let (_, snap) = commons_at(COMMONS, t);
            let mut w = World::new(COMMONS);
            assert_eq!(w.call("init"), 0);
            assert_eq!(w.restore(&snap), 0, "restore at {t}");
            assert_eq!(
                w.hash(),
                whole[t as usize],
                "hash right after restore at {t}"
            );
            assert_eq!(w.get("world_tick"), t as i64);
            for k in t + 1..=20 {
                assert_eq!(w.call("tick"), 0);
                assert_eq!(w.hash(), whole[k as usize], "restored at {t}, tick {k}");
            }
            // The log restarts at T + 1 and records what the whole run did after T.
            let after: Vec<_> = all.iter().copied().filter(|r| r.0 > t).collect();
            assert_eq!(w.log(), after, "log after a restore at {t}");
        }
    }

    #[test]
    fn commons_snapshot_carries_the_open_obligation() {
        // Tick 10: herder 3's report (commons.report_grazing, created at tick
        // 4 by graze(3, 2, 10), due 14) is open; herders 2 and 1 reported.
        let (_, snap) = commons_at(COMMONS, 10);
        let h = |o: usize| i64::from_le_bytes(snap[o..o + 8].try_into().unwrap());
        assert_eq!(
            u32::from_le_bytes(snap[8..12].try_into().unwrap()),
            6,
            "six sex vars"
        );
        assert_eq!(
            u32::from_le_bytes(snap[12..16].try_into().unwrap()),
            1,
            "one open obligation"
        );
        assert_eq!(h(16), 10, "committed tick");
        assert_eq!(h(24), 3, "three obligations were created");
        let key = b"commons.report_grazing: graze(by, plot, head) -> report(by)";
        let ob = snap.len() - 64 - key.len().div_ceil(8) * 8;
        assert_eq!(
            u32::from_le_bytes(snap[ob..ob + 4].try_into().unwrap()) as usize,
            key.len()
        );
        assert_eq!(h(ob + 8), 14, "due");
        assert_eq!(h(ob + 16), 1, "the second obligation created");
        assert_eq!(
            [h(ob + 24), h(ob + 32), h(ob + 40), h(ob + 48), h(ob + 56)],
            [3, 2, 10, 0, 0]
        );
        assert_eq!(&snap[ob + 64..ob + 64 + key.len()], key);
    }

    /// The norm-free twin cannot hold an open obligation, so it refuses a
    /// snapshot with one; with none open, it takes the state.
    #[test]
    fn the_norm_free_twin_takes_commons_state_only_without_open_obligations() {
        let (_, open) = commons_at(COMMONS, 10);
        let mut twin = World::new(COMMONS_FREE);
        assert_eq!(twin.call("init"), 0);
        let before = twin.hash();
        assert_eq!(twin.restore(&open), INVALID_ARGUMENT);
        assert_eq!(twin.hash(), before, "refused: nothing changed");

        let (mut parent, settled) = commons_at(COMMONS, 16);
        assert_eq!(twin.restore(&settled), 0);
        assert_eq!(twin.hash(), parent.hash());
        assert_eq!(twin.call("tick"), 0);
        assert_eq!(parent.call("tick"), 0);
        assert_eq!(twin.hash(), parent.hash());
    }
}

// ============================================
// Generics: monomorphized before emission
// ============================================

mod generics {
    use metadol::parse_dol_file;
    use metadol::wasm::{WasmCompiler, WasmRuntime};

    const HEAD: &str = "module g @ 0.1.0\n";

    const PAIR: &str = "gen Pair<A, B> {\n  first: A\n  second: B\n}\ndocs { Two values. }\n";
    const MAYBE: &str =
        "gen Maybe<T> {\n  type: enum { Nothing, Just(T) }\n}\ndocs { A value or none. }\n";

    fn compile(source: &str) -> Result<Vec<u8>, String> {
        let file = parse_dol_file(&format!("{HEAD}{source}")).expect("parse");
        WasmCompiler::new()
            .compile_file(&file)
            .map_err(|e| e.message)
    }

    fn exports(wasm: &[u8]) -> Vec<String> {
        let mut out = Vec::new();
        for payload in wasmparser::Parser::new(0).parse_all(wasm) {
            if let wasmparser::Payload::ExportSection(s) = payload.unwrap() {
                for e in s {
                    out.push(e.unwrap().name.to_string());
                }
            }
        }
        out
    }

    fn call_i64(source: &str, f: &str) -> i64 {
        let wasm = compile(source).unwrap_or_else(|e| panic!("compile failed: {e}"));
        let mut m = WasmRuntime::new()
            .unwrap()
            .load(&wasm)
            .expect("valid module");
        m.call(f, &[]).unwrap()[0].i64().unwrap()
    }

    fn call_f64(source: &str, f: &str) -> f64 {
        let wasm = compile(source).unwrap_or_else(|e| panic!("compile failed: {e}"));
        let mut m = WasmRuntime::new()
            .unwrap()
            .load(&wasm)
            .expect("valid module");
        m.call(f, &[]).unwrap()[0].f64().unwrap()
    }

    fn compile_error(source: &str) -> String {
        match compile(source) {
            Ok(_) => panic!("expected a compile error"),
            Err(e) => e,
        }
    }

    #[test]
    fn generic_function_gets_one_copy_per_type() {
        let src = "fun id<T>(x: T) -> T {\n  return x\n}\n\
                   fun main() -> f64 {\n  let a: i64 = id(5)\n  let b: i64 = id(a)\n  return id(2.5) + (b as f64)\n}\n";
        assert_eq!(call_f64(src, "main"), 7.5);
        let names = exports(&compile(src).unwrap());
        assert!(names.contains(&"id<i64>".to_string()), "{names:?}");
        assert!(names.contains(&"id<f64>".to_string()), "{names:?}");
        // The generic declaration itself emits nothing.
        assert!(!names.contains(&"id".to_string()), "{names:?}");
    }

    #[test]
    fn unused_generic_function_emits_nothing() {
        let src = "fun id<T>(x: T) -> T {\n  return x\n}\nfun main() -> i64 {\n  return 1\n}\n";
        assert_eq!(exports(&compile(src).unwrap()), vec!["main".to_string()]);
    }

    #[test]
    fn expected_type_chooses_the_type_argument() {
        // `T` is u64 from the annotation, so the literal is a u64.
        let src = "fun id<T>(x: T) -> T {\n  return x\n}\n\
                   fun main() -> i64 {\n  let a: u64 = id(5)\n  return a as i64\n}\n";
        assert_eq!(call_i64(src, "main"), 5);
        // ... and a literal that does not fit the chosen type is an error.
        let e = compile_error(
            "fun id<T>(x: T) -> T {\n  return x\n}\nfun main() -> i64 {\n  let a: u8 = id(300)\n  return 0\n}\n",
        );
        assert!(e.contains("300"), "{e}");
    }

    #[test]
    fn generic_record_and_function() {
        let src = format!(
            "{PAIR}fun mk<A, B>(a: A, b: B) -> Pair<A, B> {{\n  return Pair {{ first: a, second: b }}\n}}\n\
             fun swap<A, B>(p: Pair<A, B>) -> Pair<B, A> {{\n  return Pair {{ first: p.second, second: p.first }}\n}}\n\
             fun main() -> f64 {{\n  let q = swap(mk(2, 0.5))\n  let r: Pair<bool, i64> = Pair {{ first: true, second: 3 }}\n  \
             if r.first {{\n    return q.first + (q.second as f64) + (r.second as f64)\n  }}\n  return 0.0\n}}\n"
        );
        assert_eq!(call_f64(&src, "main"), 5.5);
    }

    #[test]
    fn generic_enum_construct_and_match() {
        let src = format!(
            "{MAYBE}fun or_else<T>(m: Maybe<T>, d: T) -> T {{\n  match m {{\n    Maybe.Just(v) => v,\n    Maybe.Nothing => d\n  }}\n}}\n\
             fun main() -> i64 {{\n  let a: Maybe<i64> = Maybe.Just(3)\n  let b: Maybe<i64> = Maybe.Nothing\n  let c = Maybe.Just(2.5)\n  \
             return or_else(a, 0) * 10 + or_else(b, 4) + (or_else(c, 0.0) as i64) * 100\n}}\n"
        );
        assert_eq!(call_i64(&src, "main"), 234);
    }

    #[test]
    fn nested_generics_and_generic_calling_generic() {
        let src = format!(
            "{MAYBE}fun id<T>(x: T) -> T {{\n  return x\n}}\nfun twice<T>(x: T) -> T {{\n  return id(id(x))\n}}\n\
             fun flat<T>(m: Maybe<Maybe<T>>, d: T) -> T {{\n  match m {{\n    Maybe.Just(inner) => match inner {{\n      Maybe.Just(v) => v,\n      Maybe.Nothing => d\n    }},\n    Maybe.Nothing => d\n  }}\n}}\n\
             fun main() -> i64 {{\n  let inner: Maybe<i64> = Maybe.Just(30)\n  let m: Maybe<Maybe<i64>> = Maybe.Just(inner)\n  \
             return flat(m, 0) + twice(12)\n}}\n"
        );
        assert_eq!(call_i64(&src, "main"), 42);
    }

    #[test]
    fn ord_and_eq_bounds_work_on_numbers() {
        let src = "fun mx<T: Ord>(a: T, b: T) -> T {\n  if a > b {\n    return a\n  }\n  return b\n}\n\
                   fun same<T: Eq>(a: T, b: T) -> bool {\n  return a == b\n}\n\
                   fun main() -> f64 {\n  if same(true, true) {\n    return (mx(3, 4) as f64) + mx(1.5, 0.5)\n  }\n  return 0.0\n}\n";
        assert_eq!(call_f64(src, "main"), 5.5);
    }

    #[test]
    fn strict_rejections() {
        // An operator its bounds do not allow (the type checker, as in Rust)
        let e = compile_error(
            "fun mx<T>(a: T, b: T) -> T {\n  if a > b {\n    return a\n  }\n  return b\n}\n",
        );
        assert!(e.contains("needs the bound `T: Ord`"), "{e}");
        // A record type does not meet `Ord`
        let e = compile_error(&format!(
            "{PAIR}fun mx<T: Ord>(a: T, b: T) -> T {{\n  if a > b {{\n    return a\n  }}\n  return b\n}}\n\
             fun main() -> i64 {{\n  let p: Pair<i64, i64> = Pair {{ first: 1, second: 2 }}\n  let q = mx(p, p)\n  return 0\n}}\n"
        ));
        assert!(e.contains("does not meet the bound `T: Ord`"), "{e}");
        // Arguments that disagree about `T`
        let e = compile_error(&format!(
            "{PAIR}fun same<T>(a: T, b: T) -> T {{\n  return a\n}}\n\
             fun main() -> i64 {{\n  let p: Pair<i64, i64> = Pair {{ first: 1, second: 2 }}\n  let q: Pair<i64, bool> = Pair {{ first: 1, second: true }}\n  \
             let r = same(p, q)\n  return 0\n}}\n"
        ));
        assert!(
            e.contains("argument 1 of `same` has type Pair<i64, bool>"),
            "{e}"
        );
        // Nothing fixes `T`
        let e = compile_error(&format!(
            "{MAYBE}fun main() -> i64 {{\n  let b = Maybe.Nothing\n  return 0\n}}\n"
        ));
        assert!(
            e.contains("cannot infer the type arguments of `Maybe.Nothing`"),
            "{e}"
        );
        let e = compile_error(&format!(
            "{MAYBE}fun none<T>() -> Maybe<T> {{\n  return Maybe.Nothing\n}}\nfun main() -> i64 {{\n  let b = none()\n  return 0\n}}\n"
        ));
        assert!(
            e.contains("cannot infer type parameter `T` of `none`"),
            "{e}"
        );
        // A generic `gen` used without its type arguments, or with too many
        let e = compile_error(&format!("{PAIR}fun f(p: Pair) -> i64 {{\n  return 0\n}}\n"));
        assert!(e.contains("`Pair` needs its type arguments"), "{e}");
        let e = compile_error(&format!(
            "{MAYBE}fun f(p: Maybe<i64, i64>) -> i64 {{\n  return 0\n}}\n"
        ));
        assert!(e.contains("takes 1 type argument(s), found 2"), "{e}");
    }

    #[test]
    fn unsupported_forms_are_compile_errors() {
        let e = compile_error(
            "gen Box<T> {\n  v: T\n}\ndocs { b }\n\
             fun deep<T>(x: T, n: i64) -> i64 {\n  if n == 0 {\n    return 0\n  }\n  return deep(Box { v: x }, n - 1)\n}\n\
             fun main() -> i64 {\n  return deep(1, 3)\n}\n",
        );
        assert!(e.contains("generic instantiation does not end"), "{e}");
        let e = compile_error("fun f<T: Comparable>(a: T) -> T {\n  return a\n}\n");
        assert!(e.contains("unsupported bound `Comparable`"), "{e}");
        let e = compile_error(
            "gen Box<T: Ord> {\n  v: T\n}\ndocs { b }\nfun main() -> i64 {\n  return 0\n}\n",
        );
        assert!(
            e.contains("bounds and defaults on a `gen` are not supported"),
            "{e}"
        );
    }
}

/// `Option` and `Result`: built-in generic enums, their methods, and `?`.
mod option_result {
    use metadol::parse_dol_file;
    use metadol::wasm::{WasmCompiler, WasmRuntime};

    fn compile(source: &str) -> Result<Vec<u8>, String> {
        let file = parse_dol_file(&format!("module o @ 0.1.0\n{source}")).expect("parse");
        WasmCompiler::new()
            .compile_file(&file)
            .map_err(|e| e.message)
    }

    fn run(source: &str) -> Result<i64, String> {
        let wasm = compile(source).unwrap_or_else(|e| panic!("compile failed: {e}"));
        let mut m = WasmRuntime::new()
            .unwrap()
            .load(&wasm)
            .expect("valid module");
        m.call("main", &[])
            .map(|v| v[0].i64().unwrap())
            .map_err(|e| format!("{e:?}"))
    }

    fn call_i64(source: &str) -> i64 {
        run(source).unwrap_or_else(|e| panic!("trapped: {e}"))
    }

    fn rejects(source: &str, needle: &str) {
        match compile(source) {
            Ok(_) => panic!("expected a compile error containing {needle:?}"),
            Err(e) => assert!(e.contains(needle), "expected {needle:?}, got {e:?}"),
        }
    }

    const HALF: &str = "fun half(x: i64) -> Option<i64> {\n  if x % 2 == 1 {\n    return None\n  }\n  return Some(x / 2)\n}\n";
    const PARSE: &str = "fun parse(x: i64) -> Result<i64, string> {\n  if x < 0 {\n    return Err(\"negative\")\n  }\n  return Ok(x * 2)\n}\n";

    #[test]
    fn unqualified_variants_construct_and_match() {
        let src = "fun get(x: Option<i64>) -> i64 {\n  match x {\n    Some(v) => v,\n    None => 9\n  }\n}\n\
                   fun main() -> i64 {\n  let a: Option<i64> = Some(3)\n  let b: Option<i64> = None\n  \
                   let r: Result<i64, string> = Err(\"no\")\n  let k = match r {\n    Ok(v) => v,\n    Err(_) => 50\n  }\n  \
                   return get(a) * 100 + get(b) * 10 + k\n}\n";
        assert_eq!(call_i64(src), 300 + 90 + 50);
    }

    #[test]
    fn option_and_result_methods() {
        let src = format!(
            "{HALF}{PARSE}fun main() -> i64 {{\n  let x: Option<i64> = Some(3)\n  let y: Option<i64> = None\n  let n = 0\n  \
             if x.is_some() {{\n    n = n + 1\n  }}\n  if y.is_none() {{\n    n = n + 10\n  }}\n  \
             if parse(1).is_ok() {{\n    n = n + 100\n  }}\n  if parse(0 - 1).is_err() {{\n    n = n + 1000\n  }}\n  \
             return n + x.unwrap() * 10000 + y.unwrap_or(7) * 100000 + half(8).expect(\"even\") * 1000000\n}}\n"
        );
        assert_eq!(call_i64(&src), 1111 + 30000 + 700000 + 4000000);
    }

    #[test]
    fn unwrap_and_expect_trap_on_none_and_err() {
        let none = "fun main() -> i64 {\n  let y: Option<i64> = None\n  return y.unwrap()\n}\n";
        assert!(run(none).is_err(), "unwrap on None must trap");
        let err =
            format!("{PARSE}fun main() -> i64 {{\n  return parse(0 - 1).expect(\"valid\")\n}}\n");
        assert!(run(&err).is_err(), "expect on Err must trap");
    }

    #[test]
    fn question_mark_returns_early() {
        let opt = format!(
            "{HALF}fun quarter(x: i64) -> Option<i64> {{\n  let h = half(x)?\n  return half(h)\n}}\n\
             fun main() -> i64 {{\n  return quarter(8).unwrap_or(0) * 10 + quarter(6).unwrap_or(5)\n}}\n"
        );
        assert_eq!(call_i64(&opt), 25);
        let res = format!(
            "{PARSE}fun both(a: i64, b: i64) -> Result<i64, string> {{\n  let x = parse(a)?\n  let y = parse(b)?\n  return Ok(x + y)\n}}\n\
             fun main() -> i64 {{\n  let n = 0\n  if both(1, 0 - 2).is_err() {{\n    n = 100\n  }}\n  return both(1, 2).unwrap_or(0) + n\n}}\n"
        );
        assert_eq!(call_i64(&res), 106);
    }

    #[test]
    fn unwrap_or_evaluates_its_default_before_matching() {
        // As in Rust, the default is evaluated even when the value is `Some`.
        let src = "sex var calls: i64 = 0\nfun bump() -> i64 {\n  calls = calls + 1\n  return 0\n}\n\
                   fun main() -> i64 {\n  let x: Option<i64> = Some(5)\n  let v = x.unwrap_or(bump())\n  return v * 10 + calls\n}\n";
        assert_eq!(call_i64(src), 51);
    }

    #[test]
    fn records_hold_sum_types() {
        // A record field of an `Option`, of a user sum declared after the
        // record, and of a plain enum.
        let src = "gen Slot {\n  val: Option<i64>\n  shape: Shape\n  tint: Tint\n  n: i64\n}\ndocs { A slot. }\n\
                   gen Shape {\n  type: enum { Dot, Square(i64) }\n}\ndocs { A shape. }\n\
                   gen Tint {\n  type: enum { Red, Blue }\n}\ndocs { A tint. }\n\
                   fun main() -> i64 {\n  let s = Slot { val: Some(4), shape: Shape.Square(3), tint: Tint.Blue, n: 2 }\n  \
                   let side = match s.shape {\n    Shape.Square(k) => k,\n    Shape.Dot => 0\n  }\n  \
                   let t = match s.tint {\n    Tint.Red => 0,\n    Tint.Blue => 1000\n  }\n  \
                   return s.val.unwrap_or(0) + s.n * 10 + side * 100 + t\n}\n";
        assert_eq!(call_i64(src), 4 + 20 + 300 + 1000);
    }

    #[test]
    fn strict_question_mark() {
        rejects(
            "fun f(x: Option<i64>) -> i64 {\n  let v = x?\n  return v\n}\n",
            "needs a function that returns an `Option`",
        );
        rejects(
            "fun f(x: Result<i64, string>) -> Result<i64, i64> {\n  let v = x?\n  return Ok(v)\n}\n",
            "errors are not converted",
        );
        rejects(
            "fun f(x: Result<i64, string>) -> Option<i64> {\n  let v = x?\n  return Some(v)\n}\n",
            "needs a function that returns a `Result`",
        );
        rejects(
            "fun f(x: i64) -> Option<i64> {\n  let v = x?\n  return Some(v)\n}\n",
            "needs an `Option` or a `Result`",
        );
    }

    #[test]
    fn reserved_names_and_inference() {
        rejects(
            "gen Option {\n  a: i64\n}\ndocs { x. }\n",
            "`Option` is built in",
        );
        rejects(
            "fun Some(x: i64) -> i64 {\n  return x\n}\n",
            "`Some` is built in",
        );
        rejects(
            "fun main() -> i64 {\n  let None = 3\n  return 0\n}\n",
            "`None` is built in",
        );
        rejects(
            "fun main() -> i64 {\n  let x = None\n  return 0\n}\n",
            "cannot infer the type arguments of `Option.None`",
        );
        rejects(
            "fun main() -> i64 {\n  let x = Ok(3)\n  return 0\n}\n",
            "cannot infer type parameter `E`",
        );
        rejects(
            "fun main() -> i64 {\n  let x: Option<i64> = Some(3)\n  if x.is_ok() {\n    return 1\n  }\n  return 0\n}\n",
            "no method `is_ok` on `Option`",
        );
        rejects(
            "fun main() -> i64 {\n  let x: Option<i64> = Some(3)\n  let m = \"why\"\n  return x.expect(m)\n}\n",
            "`expect` takes a string literal",
        );
    }
}

/// ADR-016: `str_len(s)` and `str_byte(s, i)`, a string's byte length and
/// bytes, so a world can draw label text.
mod string_bytes {
    use metadol::parse_dol_file;
    use metadol::wasm::{WasmCompiler, WasmRuntime};

    fn compile(source: &str) -> Result<Vec<u8>, String> {
        let file = parse_dol_file(&format!("module s @ 0.1.0\n{source}")).expect("parse");
        WasmCompiler::new()
            .compile_file(&file)
            .map_err(|e| e.message)
    }

    fn run(source: &str) -> Result<i64, String> {
        let wasm = compile(source).unwrap_or_else(|e| panic!("compile failed: {e}"));
        let mut m = WasmRuntime::new()
            .unwrap()
            .load(&wasm)
            .expect("valid module");
        m.call("main", &[])
            .map(|v| v[0].i64().unwrap())
            .map_err(|e| format!("{e:?}"))
    }

    fn main_of(body: &str) -> String {
        format!("fun main() -> i64 {{\n{body}\n}}\n")
    }

    #[test]
    fn length_and_bytes_of_a_literal_and_a_local() {
        let src = main_of("  let s = \"Tests pass\"\n  return str_len(s) * 1000 + str_byte(s, 0) + str_byte(\"ab\", 1)");
        assert_eq!(run(&src), Ok(10 * 1000 + 84 + 98));
    }

    #[test]
    fn an_empty_string_has_length_zero() {
        assert_eq!(run(&main_of("  return str_len(\"\")")), Ok(0));
    }

    #[test]
    fn multibyte_utf8_counts_bytes_not_characters() {
        // "é" is 0xC3 0xA9 in UTF-8.
        let src = main_of("  let s = \"é!\"\n  return str_len(s) * 100000 + str_byte(s, 0) * 256 + str_byte(s, 1)");
        assert_eq!(run(&src), Ok(3 * 100000 + 0xC3 * 256 + 0xA9));
    }

    #[test]
    fn every_byte_can_be_read_in_a_loop() {
        let src = main_of("  let s = \"abc\"\n  let i = 0\n  let sum = 0\n  while i < str_len(s) {\n    sum = sum + str_byte(s, i)\n    i = i + 1\n  }\n  return sum");
        assert_eq!(run(&src), Ok(97 + 98 + 99));
    }

    #[test]
    fn an_index_out_of_range_traps() {
        for i in ["3", "-1", "4294967296"] {
            let src = main_of(&format!("  return str_byte(\"abc\", {i})"));
            assert!(run(&src).is_err(), "index {i} did not trap");
        }
        assert!(run(&main_of("  return str_byte(\"\", 0)")).is_err());
    }

    #[test]
    fn wrong_argument_types_and_counts_are_compile_errors() {
        for (body, needle) in [
            ("  return str_len(5)", "str_len requires String"),
            ("  return str_byte(\"a\", true)", "str_byte requires Int64"),
            ("  return str_len(\"a\", 1)", "str_len takes 1 argument"),
        ] {
            match compile(&main_of(body)) {
                Ok(_) => panic!("{body:?} compiled"),
                Err(e) => assert!(
                    e.contains(needle),
                    "{body:?}: expected {needle:?}, got {e:?}"
                ),
            }
        }
    }

    #[test]
    fn a_user_function_of_the_same_name_takes_precedence() {
        let src = format!(
            "fun str_len(x: i64) -> i64 {{\n  return x + 1\n}}\n{}",
            main_of("  return str_len(41)")
        );
        assert_eq!(run(&src), Ok(42));
    }
}
