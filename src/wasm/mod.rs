//! # WASM Backend for Metal DOL
//!
//! This module provides WebAssembly compilation and runtime support for Metal DOL.
//! It enables compiling DOL ontology declarations to WASM bytecode and executing
//! them in a sandboxed WASM runtime.
//!
//! ## Architecture
//!
//! The WASM backend consists of two main components:
//!
//! - **Compiler**: Transforms DOL AST → WASM bytecode (direct emission)
//! - **Runtime**: Executes WASM modules using the Wasmtime runtime
//!
//! ## Usage
//!
//! The WASM backend is gated behind the `wasm` feature flag. Enable it in your
//! `Cargo.toml`:
//!
//! ```toml
//! [dependencies]
//! metadol = { version = "0.0.1", features = ["wasm"] }
//! ```
//!
//! ## Example
//!
//! ```rust,ignore
//! use metadol::wasm::{WasmCompiler, WasmRuntime};
//!
//! // Compile DOL to WASM
//! let compiler = WasmCompiler::new()
//!     .with_optimization(true)
//!     .with_debug_info(false);
//!
//! let wasm_bytes = compiler.compile(module)?;
//!
//! // Execute WASM
//! let runtime = WasmRuntime::new()?;
//! let wasm_module = runtime.load(&wasm_bytes)?;
//! let result = wasm_module.call("validate", &[])?;
//! ```
//!
//! ## Compilation Pipeline
//!
//! The current implementation uses direct WASM emission via wasm-encoder:
//!
//! 1. **DOL AST**: Parse DOL source into abstract syntax tree
//! 2. **WASM Bytecode**: Directly emit WASM instructions and sections
//!
//! This approach is simpler and more self-contained than the full MLIR pipeline.
//! For advanced optimization and LLVM integration, enable the `wasm-mlir` feature
//! (requires LLVM 18 installed).
//!
//! ## Supported Features
//!
//! - Functions with typed parameters and return values, recursion
//! - Integer (i64), float (f64), bool, and string literals
//! - Binary and unary operations, comparisons, logical operators
//! - Local variables (`let`, `var`), assignment, `sex var` globals
//! - Control flow: `if`/`else`, `match` (integer literals and `_`),
//!   `while`, `for` over ranges, `loop`, `break`, `continue`
//! - Genes as structs in linear memory: constructors (`new_Gene`), field
//!   access, methods, inheritance; enums as i32 discriminants
//! - Host imports from bodiless `sex fun` declarations (modules `vudo` and
//!   `vudo_world_v1`, `host_*`; see [`host_abi`])
//!
//! [`crate::compile_source`] (the Spirit pipeline) compiles through
//! [`WasmCompiler::compile_file`].
//!
//! ## Limitations
//!
//! - Expression types are inferred heuristically and default to i64, so
//!   untyped float locals, float negation, and float-valued `if`
//!   expressions produce invalid WASM
//! - Locals use one flat map per function (no block scoping or shadowing)
//! - No closures, tuples, or method calls on local variables (generics are
//!   monomorphized before emission, see `generics.rs`)
//! - Collection methods are stubs (`Option` and `Result` are built-in
//!   generic enums; their methods and `?` are rewritten in `generics.rs`)
//! - The heap base is fixed at 1024 and can overlap string data > 1 KB
//!
//! Each limitation above is reproduced by an ignored test in
//! `tests/wasm_execution.rs` (`known_bugs`) or by a compile error.
//!
//! ## Feature Flags
//!
//! - `wasm`: Enables WASM compilation and runtime (direct emission)
//! - `wasm-mlir`: Enables WASM compilation via MLIR pipeline (requires LLVM 18)
//!
//! ## See Also
//!
//! - [`WasmCompiler`]: Compiles DOL modules to WASM bytecode
//! - [`WasmRuntime`]: Executes WASM modules
//! - [`WasmError`]: Error type for WASM operations

use std::error::Error;
use std::fmt;

pub mod alloc;
pub mod compiler;
pub(crate) mod deontic;
#[cfg(feature = "wasm-compile")]
pub(crate) mod hir_emit;
#[cfg(feature = "wasm-compile")]
pub mod host_abi;
pub mod imports;
pub mod layout;
pub mod modules;
#[cfg(feature = "wasm-compile")]
pub(crate) mod props;
/// World ABI families a `permit spirit to use …` norm may name (RFC 0008 §7).
pub use deontic::WORLD_FAMILIES;
pub(crate) mod generics;
pub(crate) mod rules;
pub mod runtime;
pub(crate) mod snapshot;

// Re-export compiler when wasm-compile feature is enabled (browser-compatible)
#[cfg(feature = "wasm-compile")]
pub use compiler::WasmCompiler;
pub use hir_emit::RECORD_STACK_BYTES;

// Re-export runtime when wasm-runtime feature is enabled (native only)
#[cfg(feature = "wasm-runtime")]
pub use runtime::{WasmModule, WasmRuntime};

/// Error type for WASM backend operations.
///
/// Represents errors that can occur during WASM compilation, loading,
/// or execution. This includes compilation failures, runtime errors,
/// and I/O errors.
///
/// # Example
///
/// ```rust
/// use metadol::wasm::WasmError;
///
/// fn example() -> Result<(), WasmError> {
///     Err(WasmError {
///         message: "WASM compilation failed".to_string(),
///     })
/// }
/// ```
#[derive(Debug, Clone)]
pub struct WasmError {
    /// Human-readable error message
    pub message: String,
}

impl WasmError {
    /// Create a new WASM error with the given message.
    ///
    /// # Arguments
    ///
    /// * `message` - Error message describing what went wrong
    ///
    /// # Example
    ///
    /// ```rust
    /// use metadol::wasm::WasmError;
    ///
    /// let error = WasmError::new("Invalid WASM module");
    /// ```
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for WasmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WASM error: {}", self.message)
    }
}

impl Error for WasmError {}

impl From<std::io::Error> for WasmError {
    fn from(err: std::io::Error) -> Self {
        WasmError::new(format!("I/O error: {}", err))
    }
}

#[cfg(feature = "wasm-runtime")]
impl From<wasmtime::Error> for WasmError {
    fn from(err: wasmtime::Error) -> Self {
        WasmError::new(format!("Wasmtime error: {}", err))
    }
}
