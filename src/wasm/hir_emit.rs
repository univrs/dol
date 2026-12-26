//! # HIR → WASM function-body emitter
//!
//! Lowers the body of a [`HirFunctionDecl`] to a WASM function. It covers
//! literals, operators, `if`, `match`, blocks, loops (`loop`, `while`, `for`
//! over a list or a range), bindings, module globals and constants, enum
//! values, strings as values, direct and host calls, the `mem_*`, `f64_*`
//! and bit built-ins, list/tuple values (see *Collections* below), and
//! lambdas/closures (see *Closures* below).
//!
//! [`WasmCompiler::compile_file`](super::WasmCompiler::compile_file) routes
//! free functions (no gene context) through here. Anything else (records,
//! methods, nested collections, or-patterns) makes
//! [`ModuleCtx::emit_function`] return an error and the caller falls back to
//! the AST emitter for that function, recording why.
//!
//! ## Integers
//!
//! Every integer is an `i64` on the stack; [`Num`] tracks whether it is
//! signed, which decides `/ % < <= > >=`. A literal takes the type of the
//! other operand. Mixing `i64` and `u64` is signed and raises a warning.
//! `&&` and `||` evaluate the right side only if it decides the result.
//!
//! Unlike the AST emitter, types are tracked per value rather than guessed,
//! `let` bindings are block-scoped (shadowing gets a fresh local), unused
//! values of expression statements are dropped, and a value-returning body
//! that can fall off its end is terminated with `unreachable`.
//!
//! ## Collections
//!
//! Lists and tuples live in linear memory, allocated with the module's bump
//! allocator (`__dol_alloc`; memory is never freed). A collection value is an
//! `i32` pointer. Element types are tracked statically by the emitter and are
//! not stored in memory.
//!
//! * **List** `[a, b, c]` — pointer to an 8-byte header
//!   `{ ptr: i32 @0, len: i32 @4 }`. `ptr` points to `len` contiguous
//!   elements, each [`WasmFieldType::size`] bytes wide (`i64`/`f64`: 8,
//!   `bool`: 4, stored as `i32`). All elements must have the same scalar
//!   type. An empty literal is rejected because its element type is unknown.
//!   `xs[i]` (which the parser produces as a call) traps unless
//!   `0 <= i < len`. `xs.len()` returns the length as `i64`. Lists are
//!   immutable: `xs = [...]` rebinds the local to a new header, and copies
//!   of a list value share the same header.
//! * **Tuple** `(a, b, ...)` — pointer to a packed struct laid out the same
//!   way as a gene: a [`GeneLayout`] with fields named `"0"`, `"1"`, …, each
//!   at an offset aligned to its size, with the total size padded to the
//!   largest alignment. `t.0` reads a field (the lexer produces the single
//!   qualified name `t.0`).
//! * **Map** `Map<K, V>` — pointer to a 12-byte header
//!   `{ ptr: i32 @0, len: i32 @4, cap: i32 @8 }`. `ptr` points to `cap`
//!   16-byte entries `{ key: i64 @0, value @8 }`, the first `len` in use and
//!   kept in ascending key order (signed for `i64` keys, unsigned for
//!   `u64`), so a map's bytes and its iteration order depend only on its
//!   contents. Keys are integers; a value is anything a record field can
//!   hold. Maps change in place: `m.insert(k, v)`, `m.remove(k)` (returns
//!   whether the key was there) change the map every copy of the pointer
//!   sees. Reads: `m[k]` (traps if `k` is missing), `m.get_or(k, d)`,
//!   `m.contains_key(k)`, `m.len()`. `for k in m.keys()` and
//!   `for v in m.values()` go in key order; changing a map inside a loop
//!   over it gives a deterministic but unspecified result. `Map.new()` has
//!   no types of its own and takes them from where it goes (a declared
//!   `let`, a parameter, a result or a record field). Lookup is a linear
//!   scan; a full entry array is copied to one twice its size.
//! * **`for x in xs`** — evaluates `xs` once, then loops over its header by
//!   index. Each iteration starts with `x = ptr[i]; i += 1`, so `continue`
//!   moves on to the next element.
//!
//! Every allocation checks the allocator's result. If it returns 0 (heap
//! exhausted), the function traps (`unreachable`) instead of writing through
//! a null pointer.
//!
//! Deferred: nested collections (lists of lists or tuples, tuples that hold
//! collections), collection-typed parameters and results, empty list
//! literals, assigning to elements, generic element types, and freeing
//! memory (there is no GC).
//!
//! ## Closures
//!
//! A closure value is a single `i64`: the low 32 bits are its slot in the
//! module's `funcref` table, the high 32 bits are a pointer to its captured
//! environment (0 when nothing is captured). Every lambda is lifted to a
//! top-level function whose first parameter is that `i32` environment
//! pointer; a call through a closure value unpacks both halves and uses
//! `call_indirect`. A function type `(A) -> B` is a closure in signatures.
//!
//! Captures are by value: creating a capturing closure allocates an
//! environment record (8 bytes per captured value, with the bump allocator)
//! and copies the captured locals into it. A captured list or tuple copies
//! its pointer, which is safe because collections are immutable. To keep
//! by-value capture indistinguishable from by-reference capture, a captured
//! variable may not be assigned after it is captured — neither inside the
//! lambda nor later in the enclosing function. [`allocates`] reports a lambda
//! with free variables, so the module gets memory before emission starts.

use super::compiler::{FloatIntrinsic, HostArg, MemIntrinsic, WasmImport};
use super::layout::{align_up, EnumRegistry, FieldLayout, GeneLayout, WasmFieldType};
use super::WasmError;
use crate::bitops::BitIntrinsic;
use crate::hir::visit::{walk_expr, HirVisitor};
use crate::hir::{
    HirBinaryOp, HirBlockExpr, HirExpr, HirFunctionDecl, HirLambdaExpr, HirLiteral, HirMatchArm,
    HirParam, HirPat, HirRecordExpr, HirStmt, HirType, HirUnaryOp, Symbol, SymbolTable,
};
use std::collections::{HashMap, HashSet};
use wasm_encoder::{BlockType, Function, Instruction, MemArg, ValType};

/// Size of a list header: `{ ptr: i32, len: i32 }`.
/// The record stack (ADR-021): records are values, made and copied here,
/// not on the bump heap. A static buffer in a module that declares records;
/// its first 4 bytes hold the stack pointer (0 = empty: just past the
/// 8-byte header). A loop resets it at the top of each iteration, and a
/// function that does not return a record resets it when it returns, so
/// memory stays bounded however often records are made.
pub(crate) const RECORD_STACK: &str = "dol_record_stack";
/// Bytes of the record stack, header included. Running out traps, as a
/// stack overflow does.
pub const RECORD_STACK_BYTES: u32 = 8 + 16 * 1024;

const LIST_HEADER_SIZE: u32 = 8;
/// Offset of the element pointer in a list header.
const LIST_PTR_OFFSET: u32 = 0;
/// Offset of the length in a list header.
const LIST_LEN_OFFSET: u32 = 4;
/// Size of a map header: `{ ptr: i32, len: i32, cap: i32 }`.
const MAP_HEADER_SIZE: u32 = 12;
/// Offset of the entry pointer in a map header.
const MAP_PTR_OFFSET: u32 = 0;
/// Offset of the length in a map header.
const MAP_LEN_OFFSET: u32 = 4;
/// Offset of the capacity in a map header.
const MAP_CAP_OFFSET: u32 = 8;
/// Size of a map entry: `{ key: i64, value: 8 bytes }`.
const MAP_ENTRY_SIZE: u32 = 16;
/// Offset of the value in a map entry.
const MAP_VALUE_OFFSET: u32 = 8;
/// Entries allocated for a map's first insert.
const MAP_FIRST_CAP: i32 = 4;

/// Signature of a callable local function.
#[derive(Debug, Clone)]
pub(crate) struct FuncSig {
    /// WASM function index
    pub index: u32,
    /// Parameter types
    params: Vec<VTy>,
    /// Result type (`None` for void)
    result: Option<VTy>,
}

/// Type of a scalar value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Num {
    /// An integer literal (or an expression made only of them): takes the
    /// type of whatever it meets, else `I64`
    Lit,
    /// Signed integer
    I64,
    /// Unsigned integer, in the same 64-bit slot
    U64,
    /// Sized integers (roadmap L1b), in the same 64-bit slot in canonical
    /// form: sign-extended (`I8`, `I16`, `I32`) or zero-extended (`U8`,
    /// `U16`, `U32`) from their width, restored after every operation so
    /// they wrap like Rust's `wrapping_*`.
    I8,
    I16,
    I32,
    U8,
    U16,
    U32,
    F64,
    /// `i32` 0 or 1
    Bool,
}

impl Num {
    fn val(self) -> ValType {
        match self {
            Num::Lit
            | Num::I64
            | Num::U64
            | Num::I8
            | Num::I16
            | Num::I32
            | Num::U8
            | Num::U16
            | Num::U32 => ValType::I64,
            Num::F64 => ValType::F64,
            Num::Bool => ValType::I32,
        }
    }

    fn is_int(self) -> bool {
        self.val() == ValType::I64
    }

    /// Width and signedness of a sized integer.
    fn sized(self) -> Option<(u32, bool)> {
        match self {
            Num::I8 => Some((8, true)),
            Num::I16 => Some((16, true)),
            Num::I32 => Some((32, true)),
            Num::U8 => Some((8, false)),
            Num::U16 => Some((16, false)),
            Num::U32 => Some((32, false)),
            _ => None,
        }
    }

    /// Whether `/ % < <= > >=` are unsigned on this type.
    fn unsigned(self) -> bool {
        matches!(self, Num::U8 | Num::U16 | Num::U32 | Num::U64)
    }

    /// Restores canonical form after an operation: wraps a sized integer
    /// at its width. Nothing for other types.
    fn wrap(self, code: &mut Code) {
        use Instruction as I;
        match self.sized() {
            Some((8, true)) => code.push(I::I64Extend8S),
            Some((16, true)) => code.push(I::I64Extend16S),
            Some((32, true)) => code.push(I::I64Extend32S),
            Some((bits, false)) => {
                code.push(I::I64Const(((1u64 << bits) - 1) as i64));
                code.push(I::I64And);
            }
            _ => {}
        }
    }

    /// The type a literal has once it is stored somewhere.
    fn settled(self) -> Num {
        match self {
            Num::Lit => Num::I64,
            other => other,
        }
    }

    /// Common type of two operands or branches, if they have one. `i64` with
    /// `u64` is `i64`, as it always was.
    fn join(self, other: Num) -> Option<Num> {
        match (self, other) {
            (a, b) if a == b => Some(a),
            (Num::Lit, b) if b.is_int() => Some(b),
            (a, Num::Lit) if a.is_int() => Some(a),
            // Different widths never mix (write `as`); i64 with u64 is i64,
            // as it always was.
            (a, b) if a.sized().is_some() || b.sized().is_some() => None,
            (a, b) if a.is_int() && b.is_int() => Some(Num::I64),
            _ => None,
        }
    }
}

/// Static type of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VTy {
    Scalar(Num),
    /// `i32` pointer to a length-prefixed string
    Str,
    /// `i32` discriminant of a registered enum
    Enum,
    /// `i32` pointer to a list header; elements of this scalar type
    List(Num),
    /// `i32` pointer to a tuple; index into `ModuleCtx::tuples`
    Tuple(usize),
    /// Packed `i64` closure; index into `ModuleCtx::sigs`
    Closure(u32),
    /// `i32` pointer to a record (`gen` with typed fields); index into
    /// `ModuleCtx::records`
    Record(usize),
    /// `i32` pointer to a sum-type value (an enum with data); index into
    /// `ModuleCtx::sums`
    Sum(usize),
    /// `i32` pointer to a map header; index into `ModuleCtx::maps`
    Map(usize),
    /// `i32` pointer to the empty map `Map.new()` makes, whose key and
    /// value types come from where it goes
    NewMap,
}

impl VTy {
    /// WASM type of the value itself.
    fn val(self) -> ValType {
        match self {
            VTy::Scalar(ty) => ty.val(),
            VTy::Str
            | VTy::Enum
            | VTy::List(_)
            | VTy::Tuple(_)
            | VTy::Record(_)
            | VTy::Sum(_)
            | VTy::Map(_)
            | VTy::NewMap => ValType::I32,
            VTy::Closure(_) => ValType::I64,
        }
    }

    fn settled(self) -> VTy {
        match self {
            VTy::Scalar(ty) => VTy::Scalar(ty.settled()),
            other => other,
        }
    }

    fn join(self, other: VTy) -> Option<VTy> {
        match (self, other) {
            (VTy::Scalar(a), VTy::Scalar(b)) => a.join(b).map(VTy::Scalar),
            (a, b) => (a == b).then_some(a),
        }
    }
}

/// Turn the value of type `got` on the stack into a `want`; `false` if there
/// is no implicit conversion. Integers convert freely between signed and
/// unsigned (same bits), and an enum value is usable as an integer.
fn coerce(got: VTy, want: VTy, code: &mut Code) -> bool {
    match (got, want) {
        (a, b) if a == b => true,
        (VTy::Scalar(a), VTy::Scalar(b)) => a.is_int() && b.is_int(),
        (VTy::Enum, VTy::Scalar(b)) if b.is_int() => {
            code.push(Instruction::I64ExtendI32S);
            true
        }
        (VTy::NewMap, VTy::Map(_)) => true,
        _ => false,
    }
}

/// A module-level `const`: its value is emitted in place at each use.
pub(crate) struct Const {
    pub value: HirExpr,
    pub ty: Option<VTy>,
}

/// Module-level names a function body can refer to.
#[derive(Default)]
pub(crate) struct ModuleEnv {
    /// Local functions
    pub sigs: HashMap<String, FuncSig>,
    /// Host functions: function index and ABI mapping
    pub hosts: HashMap<String, (u32, WasmImport)>,
    /// `sex var`s: global index and type
    pub globals: HashMap<String, (u32, VTy)>,
    pub consts: HashMap<String, Const>,
    /// String literals: offset of the length prefix, and byte length
    pub strings: HashMap<String, (u32, u32)>,
    /// Addresses of `mem_static` buffers
    pub statics: HashMap<String, u32>,
    pub enums: EnumRegistry,
}

/// Signature of a closure: parameter and result types.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ClosureSig {
    params: Vec<VTy>,
    result: Option<VTy>,
}

/// Static type of an emitted expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ty {
    /// Leaves one value of this type on the stack
    Value(VTy),
    /// Leaves nothing on the stack
    Unit,
    /// Never completes normally (`return`/`break`/`continue`)
    Never,
}

type Code = Vec<Instruction<'static>>;

fn unsupported<T>(what: impl Into<String>) -> Result<T, WasmError> {
    Err(WasmError::new(format!("unsupported {}", what.into())))
}

/// In-memory field type of a scalar element.
fn field_type(ty: ValType) -> Result<WasmFieldType, WasmError> {
    match ty {
        ValType::I64 => Ok(WasmFieldType::I64),
        ValType::F64 => Ok(WasmFieldType::F64),
        ValType::I32 => Ok(WasmFieldType::I32),
        other => unsupported(format!("element type {:?}", other)),
    }
}

/// Type of `name.variant`, if that names a registered enum variant.
fn enum_variant(enums: &EnumRegistry, name: &str) -> Option<i32> {
    let (base, variant) = name.rsplit_once('.')?;
    enums.get_variant_index(base, variant)
}

fn mem_arg(offset: u32, ty: WasmFieldType) -> MemArg {
    MemArg {
        offset: u64::from(offset),
        align: ty.alignment_log2(),
        memory_index: 0,
    }
}

/// Load a scalar of type `ty` from `[address on stack] + offset`.
fn load(ty: WasmFieldType, offset: u32) -> Instruction<'static> {
    let arg = mem_arg(offset, ty);
    match ty {
        WasmFieldType::I64 => Instruction::I64Load(arg),
        WasmFieldType::F64 => Instruction::F64Load(arg),
        WasmFieldType::F32 => Instruction::F32Load(arg),
        WasmFieldType::I32 | WasmFieldType::Ptr => Instruction::I32Load(arg),
    }
}

/// Store a scalar of type `ty` (top of stack) to `[address] + offset`.
fn store(ty: WasmFieldType, offset: u32) -> Instruction<'static> {
    let arg = mem_arg(offset, ty);
    match ty {
        WasmFieldType::I64 => Instruction::I64Store(arg),
        WasmFieldType::F64 => Instruction::F64Store(arg),
        WasmFieldType::F32 => Instruction::F32Store(arg),
        WasmFieldType::I32 | WasmFieldType::Ptr => Instruction::I32Store(arg),
    }
}

/// Whether `func` contains a list or tuple literal or a lambda with free
/// variables (a capturing closure), i.e. may call the bump allocator (so the
/// module needs linear memory) when emitted.
///
/// Conservative for lambdas: a free variable that names a top-level function
/// rather than a local is not captured, but still counts here.
pub(crate) fn allocates(func: &HirFunctionDecl) -> bool {
    struct Finder(bool);
    impl HirVisitor for Finder {
        fn visit_expr(&mut self, expr: &HirExpr) {
            match expr {
                HirExpr::List(_) | HirExpr::Tuple(_) | HirExpr::Record(_) => self.0 = true,
                HirExpr::Lambda(lambda) => {
                    let mut bound = Vec::new();
                    lambda
                        .params
                        .iter()
                        .for_each(|p| pat_vars(&p.pat, &mut bound));
                    let mut free = Vec::new();
                    free_vars(&lambda.body, &mut bound, &mut free);
                    self.0 |= !free.is_empty();
                }
                _ => {}
            }
            walk_expr(self, expr);
        }
    }
    let mut finder = Finder(false);
    if let Some(body) = &func.body {
        finder.visit_expr(body);
    }
    finder.0
}

/// Module-wide state shared by every HIR-emitted function: closure
/// signatures, lambdas lifted to top-level functions, tuple layouts and the
/// allocator.
#[derive(Default)]
pub(crate) struct ModuleCtx {
    /// Interned closure signatures; signature `i` is WASM type `type_base + i`
    sigs: Vec<ClosureSig>,
    /// Lifted lambdas by table slot: (signature index, body); `None` while
    /// the lambda's body is being emitted
    lifted: Vec<Option<(u32, Function)>>,
    /// Tuple types in use with their layouts (`VTy::Tuple` indexes this)
    tuples: Vec<(Vec<Num>, GeneLayout)>,
    /// Records this emitter supports (`VTy::Record` indexes this)
    records: Vec<Record>,
    /// Sum types (enums with data; `VTy::Sum` indexes this)
    sums: Vec<Sum>,
    /// Map types as (key, value) (`VTy::Map` indexes this)
    maps: Vec<(Num, VTy)>,
    /// Diagnostics for code that compiles but may not mean what it says
    pub warnings: Vec<String>,
    /// Index of the first closure type in the module's type section
    type_base: u32,
    /// Function index of the bump allocator, if the module has one; list,
    /// tuple and capturing-closure literals are unsupported without it
    alloc: Option<u32>,
}

/// Arguments of a variant constructor.
enum VariantArgs<'a> {
    /// `Circle(r)`, or none for a unit variant
    Positional(&'a [HirExpr]),
    /// `Rect { w: .., h: .. }`
    Named(&'a [(Symbol, HirExpr)]),
}

/// A record type: its name, its gene layout, and the value type of each
/// field in layout order.
#[derive(Debug, Clone)]
pub(crate) struct Record {
    name: String,
    layout: GeneLayout,
    fields: Vec<VTy>,
}

/// A sum type: an enum at least one of whose variants carries data. A value
/// is an `i32` pointer to a block holding the variant's tag (`i32` at
/// offset 0) and then that variant's fields. Every block of one sum type
/// has the size of the largest variant, so reading any variant's field
/// offsets from any value stays inside the allocation.
#[derive(Debug, Clone, Default)]
pub(crate) struct Sum {
    name: String,
    variants: Vec<Variant>,
    size: u32,
    align: u32,
}

/// One variant of a [`Sum`]; its tag is its index.
#[derive(Debug, Clone)]
struct Variant {
    name: String,
    /// `Rect { w, h }` rather than `Circle(r)` or a unit variant
    named: bool,
    /// Field name (`"0"`, `"1"`, … for tuple-like variants), value type,
    /// stored type and offset
    fields: Vec<(String, VTy, WasmFieldType, u32)>,
}

/// The shape of a declared variant, for [`ModuleCtx::register_sums`].
pub(crate) struct VariantDecl {
    pub name: String,
    pub named: bool,
    pub fields: Vec<(String, HirType)>,
}

impl ModuleCtx {
    /// Register sum types (`gen X { type: enum { ... } }` with at least one
    /// variant that carries data). Names are registered first, so a field
    /// may refer to any of them. A sum whose field type is unsupported is
    /// left out, and functions that use it take the AST path.
    pub fn register_sums(
        &mut self,
        decls: &[(String, Vec<VariantDecl>)],
        symbols: &SymbolTable,
        enums: &EnumRegistry,
    ) {
        let base = self.sums.len();
        for (name, _) in decls {
            self.sums.push(Sum {
                name: name.clone(),
                ..Sum::default()
            });
        }
        let mut bad = Vec::new();
        for (k, (_, variants)) in decls.iter().enumerate() {
            let (mut size, mut align) = (4u32, 4u32);
            let mut out = Vec::new();
            for v in variants {
                let mut offset = 4u32;
                let mut fields = Vec::new();
                for (fname, ty) in &v.fields {
                    let Ok(Some(vty)) = self.val_type(ty, symbols, enums) else {
                        bad.push(base + k);
                        break;
                    };
                    let stored = match field_type(vty.val()) {
                        Ok(stored) => stored,
                        Err(_) => {
                            bad.push(base + k);
                            break;
                        }
                    };
                    offset = align_up(offset, stored.alignment());
                    fields.push((fname.clone(), vty, stored, offset));
                    offset += stored.size();
                    align = align.max(stored.alignment());
                }
                size = size.max(offset);
                out.push(Variant {
                    name: v.name.clone(),
                    named: v.named,
                    fields,
                });
            }
            let sum = &mut self.sums[base + k];
            sum.variants = out;
            sum.align = align;
            sum.size = align_up(size, align);
        }
        // An unusable sum keeps its slot (indexes stay valid) but loses its
        // name, so nothing resolves to it.
        for k in bad {
            self.sums[k].name.clear();
        }
    }

    fn sum(&self, name: &str) -> Option<usize> {
        self.sums
            .iter()
            .position(|s| !s.name.is_empty() && s.name == name)
    }

    /// `Shape.Circle` → (sum, tag), when `Shape` is a sum type.
    fn sum_variant(&self, name: &str) -> Option<Result<(usize, usize), String>> {
        let (base, variant) = name.rsplit_once('.')?;
        let id = self.sum(base)?;
        Some(
            self.sums[id]
                .variants
                .iter()
                .position(|v| v.name == variant)
                .map(|tag| (id, tag))
                .ok_or_else(|| format!("no variant `{}` in `{}`", variant, base)),
        )
    }

    /// Register the record `name` with `layout`, whose fields have the
    /// declared types `types` (in layout order). Returns why the HIR emitter
    /// cannot represent it (functions that use it then take the AST path):
    /// a field of a type other than `i64`, `u64`, `f64`, `bool`, `string` or
    /// an enum, a nested record, or a field whose stored width differs from
    /// its value type (`i32` and `f32` wait for sized numbers).
    pub fn register_record(
        &mut self,
        name: &str,
        layout: GeneLayout,
        types: &[HirType],
        symbols: &SymbolTable,
        enums: &EnumRegistry,
    ) -> Result<(), String> {
        if types.len() != layout.fields.len() {
            return Err("fields inherited with `extends`".into());
        }
        let mut fields = Vec::new();
        for (field, ty) in layout.fields.iter().zip(types) {
            let vty = match self.val_type(ty, symbols, enums) {
                Ok(Some(vty)) => vty,
                _ => return Err(format!("field `{}` has an unsupported type", field.name)),
            };
            let stored = match vty {
                VTy::Scalar(Num::I64 | Num::U64) => WasmFieldType::I64,
                VTy::Scalar(Num::F64) => WasmFieldType::F64,
                VTy::Scalar(Num::Bool) | VTy::Enum => WasmFieldType::I32,
                VTy::Str | VTy::Map(_) | VTy::Sum(_) => WasmFieldType::Ptr,
                _ => return Err(format!("field `{}` has an unsupported type", field.name)),
            };
            if field.wasm_type != stored || field.nested_layout.is_some() {
                return Err(format!(
                    "field `{}` is stored as {:?}; sized fields come with sized numbers",
                    field.name, field.wasm_type
                ));
            }
            fields.push(vty);
        }
        self.records.push(Record {
            name: name.to_string(),
            layout,
            fields,
        });
        Ok(())
    }

    fn record(&self, name: &str) -> Option<usize> {
        self.records.iter().position(|r| r.name == name)
    }

    /// Create a context whose closure types start at type index `type_base`
    /// and whose allocator (if any) is function `alloc`.
    pub fn new(type_base: u32, alloc: Option<u32>) -> Self {
        Self {
            type_base,
            alloc,
            ..Self::default()
        }
    }

    /// WASM types of the closure signatures, to append to the type section
    /// in order: `(env: i32, params...) -> result`.
    pub fn closure_types(&self) -> Vec<(Vec<ValType>, Vec<ValType>)> {
        self.sigs
            .iter()
            .map(|sig| {
                let mut params = vec![ValType::I32];
                params.extend(sig.params.iter().map(|p| p.val()));
                (params, sig.result.map(VTy::val).into_iter().collect())
            })
            .collect()
    }

    /// Lifted lambdas in table-slot order: (WASM type index, body).
    pub fn into_lifted(self) -> Vec<(u32, Function)> {
        let base = self.type_base;
        self.lifted
            .into_iter()
            .map(|entry| {
                let (sig, function) = entry.expect("lifted lambdas are completed or rolled back");
                (base + sig, function)
            })
            .collect()
    }

    fn intern(&mut self, sig: ClosureSig) -> u32 {
        if let Some(i) = self.sigs.iter().position(|s| *s == sig) {
            return i as u32;
        }
        self.sigs.push(sig);
        (self.sigs.len() - 1) as u32
    }

    /// Map a HIR parameter/return type to its value type.
    ///
    /// Mirrors `WasmCompiler::dol_type_to_wasm` for the types this emitter
    /// supports; `None` means unit (`()`).
    pub fn val_type(
        &mut self,
        ty: &HirType,
        symbols: &SymbolTable,
        enums: &EnumRegistry,
    ) -> Result<Option<VTy>, WasmError> {
        match ty {
            HirType::Tuple(items) if items.is_empty() => Ok(None),
            HirType::Named(named)
                if named.args.len() == 2 && symbols.resolve(named.name) == Some("Map") =>
            {
                let key = match self.val_type(&named.args[0], symbols, enums)? {
                    Some(VTy::Scalar(k)) if k.is_int() => k,
                    _ => return unsupported("map key type other than an integer"),
                };
                let Some(value) = self.val_type(&named.args[1], symbols, enums)? else {
                    return unsupported("unit map value type");
                };
                field_type(value.val())?;
                let entry = (key, value);
                let id = match self.maps.iter().position(|m| *m == entry) {
                    Some(id) => id,
                    None => {
                        self.maps.push(entry);
                        self.maps.len() - 1
                    }
                };
                Ok(Some(VTy::Map(id)))
            }
            HirType::Named(named) if named.args.is_empty() => {
                let name = symbols.resolve(named.name).unwrap_or_default();
                let ty = match name.to_lowercase().as_str() {
                    "i64" | "int" | "int64" => Num::I64,
                    "u64" | "uint64" => Num::U64,
                    "i8" | "int8" => Num::I8,
                    "i16" | "int16" => Num::I16,
                    "i32" | "int32" => Num::I32,
                    "u8" | "uint8" => Num::U8,
                    "u16" | "uint16" => Num::U16,
                    "u32" | "uint32" => Num::U32,
                    "f32" | "f64" | "float" | "float32" | "float64" => Num::F64,
                    "bool" | "boolean" => Num::Bool,
                    "string" | "str" => return Ok(Some(VTy::Str)),
                    _ if enums.contains(name) => return Ok(Some(VTy::Enum)),
                    _ if self.sum(name).is_some() => return Ok(self.sum(name).map(VTy::Sum)),
                    _ if self.record(name).is_some() => {
                        return Ok(self.record(name).map(VTy::Record))
                    }
                    other => return unsupported(format!("type `{}`", other)),
                };
                Ok(Some(VTy::Scalar(ty)))
            }
            HirType::Function(func) => {
                let mut params = Vec::new();
                for param in &func.params {
                    match self.val_type(param, symbols, enums)? {
                        Some(ty) => params.push(ty),
                        None => return unsupported("unit-typed closure parameter"),
                    }
                }
                let result = self.val_type(&func.ret, symbols, enums)?;
                Ok(Some(VTy::Closure(
                    self.intern(ClosureSig { params, result }),
                )))
            }
            other => unsupported(format!("type {:?}", other)),
        }
    }

    /// Signature of `func` as WASM function `index`.
    pub fn signature(
        &mut self,
        func: &HirFunctionDecl,
        symbols: &SymbolTable,
        enums: &EnumRegistry,
        index: u32,
    ) -> Result<FuncSig, WasmError> {
        let mut params = Vec::new();
        for param in &func.params {
            match self.val_type(&param.ty, symbols, enums)? {
                Some(ty) => params.push(ty),
                None => return unsupported("unit-typed parameter"),
            }
        }
        Ok(FuncSig {
            index,
            params,
            result: self.val_type(&func.return_type, symbols, enums)?,
        })
    }

    /// Emit a WASM function for `func`.
    ///
    /// On error, lambdas lifted and warnings raised while emitting `func`
    /// are discarded.
    pub fn emit_function(
        &mut self,
        func: &HirFunctionDecl,
        symbols: &SymbolTable,
        env: &ModuleEnv,
    ) -> Result<Function, WasmError> {
        let (lifted, warnings) = (self.lifted.len(), self.warnings.len());
        let result = self.emit_function_inner(func, symbols, env);
        if result.is_err() {
            self.lifted.truncate(lifted);
            self.warnings.truncate(warnings);
        }
        result
    }

    fn emit_function_inner(
        &mut self,
        func: &HirFunctionDecl,
        symbols: &SymbolTable,
        env: &ModuleEnv,
    ) -> Result<Function, WasmError> {
        let body = match &func.body {
            Some(HirExpr::Block(block)) => block,
            Some(_) => return unsupported("non-block function body"),
            None => return unsupported("function without a body"),
        };
        let result = self.val_type(&func.return_type, symbols, &env.enums)?;

        let mut emitter = Emitter::new(self, symbols, env, func.params.len() as u32);
        emitter.func = symbols.resolve(func.name).unwrap_or_default();
        emitter.result = result;
        for (i, param) in func.params.iter().enumerate() {
            let HirPat::Var(sym) = param.pat else {
                return unsupported("non-variable parameter pattern");
            };
            let Some(ty) = emitter.ctx.val_type(&param.ty, symbols, &env.enums)? else {
                return unsupported("unit-typed parameter");
            };
            emitter.scopes[0].insert(sym, (i as u32, ty));
        }

        let mut code = Code::new();
        emitter.enter_frame(&func.params, &mut code)?;
        emitter.emit_body(body, &mut code)?;
        emitter.leave_frame(&mut code);
        code.push(Instruction::End);
        Ok(emitter.finish(&code))
    }

    /// Index into `self.tuples` for a tuple of `shape`, computing the
    /// layout (gene-style: aligned fields, padded size) on first use.
    fn tuple_layout(&mut self, shape: &[Num]) -> Result<usize, WasmError> {
        if let Some(id) = self.tuples.iter().position(|(s, _)| s == shape) {
            return Ok(id);
        }
        let mut layout = GeneLayout::new(format!("tuple{:?}", shape));
        let mut offset = 0;
        for (k, ty) in shape.iter().enumerate() {
            let ty = field_type(ty.val())?;
            offset = align_up(offset, ty.alignment());
            layout
                .fields
                .push(FieldLayout::primitive(k.to_string(), offset, ty));
            offset += ty.size();
            layout.alignment = layout.alignment.max(ty.alignment());
        }
        layout.total_size = align_up(offset, layout.alignment);
        self.tuples.push((shape.to_vec(), layout));
        Ok(self.tuples.len() - 1)
    }
}

/// Break/continue targets of an enclosing loop, as absolute label depths.
#[derive(Debug, Clone, Copy)]
struct LoopLabels {
    break_depth: u32,
    continue_depth: u32,
}

/// What a loop does at the top of each iteration, before its body.
#[derive(Clone, Copy)]
enum LoopHead<'h> {
    /// `loop`: nothing
    Always,
    /// `while cond`: exit when `cond` is false
    While(&'h HirExpr),
    /// `for var in list`: exit when `idx == len`, else load the element
    /// into `var` and advance `idx`
    Each {
        var: u32,
        elem: WasmFieldType,
        /// bytes from one element to the next, and to the element in it
        stride: u32,
        offset: u32,
        data: u32,
        len: u32,
        idx: u32,
    },
    /// `for var in a..b`: exit unless `next < end`, else copy `next` into
    /// `var` and advance it. Counting in `next` lets `continue` advance.
    Range {
        var: u32,
        next: u32,
        end: u32,
        ty: Num,
    },
}

struct Emitter<'a> {
    ctx: &'a mut ModuleCtx,
    symbols: &'a SymbolTable,
    env: &'a ModuleEnv,
    /// Name of the function being emitted, for warnings
    func: &'a str,
    /// Scratch local for address checks, once one is needed
    addr: Option<u32>,
    /// Constants being emitted, to reject one defined through itself
    open_consts: Vec<String>,
    /// Declared return type of the function
    result: Option<VTy>,
    /// The result type is not declared (unannotated lambda): take it from
    /// the body's tail expression
    infer_result: bool,
    param_count: u32,
    /// Types of non-parameter locals, in index order
    local_types: Vec<ValType>,
    /// Lexical scopes: symbol → (local index, type)
    scopes: Vec<HashMap<Symbol, (u32, VTy)>>,
    /// Locals that may not be assigned (captured by a closure)
    readonly: HashSet<u32>,
    /// Number of currently open WASM labels (block/loop/if)
    depth: u32,
    /// Enclosing loops, innermost last
    loops: Vec<LoopLabels>,
    /// The record stack mark taken on entry, restored at each return of a
    /// function that does not return a record (ADR-021)
    frame: Option<u32>,
}

impl<'a> Emitter<'a> {
    fn new(
        ctx: &'a mut ModuleCtx,
        symbols: &'a SymbolTable,
        env: &'a ModuleEnv,
        param_count: u32,
    ) -> Self {
        Emitter {
            ctx,
            symbols,
            env,
            func: "",
            addr: None,
            open_consts: Vec::new(),
            result: None,
            infer_result: false,
            param_count,
            local_types: Vec::new(),
            scopes: vec![HashMap::new()],
            readonly: HashSet::new(),
            depth: 0,
            loops: Vec::new(),
            frame: None,
        }
    }

    // ---- the record stack (ADR-021) ----

    /// Address of the record stack, in a module that declares records.
    fn rec_base(&self) -> Option<u32> {
        self.env.statics.get(RECORD_STACK).copied()
    }

    /// Bytes a record takes on the record stack (8-aligned).
    fn record_bytes(&self, id: usize) -> u32 {
        align_up(self.ctx.records[id].layout.total_size, 8)
    }

    /// A local holding the record stack pointer's raw value (a mark).
    fn rec_mark(&mut self, base: u32, code: &mut Code) -> u32 {
        let mark = self.temp(ValType::I32);
        code.extend([
            Instruction::I32Const(base as i32),
            load(WasmFieldType::I32, 0),
            Instruction::LocalSet(mark),
        ]);
        mark
    }

    /// Set the record stack pointer back to `mark`.
    fn rec_reset(base: u32, mark: u32, code: &mut Code) {
        code.extend([
            Instruction::I32Const(base as i32),
            Instruction::LocalGet(mark),
            store(WasmFieldType::I32, 0),
        ]);
    }

    /// `bytes` on the record stack; a local holding their address. Traps
    /// when the stack is full.
    fn rec_alloc(&mut self, base: u32, bytes: u32, code: &mut Code) -> u32 {
        let (ptr, end) = (self.temp(ValType::I32), self.temp(ValType::I32));
        code.extend([
            // the pointer, or the first byte after the header when 0
            Instruction::I32Const((base + 8) as i32),
            Instruction::I32Const(base as i32),
            load(WasmFieldType::I32, 0),
            Instruction::LocalTee(ptr),
            Instruction::LocalGet(ptr),
            Instruction::I32Eqz,
            Instruction::Select,
            Instruction::LocalTee(ptr),
            Instruction::I32Const(bytes as i32),
            Instruction::I32Add,
            Instruction::LocalTee(end),
            Instruction::I32Const((base + RECORD_STACK_BYTES) as i32),
            Instruction::I32GtU,
            Instruction::If(BlockType::Empty),
            Instruction::Unreachable,
            Instruction::End,
            Instruction::I32Const(base as i32),
            Instruction::LocalGet(end),
            store(WasmFieldType::I32, 0),
        ]);
        ptr
    }

    /// Copy record `id` from the address in `src` to the one in `dst`,
    /// field by field in offset order (safe when `dst` <= `src`).
    fn copy_record(&self, id: usize, src: u32, dst: u32, code: &mut Code) {
        for field in &self.ctx.records[id].layout.fields {
            code.extend([
                Instruction::LocalGet(dst),
                Instruction::LocalGet(src),
                load(field.wasm_type, field.offset),
                store(field.wasm_type, field.offset),
            ]);
        }
    }

    /// The record (pointer) on top of the stack, replaced by a copy of it:
    /// on the record stack, or on the heap (`boxed`) for a map, a sum value
    /// or a global, which outlive the record stack's frames.
    fn copy_top(&mut self, id: usize, boxed: bool, code: &mut Code) -> Result<(), WasmError> {
        let Some(base) = self.rec_base() else {
            return Ok(());
        };
        let src = self.temp(ValType::I32);
        code.push(Instruction::LocalSet(src));
        let dst = if boxed {
            let layout = &self.ctx.records[id].layout;
            let (size, align) = (layout.total_size, layout.alignment);
            self.emit_alloc(size, align, code)?
        } else {
            let bytes = self.record_bytes(id);
            self.rec_alloc(base, bytes, code)
        };
        self.copy_record(id, src, dst, code);
        code.push(Instruction::LocalGet(dst));
        Ok(())
    }

    /// On entry (ADR-021): a function that does not return a record marks
    /// the record stack, and each record parameter is copied, so a write to
    /// it never reaches the caller's record.
    fn enter_frame(&mut self, params: &[HirParam], code: &mut Code) -> Result<(), WasmError> {
        let Some(base) = self.rec_base() else {
            return Ok(());
        };
        if !matches!(self.result, Some(VTy::Record(_))) {
            self.frame = Some(self.rec_mark(base, code));
        }
        for (i, param) in params.iter().enumerate() {
            let HirPat::Var(sym) = param.pat else {
                continue;
            };
            let Some(&(index, VTy::Record(id))) = self.scopes[0].get(&sym) else {
                continue;
            };
            debug_assert_eq!(index, i as u32);
            code.push(Instruction::LocalGet(index));
            self.copy_top(id, false, code)?;
            code.push(Instruction::LocalSet(index));
        }
        Ok(())
    }

    /// Restore the record stack on the way out of a function that took a
    /// frame mark (stack-neutral: a result on the stack stays).
    fn leave_frame(&self, code: &mut Code) {
        if let (Some(base), Some(frame)) = (self.rec_base(), self.frame) {
            Self::rec_reset(base, frame, code);
        }
    }

    /// Build the WASM function from the emitted body (which ends with `End`).
    fn finish(&self, code: &Code) -> Function {
        let mut function = Function::new(self.grouped_locals());
        for instruction in code {
            function.instruction(instruction);
        }
        function
    }

    fn name(&self, sym: Symbol) -> &str {
        self.symbols.resolve(sym).unwrap_or_default()
    }

    fn find_local(&self, sym: Symbol) -> Option<(u32, VTy)> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(&sym).copied())
    }

    fn lookup(&self, sym: Symbol) -> Result<(u32, VTy), WasmError> {
        self.find_local(sym)
            .map_or_else(|| unsupported(format!("variable `{}`", self.name(sym))), Ok)
    }

    /// Symbol of the innermost local named `name`.
    fn find_name(&self, name: &str) -> Option<Symbol> {
        self.scopes
            .iter()
            .rev()
            .flat_map(|scope| scope.keys())
            .find(|sym| self.name(**sym) == name)
            .copied()
    }

    /// Look up a local by name. Used for names the lexer fuses with a dot,
    /// like `t.0` or `xs.len`.
    fn lookup_name(&self, name: &str) -> Result<(u32, VTy), WasmError> {
        match self.find_name(name) {
            Some(sym) => self.lookup(sym),
            None => unsupported(format!("variable `{}`", name)),
        }
    }

    /// Allocate an anonymous local.
    fn temp(&mut self, ty: ValType) -> u32 {
        let index = self.param_count + self.local_types.len() as u32;
        self.local_types.push(ty);
        index
    }

    fn declare(&mut self, sym: Symbol, ty: VTy) -> u32 {
        let ty = ty.settled();
        let index = self.temp(ty.val());
        self.scopes
            .last_mut()
            .expect("scope stack is never empty")
            .insert(sym, (index, ty));
        index
    }

    fn grouped_locals(&self) -> Vec<(u32, ValType)> {
        let mut grouped: Vec<(u32, ValType)> = Vec::new();
        for ty in &self.local_types {
            match grouped.last_mut() {
                Some((count, last)) if last == ty => *count += 1,
                _ => grouped.push((1, *ty)),
            }
        }
        grouped
    }

    /// Emit the top-level function body.
    ///
    /// Like the AST emitter, a trailing expression statement of a
    /// value-returning function is its result.
    fn emit_body(&mut self, body: &HirBlockExpr, code: &mut Code) -> Result<(), WasmError> {
        let returns_value = self.result.is_some() || self.infer_result;
        let tail = match (returns_value, body.expr.as_ref(), body.stmts.last()) {
            (_, Some(expr), _) => Some(expr),
            (true, None, Some(HirStmt::Expr(expr))) => Some(expr),
            _ => None,
        };
        let stmts = if tail.is_some() && body.expr.is_none() {
            &body.stmts[..body.stmts.len() - 1]
        } else {
            &body.stmts[..]
        };

        let mut diverged = false;
        for stmt in stmts {
            diverged |= self.emit_stmt(stmt, code)? == Ty::Never;
        }

        let tail_ty = match tail {
            Some(expr) => self.emit_expr(expr, code)?,
            None => Ty::Unit,
        };
        if self.infer_result {
            self.infer_result = false;
            self.result = match tail_ty {
                Ty::Value(ty) => Some(ty.settled()),
                Ty::Unit if !diverged => None,
                _ => return unsupported("lambda whose result type cannot be inferred"),
            };
            return Ok(());
        }
        match (self.result, tail_ty) {
            (_, Ty::Never) => {}
            (Some(want), Ty::Value(got)) if coerce(got, want, code) => {}
            (Some(_), Ty::Value(got)) => {
                return unsupported(format!("result type mismatch ({:?})", got))
            }
            (None, Ty::Value(_)) => code.push(Instruction::Drop),
            (Some(_), Ty::Unit) if !diverged => code.push(Instruction::Unreachable),
            _ => {}
        }
        Ok(())
    }

    /// Emit a statement; returns `Never` if it unconditionally diverges.
    fn emit_stmt(&mut self, stmt: &HirStmt, code: &mut Code) -> Result<Ty, WasmError> {
        match stmt {
            HirStmt::Val(val) => self.emit_binding(&val.pat, val.ty.as_ref(), &val.init, code),
            HirStmt::Var(var) => self.emit_binding(&var.pat, var.ty.as_ref(), &var.init, code),
            HirStmt::Assign(assign) => {
                if let Some((base, field)) = self.field_place(&assign.lhs) {
                    return self.emit_field_store(&base, &field, &assign.rhs, code);
                }
                let HirExpr::Var(sym) = assign.lhs else {
                    return unsupported("assignment to a non-variable place");
                };
                if self.find_local(sym).is_none() {
                    let Some(&(index, ty)) = self.env.globals.get(self.name(sym)) else {
                        return unsupported(format!("assignment to `{}`", self.name(sym)));
                    };
                    match self.emit_expr(&assign.rhs, code)? {
                        Ty::Value(got) if coerce(got, ty, code) => {}
                        Ty::Never => return Ok(Ty::Never),
                        _ => return unsupported("assignment type mismatch"),
                    }
                    if let VTy::Record(id) = ty {
                        self.copy_top(id, true, code)?;
                    }
                    code.push(Instruction::GlobalSet(index));
                    return Ok(Ty::Unit);
                }
                let (index, ty) = self.lookup(sym)?;
                if self.readonly.contains(&index) {
                    return unsupported(format!(
                        "assignment to `{}`, which a closure captured",
                        self.name(sym)
                    ));
                }
                match self.emit_expr(&assign.rhs, code)? {
                    Ty::Value(got) if coerce(got, ty, code) => {}
                    Ty::Never => return Ok(Ty::Never),
                    _ => return unsupported("assignment type mismatch"),
                }
                // A record is assigned by copying into the target's own
                // storage (ADR-021).
                if let (VTy::Record(id), Some(_)) = (ty, self.rec_base()) {
                    let src = self.temp(ValType::I32);
                    code.push(Instruction::LocalSet(src));
                    self.copy_record(id, src, index, code);
                    return Ok(Ty::Unit);
                }
                code.push(Instruction::LocalSet(index));
                Ok(Ty::Unit)
            }
            HirStmt::Expr(expr) => match self.emit_expr(expr, code)? {
                Ty::Value(_) => {
                    code.push(Instruction::Drop);
                    Ok(Ty::Unit)
                }
                ty => Ok(ty),
            },
            HirStmt::Return(value) => {
                if self.infer_result {
                    return unsupported("`return` in a lambda without a declared result type");
                }
                let ty = match value {
                    Some(expr) => self.emit_expr(expr, code)?,
                    None => Ty::Unit,
                };
                match (self.result, ty) {
                    (_, Ty::Never) | (None, Ty::Unit) => {}
                    (Some(want), Ty::Value(got)) if coerce(got, want, code) => {}
                    _ => return unsupported("return type mismatch"),
                }
                self.leave_frame(code);
                code.push(Instruction::Return);
                Ok(Ty::Never)
            }
            HirStmt::Break(None) => {
                let Some(labels) = self.loops.last().copied() else {
                    return unsupported("`break` outside a loop");
                };
                code.push(Instruction::Br(self.depth - labels.break_depth));
                Ok(Ty::Never)
            }
            HirStmt::Break(Some(_)) => unsupported("`break` with a value"),
            HirStmt::Continue => {
                let Some(labels) = self.loops.last().copied() else {
                    return unsupported("`continue` outside a loop");
                };
                code.push(Instruction::Br(self.depth - labels.continue_depth));
                Ok(Ty::Never)
            }
        }
    }

    fn emit_binding(
        &mut self,
        pat: &HirPat,
        declared: Option<&HirType>,
        init: &HirExpr,
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        let HirPat::Var(sym) = *pat else {
            return unsupported("destructuring binding");
        };
        let ty = match self.emit_expr(init, code)? {
            Ty::Value(ty) => ty,
            Ty::Never => return Ok(Ty::Never),
            Ty::Unit => return unsupported("unit-valued binding"),
        };
        let declared = declared
            .and_then(|want| self.ctx.val_type(want, self.symbols, &self.env.enums).ok())
            .flatten();
        let ty = match declared {
            Some(want) if coerce(ty, want, code) => want,
            Some(_) => return unsupported("binding whose value does not have its declared type"),
            None if ty == VTy::NewMap => {
                return unsupported(
                    "`Map.new()` without a type: write `let m: Map<K, V> = Map.new()`",
                )
            }
            None => ty,
        };
        // A record binding is a copy (ADR-021), unless the value is a fresh
        // literal that nothing else can see.
        if let VTy::Record(id) = ty {
            if !matches!(init, HirExpr::Record(_)) {
                self.copy_top(id, false, code)?;
            }
        }
        // Declare after the initializer so it sees any shadowed binding.
        let index = self.declare(sym, ty);
        code.push(Instruction::LocalSet(index));
        Ok(Ty::Unit)
    }

    fn emit_expr(&mut self, expr: &HirExpr, code: &mut Code) -> Result<Ty, WasmError> {
        match expr {
            HirExpr::Literal(lit) => Ok(match lit {
                HirLiteral::Int(v) => {
                    code.push(Instruction::I64Const(*v));
                    Ty::Value(VTy::Scalar(Num::Lit))
                }
                HirLiteral::Float(v) => {
                    code.push(Instruction::F64Const(*v));
                    Ty::Value(VTy::Scalar(Num::F64))
                }
                HirLiteral::Bool(b) => {
                    code.push(Instruction::I32Const(i32::from(*b)));
                    Ty::Value(VTy::Scalar(Num::Bool))
                }
                HirLiteral::Unit => Ty::Unit,
                HirLiteral::String(s) => {
                    let (offset, _) = self.string(s)?;
                    code.push(Instruction::I32Const(offset as i32));
                    Ty::Value(VTy::Str)
                }
            }),
            HirExpr::Var(sym) => self.emit_name(*sym, code),
            HirExpr::Unary(unary) => {
                let operand = match unary.op {
                    // `0 - x` for integers, as the AST emitter does
                    HirUnaryOp::Neg => {
                        let mut inner = Code::new();
                        let ty = self.emit_scalar(&unary.operand, &mut inner)?;
                        match ty {
                            _ if ty.sized().is_some_and(|(_, signed)| !signed) => {
                                return unsupported(format!(
                                    "negation of an unsigned {:?}, which Rust does not allow either",
                                    ty
                                ))
                            }
                            _ if ty.is_int() => {
                                code.push(Instruction::I64Const(0));
                                code.extend(inner);
                                code.push(Instruction::I64Sub);
                                ty.wrap(code);
                            }
                            Num::F64 => {
                                code.extend(inner);
                                code.push(Instruction::F64Neg);
                            }
                            _ => return unsupported("negation of a boolean"),
                        }
                        return Ok(Ty::Value(VTy::Scalar(ty)));
                    }
                    HirUnaryOp::Not => self.emit_scalar(&unary.operand, code)?,
                };
                match operand {
                    Num::Bool => code.push(Instruction::I32Eqz),
                    ty if ty.is_int() => code.push(Instruction::I64Eqz),
                    _ => return unsupported("`!` on a float"),
                }
                Ok(Ty::Value(VTy::Scalar(Num::Bool)))
            }
            HirExpr::Binary(binary) => {
                self.emit_binary(&binary.left, binary.op, &binary.right, code)
            }
            HirExpr::Cast(cast) => self.emit_cast(&cast.expr, &cast.ty, code),
            HirExpr::Call(call) => {
                let HirExpr::Var(sym) = call.func else {
                    return self.emit_indirect_call(&call.func, &call.args, code);
                };
                let name = self.name(sym).to_string();
                if let Some(ty) = self.emit_list_call(sym, &name, &call.args, code)? {
                    return Ok(ty);
                }
                if let Some(ty) = self.emit_map_call(sym, &name, &call.args, code)? {
                    return Ok(ty);
                }
                if self.find_local(sym).is_some() {
                    return self.emit_indirect_call(&call.func, &call.args, code);
                }
                if (name == "str_len" || name == "str_byte") && !self.env.sigs.contains_key(&name) {
                    return self.emit_str_builtin(&name, &call.args, code);
                }
                if let Some(op) = BitIntrinsic::from_name(&name) {
                    return self.emit_bit_intrinsic(op, &name, &call.args, code);
                }
                if let Some(op) = MemIntrinsic::from_name(&name) {
                    return self.emit_mem_intrinsic(op, &name, &call.args, code);
                }
                if let Some(op) = FloatIntrinsic::from_name(&name) {
                    return self.emit_float_intrinsic(op, &name, &call.args, code);
                }
                if let Some(variant) = self.ctx.sum_variant(&name) {
                    let (id, tag) = variant.map_err(WasmError::new)?;
                    return self.emit_variant(id, tag, VariantArgs::Positional(&call.args), code);
                }
                let env = self.env;
                if let Some((index, import)) = env.hosts.get(&name) {
                    return self.emit_host_call(*index, import, &call.args, code);
                }
                let Some(sig) = self.env.sigs.get(&name).cloned() else {
                    return unsupported(format!("call to `{}`", name));
                };
                self.emit_args(&call.args, &sig.params, &name, code)?;
                code.push(Instruction::Call(sig.index));
                Ok(sig.result.map_or(Ty::Unit, Ty::Value))
            }
            HirExpr::Block(block) => {
                self.scopes.push(HashMap::new());
                let result = self.emit_block(block, code);
                self.scopes.pop();
                result
            }
            HirExpr::If(if_expr) => {
                if self.emit_scalar(&if_expr.cond, code)? != Num::Bool {
                    return unsupported("non-boolean `if` condition");
                }
                self.depth += 1;
                let mut then_code = Code::new();
                let then_ty = self.emit_expr(&if_expr.then_branch, &mut then_code);
                let mut else_code = Code::new();
                let else_ty = match &if_expr.else_branch {
                    Some(else_branch) => self.emit_expr(else_branch, &mut else_code),
                    None => Ok(Ty::Unit),
                };
                self.depth -= 1;
                let (then_ty, else_ty) = (then_ty?, else_ty?);

                let has_else = if_expr.else_branch.is_some();
                Ok(emit_if(
                    (then_ty, then_code),
                    has_else.then_some((else_ty, else_code)),
                    code,
                ))
            }
            HirExpr::Loop(loop_expr) => {
                self.emit_loop(LoopHead::Always, &loop_expr.body, code)?;
                Ok(Ty::Unit)
            }
            HirExpr::While(while_expr) => {
                self.emit_loop(LoopHead::While(&while_expr.cond), &while_expr.body, code)?;
                Ok(Ty::Unit)
            }
            HirExpr::For(for_expr) => {
                let HirPat::Var(sym) = for_expr.pat else {
                    return unsupported("destructuring `for` pattern");
                };
                if let Some((start, end)) = self.as_range(&for_expr.iter) {
                    return self.emit_range_loop(sym, start, end, &for_expr.body, code);
                }
                if let Some(result) = self.emit_map_loop(sym, for_expr, code)? {
                    return Ok(result);
                }
                let VTy::List(elem_ty) = self.emit_value(&for_expr.iter, code)? else {
                    return unsupported("`for` over something other than a list or a range");
                };
                let elem = field_type(elem_ty.val())?;
                let header = self.temp(ValType::I32);
                let data = self.temp(ValType::I32);
                let len = self.temp(ValType::I32);
                let idx = self.temp(ValType::I32);
                code.extend([
                    Instruction::LocalSet(header),
                    Instruction::LocalGet(header),
                    load(WasmFieldType::I32, LIST_PTR_OFFSET),
                    Instruction::LocalSet(data),
                    Instruction::LocalGet(header),
                    load(WasmFieldType::I32, LIST_LEN_OFFSET),
                    Instruction::LocalSet(len),
                    Instruction::I32Const(0),
                    Instruction::LocalSet(idx),
                ]);
                // The loop variable is scoped to the loop.
                self.scopes.push(HashMap::new());
                let head = LoopHead::Each {
                    var: self.declare(sym, VTy::Scalar(elem_ty)),
                    elem,
                    stride: elem.size(),
                    offset: 0,
                    data,
                    len,
                    idx,
                };
                let result = self.emit_loop(head, &for_expr.body, code);
                self.scopes.pop();
                result?;
                Ok(Ty::Unit)
            }
            HirExpr::List(items) => self.emit_list(items, code),
            HirExpr::Tuple(items) => self.emit_tuple(items, code),
            HirExpr::Field(field) => {
                let base = self.emit_value(&field.base, code)?;
                let name = self.name(field.field).to_string();
                self.emit_tuple_field(base, &name, code)
            }
            HirExpr::Record(record) => self.emit_record(record, code),
            HirExpr::MethodCall(_) => unsupported("method call"),
            HirExpr::Index(_) => unsupported("index expression"),
            HirExpr::Match(m) => self.emit_match(&m.scrutinee, &m.arms, code),
            HirExpr::Lambda(lambda) => self.emit_lambda(lambda, code),
        }
    }

    /// Pool entry of a string literal.
    fn string(&self, s: &str) -> Result<(u32, u32), WasmError> {
        match self.env.strings.get(s) {
            Some(entry) => Ok(*entry),
            None => unsupported("string literal outside the string pool"),
        }
    }

    /// Read a name: a local, then a `const`, a global, an enum variant, or a
    /// tuple field (`t.0` arrives as one fused name).
    fn emit_name(&mut self, sym: Symbol, code: &mut Code) -> Result<Ty, WasmError> {
        if let Some((index, ty)) = self.find_local(sym) {
            code.push(Instruction::LocalGet(index));
            return Ok(Ty::Value(ty));
        }
        let env = self.env;
        let name = self.name(sym).to_string();
        if let Some(constant) = env.consts.get(&name) {
            return self.emit_const(&name, constant, code);
        }
        if let Some(&(index, ty)) = env.globals.get(&name) {
            code.push(Instruction::GlobalGet(index));
            return Ok(Ty::Value(ty));
        }
        if let Some(discriminant) = enum_variant(&env.enums, &name) {
            code.push(Instruction::I32Const(discriminant));
            return Ok(Ty::Value(VTy::Enum));
        }
        if let Some(variant) = self.ctx.sum_variant(&name) {
            let (id, tag) = variant.map_err(WasmError::new)?;
            return self.emit_variant(id, tag, VariantArgs::Positional(&[]), code);
        }
        if let Some(sig) = env.sigs.get(&name) {
            return Ok(self.emit_function_value(sig, code));
        }
        let Some((base, field)) = name.rsplit_once('.') else {
            return unsupported(format!("variable `{}`", name));
        };
        let (index, ty) = self.lookup_name(base)?;
        code.push(Instruction::LocalGet(index));
        self.emit_tuple_field(ty, field, code)
    }

    /// Emit the value of a `const` in place. The value sees other constants
    /// but none of the locals at the point of use.
    fn emit_const(
        &mut self,
        name: &str,
        constant: &Const,
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        fn is_constant(expr: &HirExpr) -> bool {
            match expr {
                HirExpr::Literal(lit) => *lit != HirLiteral::Unit,
                HirExpr::Var(_) => true,
                HirExpr::Unary(u) => is_constant(&u.operand),
                HirExpr::Cast(c) => is_constant(&c.expr),
                HirExpr::Binary(b) => is_constant(&b.left) && is_constant(&b.right),
                _ => false,
            }
        }
        if !is_constant(&constant.value) {
            return unsupported(format!("value of const `{}`", name));
        }
        if self.open_consts.iter().any(|open| open == name) {
            return unsupported(format!("const `{}` defined through itself", name));
        }
        self.open_consts.push(name.to_string());
        let scopes = std::mem::replace(&mut self.scopes, vec![HashMap::new()]);
        let value = self.emit_value(&constant.value, code);
        self.scopes = scopes;
        self.open_consts.pop();
        let got = value?;
        match constant.ty {
            Some(want) if coerce(got, want, code) => Ok(Ty::Value(want)),
            Some(_) => unsupported(format!("const `{}` without its declared type", name)),
            None => Ok(Ty::Value(got)),
        }
    }

    fn emit_binary(
        &mut self,
        left: &HirExpr,
        op: HirBinaryOp,
        right: &HirExpr,
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        let left_ty = self.emit_value(left, code)?;
        let logical = matches!(op, HirBinaryOp::And | HirBinaryOp::Or);
        if logical && left_ty == VTy::Scalar(Num::Bool) {
            // `a && b` is `if a { b } else { false }`; `b` may trap.
            let mut right_code = Code::new();
            self.depth += 1;
            let right_ty = self.emit_scalar(right, &mut right_code);
            self.depth -= 1;
            if right_ty? != Num::Bool {
                return unsupported("logical operator on a boolean and a non-boolean");
            }
            code.push(Instruction::If(BlockType::Result(ValType::I32)));
            if op == HirBinaryOp::And {
                code.extend(right_code);
                code.extend([Instruction::Else, Instruction::I32Const(0)]);
            } else {
                code.extend([Instruction::I32Const(1), Instruction::Else]);
                code.extend(right_code);
            }
            code.push(Instruction::End);
            return Ok(Ty::Value(left_ty));
        }

        let mut right_code = Code::new();
        let right_ty = self.emit_value(right, &mut right_code)?;
        let (a, b) = match (left_ty, right_ty) {
            (VTy::Enum, VTy::Enum) | (VTy::Str, VTy::Str)
                if matches!(op, HirBinaryOp::Eq | HirBinaryOp::Ne) =>
            {
                code.extend(right_code);
                return binary_op(op, Num::Bool, code);
            }
            (VTy::Enum, VTy::Scalar(b)) if b.is_int() => {
                code.push(Instruction::I64ExtendI32S);
                (Num::I64, b)
            }
            (VTy::Scalar(a), VTy::Enum) if a.is_int() => {
                right_code.push(Instruction::I64ExtendI32S);
                (a, Num::I64)
            }
            (VTy::Scalar(a), VTy::Scalar(b)) => (a, b),
            (a, b) => return unsupported(format!("operator {:?} on {:?}/{:?}", op, a, b)),
        };
        code.extend(right_code);
        let Some(ty) = a.join(b) else {
            return unsupported(format!("mixed operand types {:?}/{:?}", a, b));
        };
        let sign_matters = !matches!(op, HirBinaryOp::Eq | HirBinaryOp::Ne) && !logical;
        if sign_matters && matches!((a, b), (Num::I64, Num::U64) | (Num::U64, Num::I64)) {
            self.ctx.warnings.push(format!(
                "in `{}`: {:?} mixes i64 and u64; both are treated as signed",
                self.func, op
            ));
        }
        binary_op(op, ty, code)
    }

    /// `a..b`, which lowering turns into a call to `range`.
    fn as_range<'h>(&self, iter: &'h HirExpr) -> Option<(&'h HirExpr, &'h HirExpr)> {
        let HirExpr::Call(call) = iter else {
            return None;
        };
        let HirExpr::Var(sym) = call.func else {
            return None;
        };
        let [start, end] = call.args.as_slice() else {
            return None;
        };
        (self.name(sym) == "range" && !self.env.sigs.contains_key("range")).then_some((start, end))
    }

    fn emit_range_loop(
        &mut self,
        sym: Symbol,
        start: &HirExpr,
        end: &HirExpr,
        body: &HirExpr,
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        let next = self.temp(ValType::I64);
        let start_ty = self.emit_int(start, "range", code)?;
        code.push(Instruction::LocalSet(next));
        let end_local = self.temp(ValType::I64);
        let end_ty = self.emit_int(end, "range", code)?;
        code.push(Instruction::LocalSet(end_local));
        let ty = start_ty.join(end_ty).map_or(Num::I64, Num::settled);
        self.scopes.push(HashMap::new());
        let head = LoopHead::Range {
            var: self.declare(sym, VTy::Scalar(ty)),
            next,
            end: end_local,
            ty,
        };
        let result = self.emit_loop(head, body, code);
        self.scopes.pop();
        result.map(|()| Ty::Unit)
    }

    /// `match` as a chain of `if`s over a saved scrutinee. Falling off the
    /// last arm traps.
    fn emit_match(
        &mut self,
        scrutinee: &HirExpr,
        arms: &[HirMatchArm],
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        let ty = self.emit_value(scrutinee, code)?.settled();
        let value = self.temp(ty.val());
        code.push(Instruction::LocalSet(value));
        self.emit_arms(value, ty, arms, code)
    }

    fn emit_arms(
        &mut self,
        value: u32,
        ty: VTy,
        arms: &[HirMatchArm],
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        let Some((arm, rest)) = arms.split_first() else {
            code.push(Instruction::Unreachable);
            return Ok(Ty::Never);
        };
        let mut scope = HashMap::new();
        if let VTy::Sum(id) = ty {
            if self
                .sum_pattern(id, value, &arm.pat, &mut scope, code)?
                .is_some()
            {
                self.scopes.push(scope);
                let result = self.emit_arm(value, ty, false, arm, rest, code);
                self.scopes.pop();
                return result;
            }
        }
        // Leaves a boolean, or nothing if the pattern always matches.
        let always = match &arm.pat {
            HirPat::Wildcard => true,
            HirPat::Var(sym) => match enum_variant(&self.env.enums, self.name(*sym)) {
                Some(discriminant) if ty == VTy::Enum => {
                    code.extend([
                        Instruction::LocalGet(value),
                        Instruction::I32Const(discriminant),
                        Instruction::I32Eq,
                    ]);
                    false
                }
                Some(_) => return unsupported("enum pattern on a non-enum value"),
                None if self.name(*sym).contains('.') => {
                    return unsupported(format!("pattern `{}`", self.name(*sym)))
                }
                None => {
                    let bound = match ty {
                        VTy::Record(id) => {
                            code.push(Instruction::LocalGet(value));
                            self.copy_top(id, false, code)?;
                            let local = self.temp(ValType::I32);
                            code.push(Instruction::LocalSet(local));
                            local
                        }
                        _ => value,
                    };
                    scope.insert(*sym, (bound, ty));
                    true
                }
            },
            HirPat::Literal(HirLiteral::Int(n)) if matches!(ty, VTy::Scalar(t) if t.is_int()) => {
                code.extend([
                    Instruction::LocalGet(value),
                    Instruction::I64Const(*n),
                    Instruction::I64Eq,
                ]);
                false
            }
            HirPat::Literal(HirLiteral::Bool(b)) if ty == VTy::Scalar(Num::Bool) => {
                code.extend([
                    Instruction::LocalGet(value),
                    Instruction::I32Const(i32::from(*b)),
                    Instruction::I32Eq,
                ]);
                false
            }
            other => return unsupported(format!("pattern {:?} on {:?}", other, ty)),
        };
        self.scopes.push(scope);
        let result = self.emit_arm(value, ty, always, arm, rest, code);
        self.scopes.pop();
        result
    }

    /// Emit one arm, whose pattern test (unless it `always` matches) is on
    /// the stack and whose bindings are in scope, and the arms after it.
    fn emit_arm(
        &mut self,
        value: u32,
        ty: VTy,
        always: bool,
        arm: &HirMatchArm,
        rest: &[HirMatchArm],
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        if let Some(guard) = &arm.guard {
            // The guard only runs if the pattern matched.
            let mut guard_code = Code::new();
            self.depth += u32::from(!always);
            let guard_ty = self.emit_scalar(guard, &mut guard_code);
            self.depth -= u32::from(!always);
            if guard_ty? != Num::Bool {
                return unsupported("non-boolean match guard");
            }
            if always {
                code.extend(guard_code);
            } else {
                code.push(Instruction::If(BlockType::Result(ValType::I32)));
                code.extend(guard_code);
                code.extend([
                    Instruction::Else,
                    Instruction::I32Const(0),
                    Instruction::End,
                ]);
            }
        } else if always {
            return self.emit_expr(&arm.body, code);
        }
        self.depth += 1;
        let mut then_code = Code::new();
        let then_ty = self.emit_expr(&arm.body, &mut then_code);
        // The remaining arms do not see this arm's bindings.
        let scope = self.scopes.pop().expect("scope stack is never empty");
        let mut else_code = Code::new();
        let else_ty = self.emit_arms(value, ty, rest, &mut else_code);
        self.scopes.push(scope);
        self.depth -= 1;
        Ok(emit_if(
            (then_ty?, then_code),
            Some((else_ty?, else_code)),
            code,
        ))
    }

    /// Emit an integer operand (an enum value counts as one).
    fn emit_int(&mut self, expr: &HirExpr, what: &str, code: &mut Code) -> Result<Num, WasmError> {
        match self.emit_value(expr, code)? {
            VTy::Scalar(ty) if ty.is_int() => Ok(ty),
            got if coerce(got, VTy::Scalar(Num::I64), code) => Ok(Num::I64),
            got => unsupported(format!("non-integer {:?} as `{}` argument", got, what)),
        }
    }

    /// Emit an address or size as an `i32` in `[0, 2^31)`, trapping otherwise.
    fn emit_address(
        &mut self,
        expr: &HirExpr,
        name: &str,
        code: &mut Code,
    ) -> Result<(), WasmError> {
        self.emit_int(expr, name, code)?;
        let addr = match self.addr {
            Some(addr) => addr,
            None => {
                let addr = self.temp(ValType::I64);
                self.addr = Some(addr);
                addr
            }
        };
        code.extend([
            Instruction::LocalTee(addr),
            Instruction::I64Const(0x7FFF_FFFF),
            Instruction::I64GtU,
            Instruction::If(BlockType::Empty),
            Instruction::Unreachable,
            Instruction::End,
            Instruction::LocalGet(addr),
            Instruction::I32WrapI64,
        ]);
        Ok(())
    }

    /// `str_len(s)` and `str_byte(s, i)` (ADR-016). A string is an `i32`
    /// pointer to a `u32` byte length followed by the bytes; `str_byte`
    /// traps when `i` is outside `[0, str_len(s))`, as Rust's indexing panics.
    fn emit_str_builtin(
        &mut self,
        name: &str,
        args: &[HirExpr],
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        use Instruction as I;
        let arity = if name == "str_len" { 1 } else { 2 };
        if args.len() != arity {
            return unsupported(format!("arity mismatch calling `{}`", name));
        }
        if self.emit_value(&args[0], code)? != VTy::Str {
            return unsupported(format!("non-string argument to `{}`", name));
        }
        if arity == 1 {
            code.extend([load(WasmFieldType::I32, 0), I::I64ExtendI32U]);
            return Ok(Ty::Value(VTy::Scalar(Num::I64)));
        }
        let s = self.temp(ValType::I32);
        code.push(I::LocalSet(s));
        let got = self.emit_value(&args[1], code)?;
        if got != VTy::Scalar(Num::I64) && !coerce(got, VTy::Scalar(Num::I64), code) {
            return unsupported(format!("{:?} index for `{}`", got, name));
        }
        let i = self.temp(ValType::I64);
        code.extend([
            I::LocalTee(i),
            I::I64Const(0),
            I::I64LtS,
            I::LocalGet(i),
            I::LocalGet(s),
            load(WasmFieldType::I32, 0),
            I::I64ExtendI32U,
            I::I64GeS,
            I::I32Or,
            I::If(BlockType::Empty),
            I::Unreachable,
            I::End,
            I::LocalGet(s),
            I::I32Const(4),
            I::I32Add,
            I::LocalGet(i),
            I::I32WrapI64,
            I::I32Add,
            I::I64Load8U(MemArg {
                offset: 0,
                align: 0,
                memory_index: 0,
            }),
        ]);
        Ok(Ty::Value(VTy::Scalar(Num::I64)))
    }

    /// ADR-017: what makes a value of type `ty` a shared, mutable heap value
    /// that a closure may not capture (a record, a map, or a sum type with
    /// one in a payload), or `None` when capturing it copies everything.
    fn shared_heap(&self, ty: VTy, seen: &mut Vec<usize>) -> Option<String> {
        match ty {
            VTy::Record(id) => Some(format!("record type `{}`", self.ctx.records[id].name)),
            VTy::Map(_) | VTy::NewMap => Some("map type".to_string()),
            VTy::Sum(id) if !seen.contains(&id) => {
                seen.push(id);
                let sum = &self.ctx.sums[id];
                sum.variants
                    .iter()
                    .flat_map(|v| v.fields.iter())
                    .find_map(|(_, f, _, _)| self.shared_heap(*f, seen))
                    .map(|inner| format!("type `{}`, which holds a {inner}", sum.name))
            }
            _ => None,
        }
    }

    /// Emit a raw memory intrinsic (see [`MemIntrinsic`]).
    fn emit_mem_intrinsic(
        &mut self,
        op: MemIntrinsic,
        name: &str,
        args: &[HirExpr],
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        use Instruction as I;
        use MemIntrinsic::*;
        if args.len() != op.arity() {
            return unsupported(format!("arity mismatch calling `{}`", name));
        }
        match op {
            Static => {
                let addr = match &args[0] {
                    HirExpr::Literal(HirLiteral::String(n)) => self.env.statics.get(n),
                    _ => None,
                };
                let Some(addr) = addr else {
                    return unsupported("`mem_static` outside the static region");
                };
                code.push(I::I64Const(i64::from(*addr)));
                return Ok(Ty::Value(VTy::Scalar(Num::I64)));
            }
            Alloc => {
                let Some(alloc) = self.ctx.alloc else {
                    return unsupported("allocation in a module without an allocator");
                };
                self.emit_address(&args[0], name, code)?;
                self.emit_address(&args[1], name, code)?;
                code.extend([I::Call(alloc), I::I64ExtendI32U]);
                return Ok(Ty::Value(VTy::Scalar(Num::I64)));
            }
            _ => self.emit_address(&args[0], name, code)?,
        }
        if let Some(value) = args.get(1) {
            let got = self.emit_value(value, code)?;
            let float = matches!(op, StoreF32 | StoreF64);
            match got {
                VTy::Scalar(Num::F64) if float => {}
                VTy::Scalar(ty) if float && ty.is_int() => code.push(I::F64ConvertI64S),
                VTy::Scalar(Num::Bool) if !float => code.push(I::I64ExtendI32S),
                _ if !float && coerce(got, VTy::Scalar(Num::I64), code) => {}
                _ => return unsupported(format!("{:?} value for `{}`", got, name)),
            }
        }
        let mem = |align: u32| MemArg {
            offset: 0,
            align,
            memory_index: 0,
        };
        match op {
            LoadU8 => code.push(I::I64Load8U(mem(0))),
            LoadI32 => code.push(I::I64Load32S(mem(2))),
            LoadI64 => code.push(I::I64Load(mem(3))),
            LoadF32 => code.extend([I::F32Load(mem(2)), I::F64PromoteF32]),
            LoadF64 => code.push(I::F64Load(mem(3))),
            StoreU8 => code.push(I::I64Store8(mem(0))),
            StoreI32 => code.push(I::I64Store32(mem(2))),
            StoreI64 => code.push(I::I64Store(mem(3))),
            StoreF32 => code.extend([I::F32DemoteF64, I::F32Store(mem(2))]),
            StoreF64 => code.push(I::F64Store(mem(3))),
            Alloc | Static => unreachable!("handled above"),
        }
        Ok(match op.result() {
            Some(ValType::F64) => Ty::Value(VTy::Scalar(Num::F64)),
            Some(_) => Ty::Value(VTy::Scalar(Num::I64)),
            None => Ty::Unit,
        })
    }

    /// Emit a float built-in (see [`FloatIntrinsic`]).
    fn emit_float_intrinsic(
        &mut self,
        op: FloatIntrinsic,
        name: &str,
        args: &[HirExpr],
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        let [arg] = args else {
            return unsupported(format!("arity mismatch calling `{}`", name));
        };
        let (instruction, result) = match (op, self.emit_value(arg, code)?) {
            (FloatIntrinsic::Sqrt, VTy::Scalar(Num::F64)) => (Instruction::F64Sqrt, Num::F64),
            (FloatIntrinsic::ToI64, VTy::Scalar(Num::F64)) => {
                (Instruction::I64TruncSatF64S, Num::I64)
            }
            (FloatIntrinsic::FromI64, VTy::Scalar(Num::Bool) | VTy::Enum) => {
                (Instruction::F64ConvertI32S, Num::F64)
            }
            (FloatIntrinsic::FromI64, VTy::Scalar(ty)) if ty.is_int() => {
                (Instruction::F64ConvertI64S, Num::F64)
            }
            (_, got) => return unsupported(format!("{:?} argument to `{}`", got, name)),
        };
        code.push(instruction);
        Ok(Ty::Value(VTy::Scalar(result)))
    }

    /// Call a host function: integers convert to the ABI width, a string
    /// becomes `(pointer to its bytes, byte length)`.
    fn emit_host_call(
        &mut self,
        index: u32,
        import: &WasmImport,
        args: &[HirExpr],
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        let name = &import.name;
        if args.len() != import.args.len() {
            return unsupported(format!("arity mismatch calling `{}`", name));
        }
        for (arg, mapping) in args.iter().zip(&import.args) {
            match (mapping, arg) {
                (HostArg::Int { dol, abi }, _) => {
                    let got = self.emit_value(arg, code)?;
                    let want = match dol {
                        ValType::I32 => VTy::Scalar(Num::Bool),
                        _ => VTy::Scalar(Num::I64),
                    };
                    if !coerce(got, want, code) && got.val() != *dol {
                        return unsupported(format!("{:?} argument to `{}`", got, name));
                    }
                    code.extend(int_conversion(*dol, *abi));
                }
                (HostArg::Str, HirExpr::Literal(HirLiteral::String(s))) => {
                    let (offset, len) = self.string(s)?;
                    code.extend([
                        Instruction::I32Const((offset + 4) as i32),
                        Instruction::I32Const(len as i32),
                    ]);
                }
                (HostArg::Str, _) => {
                    let got = self.emit_value(arg, code)?;
                    if got != VTy::Str {
                        return unsupported(format!("{:?} for a string of `{}`", got, name));
                    }
                    let s = self.temp(ValType::I32);
                    code.extend([
                        Instruction::LocalTee(s),
                        Instruction::I32Const(4),
                        Instruction::I32Add,
                        Instruction::LocalGet(s),
                        load(WasmFieldType::I32, 0),
                    ]);
                }
            }
        }
        code.push(Instruction::Call(index));
        Ok(match (import.result, import.dol_result) {
            (Some(abi), Some(dol)) => {
                code.extend(int_conversion(abi, dol));
                Ty::Value(VTy::Scalar(if dol == ValType::I32 {
                    Num::Bool
                } else {
                    Num::I64
                }))
            }
            (Some(_), None) => {
                code.push(Instruction::Drop);
                Ty::Unit
            }
            _ => Ty::Unit,
        })
    }

    /// Emit an integer bit built-in (see [`BitIntrinsic`]): `i64` operands,
    /// one `i64` result.
    fn emit_bit_intrinsic(
        &mut self,
        op: BitIntrinsic,
        name: &str,
        args: &[HirExpr],
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        if args.len() != op.arity() {
            return unsupported(format!("arity mismatch calling `{}`", name));
        }
        let mut result = Num::I64;
        for (k, arg) in args.iter().enumerate() {
            let ty = self.emit_int(arg, name, code)?;
            // The bits of an unsigned value are still an unsigned value;
            // `sext32` is the one built-in that makes a signed one.
            if k == 0 && ty == Num::U64 && op != BitIntrinsic::Sext32 {
                result = Num::U64;
            }
            code.extend(op.arg_instructions().iter().cloned());
        }
        code.extend(op.op_instructions());
        Ok(Ty::Value(VTy::Scalar(result)))
    }

    /// Emit an expression that must leave exactly one value.
    fn emit_value(&mut self, expr: &HirExpr, code: &mut Code) -> Result<VTy, WasmError> {
        match self.emit_expr(expr, code)? {
            Ty::Value(ty) => Ok(ty),
            _ => unsupported("value-less expression in value position"),
        }
    }

    /// Emit an expression that must leave one scalar (non-collection) value.
    /// `expr as target` (roadmap L1), with Rust's `as` semantics: integer
    /// casts keep the bits, float to integer truncates toward zero and
    /// saturates (NaN is 0), `bool` is 0 or 1. Casting to `bool` or from a
    /// non-scalar is an error, as in Rust.
    fn emit_cast(
        &mut self,
        expr: &HirExpr,
        target: &HirType,
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        use Instruction as I;
        let from = match self.emit_value(expr, code)? {
            VTy::Scalar(num) => num.settled(),
            other => return unsupported(format!("cast of a non-scalar value ({:?})", other)),
        };
        if let HirType::Named(named) = target {
            let name = self.symbols.resolve(named.name).unwrap_or_default();
            if name == "f32" {
                // `f32` still lives in an f64 without rounding, so the cast
                // would be a silent no-op until it is a real type.
                return unsupported("cast to `f32`: comes with an exact f32");
            }
        }
        let to = match self.ctx.val_type(target, self.symbols, &self.env.enums)? {
            Some(VTy::Scalar(num)) => num,
            _ => return unsupported(format!("cast to {:?}", target)),
        };
        // To a sized integer (Rust's `as`): from an integer, keep the low
        // bits and extend; from a float, toward zero and clamped to the
        // target's range (NaN is 0).
        if let Some((bits, signed)) = to.sized() {
            match from {
                f if f.is_int() => to.wrap(code),
                Num::Bool => code.push(I::I64ExtendI32U),
                Num::F64 => {
                    let (lo, hi) = if signed {
                        (
                            -(2f64.powi(bits as i32 - 1)),
                            2f64.powi(bits as i32 - 1) - 1.0,
                        )
                    } else {
                        (0.0, 2f64.powi(bits as i32) - 1.0)
                    };
                    code.push(I::F64Const(lo));
                    code.push(I::F64Max);
                    code.push(I::F64Const(hi));
                    code.push(I::F64Min);
                    code.push(I::I64TruncSatF64S);
                }
                _ => return unsupported(format!("cast from {:?} to {:?}", from, to)),
            }
            return Ok(Ty::Value(VTy::Scalar(to)));
        }
        let instruction = match (from, to) {
            (a, b) if a == b => None,
            // From a sized integer: its canonical value already is the
            // result (sign- or zero-extended), as Rust's `as` gives.
            (f, Num::I64 | Num::U64) if f.sized().is_some() => None,
            (f, Num::F64) if f.sized().is_some() => Some(I::F64ConvertI64S),
            (Num::I64 | Num::U64, Num::I64 | Num::U64) => None,
            (Num::I64, Num::F64) => Some(I::F64ConvertI64S),
            (Num::U64, Num::F64) => Some(I::F64ConvertI64U),
            (Num::F64, Num::I64) => Some(I::I64TruncSatF64S),
            (Num::F64, Num::U64) => Some(I::I64TruncSatF64U),
            (Num::Bool, Num::I64 | Num::U64) => Some(I::I64ExtendI32U),
            (Num::Bool, Num::F64) => Some(I::F64ConvertI32U),
            (_, Num::Bool) => {
                return unsupported(format!(
                    "cast from {:?} to bool: `as` cannot make a bool; compare instead (`x != 0`)",
                    from
                ))
            }
            (from, to) => return unsupported(format!("cast from {:?} to {:?}", from, to)),
        };
        code.extend(instruction);
        Ok(Ty::Value(VTy::Scalar(to)))
    }

    fn emit_scalar(&mut self, expr: &HirExpr, code: &mut Code) -> Result<Num, WasmError> {
        match self.emit_value(expr, code)? {
            VTy::Scalar(ty) => Ok(ty),
            other => unsupported(format!("non-scalar {:?} in scalar position", other)),
        }
    }

    /// Emit `args`, checking them against `params`.
    fn emit_args(
        &mut self,
        args: &[HirExpr],
        params: &[VTy],
        callee: &str,
        code: &mut Code,
    ) -> Result<(), WasmError> {
        if params.len() != args.len() {
            return unsupported(format!("arity mismatch calling `{}`", callee));
        }
        for (arg, want) in args.iter().zip(params) {
            let got = self.emit_value(arg, code)?;
            if !coerce(got, *want, code) {
                return unsupported(format!("argument type mismatch calling `{}`", callee));
            }
        }
        Ok(())
    }

    /// Call through a closure value:
    /// `callee; local.tee c; env(c); args...; slot(c); call_indirect`.
    fn emit_indirect_call(
        &mut self,
        callee: &HirExpr,
        args: &[HirExpr],
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        let VTy::Closure(sig_index) = self.emit_value(callee, code)? else {
            return unsupported("call of a non-function value");
        };
        let sig = self.ctx.sigs[sig_index as usize].clone();
        // A fresh temporary per call site: arguments may contain indirect calls.
        let closure = self.temp(ValType::I64);
        code.extend([
            Instruction::LocalTee(closure),
            Instruction::I64Const(32),
            Instruction::I64ShrU,
            Instruction::I32WrapI64,
        ]);
        self.emit_args(args, &sig.params, "closure", code)?;
        code.extend([
            Instruction::LocalGet(closure),
            Instruction::I32WrapI64,
            Instruction::CallIndirect {
                ty: self.ctx.type_base + sig_index,
                table: 0,
            },
        ]);
        Ok(sig.result.map_or(Ty::Unit, Ty::Value))
    }

    /// Lift `lambda` to a top-level function and leave its closure value.
    fn emit_lambda(&mut self, lambda: &HirLambdaExpr, code: &mut Code) -> Result<Ty, WasmError> {
        let mut params = Vec::new();
        for param in &lambda.params {
            let HirPat::Var(sym) = param.pat else {
                return unsupported("non-variable lambda parameter pattern");
            };
            if param.ty == HirType::Error {
                return unsupported("lambda parameter without a type annotation");
            }
            let Some(ty) = self
                .ctx
                .val_type(&param.ty, self.symbols, &self.env.enums)?
            else {
                return unsupported("unit-typed lambda parameter");
            };
            params.push((sym, ty));
        }
        let declared = match &lambda.return_type {
            Some(ty) => Some(self.ctx.val_type(ty, self.symbols, &self.env.enums)?),
            None => None,
        };

        // Captures: free variables of the body bound to locals here. A fused
        // name like `t.0` or `xs.len` captures its base local.
        let mut bound: Vec<Symbol> = params.iter().map(|(sym, _)| *sym).collect();
        let mut free = Vec::new();
        free_vars(&lambda.body, &mut bound, &mut free);
        let mut captures: Vec<(Symbol, u32, VTy)> = Vec::new();
        for sym in free {
            let sym = match self.find_local(sym) {
                Some(_) => sym,
                None => match self
                    .name(sym)
                    .rsplit_once('.')
                    .and_then(|(base, _)| self.find_name(base))
                {
                    Some(base) => base,
                    None => continue,
                },
            };
            if captures.iter().any(|(s, _, _)| *s == sym) || bound.contains(&sym) {
                continue;
            }
            let (index, ty) = self.lookup(sym)?;
            if let Some(kind) = self.shared_heap(ty, &mut Vec::new()) {
                return Err(WasmError::new(format!(
                    "closure captures `{}` of {kind}; pass it as a parameter (ADR-017)",
                    self.name(sym)
                )));
            }
            captures.push((sym, index, ty));
        }

        // Reserve the table slot before the body lifts any nested lambdas.
        let slot = self.ctx.lifted.len() as u32;
        self.ctx.lifted.push(None);

        let (symbols, env, func) = (self.symbols, self.env, self.func);
        let mut inner = Emitter::new(self.ctx, symbols, env, 1 + params.len() as u32);
        inner.func = func;
        inner.result = declared.flatten();
        inner.infer_result = declared.is_none();
        for (i, (sym, ty)) in params.iter().enumerate() {
            inner.scopes[0].insert(*sym, (1 + i as u32, *ty));
        }
        let mut body_code = Code::new();
        // Prologue: copy captures out of the environment (local 0).
        for (k, (sym, _, ty)) in captures.iter().enumerate() {
            let index = inner.declare(*sym, *ty);
            inner.readonly.insert(index);
            body_code.extend([
                Instruction::LocalGet(0),
                load(field_type(ty.val())?, env_offset(k)),
                Instruction::LocalSet(index),
            ]);
        }
        match &lambda.body {
            HirExpr::Block(block) => inner.emit_body(block, &mut body_code)?,
            expr => {
                let block = HirBlockExpr {
                    stmts: Vec::new(),
                    expr: Some(expr.clone()),
                };
                inner.emit_body(&block, &mut body_code)?
            }
        }
        body_code.push(Instruction::End);
        let function = inner.finish(&body_code);
        let sig = ClosureSig {
            params: params.iter().map(|(_, ty)| *ty).collect(),
            result: inner.result,
        };
        let sig_index = self.ctx.intern(sig);
        self.ctx.lifted[slot as usize] = Some((sig_index, function));

        if captures.is_empty() {
            code.push(Instruction::I64Const(i64::from(slot)));
        } else {
            let env = self.emit_alloc(env_offset(captures.len()), 8, code)?;
            for (k, (_, index, ty)) in captures.iter().enumerate() {
                code.extend([
                    Instruction::LocalGet(env),
                    Instruction::LocalGet(*index),
                    store(field_type(ty.val())?, env_offset(k)),
                ]);
                // Captured by value: later assignments would be invisible.
                self.readonly.insert(*index);
            }
            code.extend([
                Instruction::LocalGet(env),
                Instruction::I64ExtendI32U,
                Instruction::I64Const(32),
                Instruction::I64Shl,
                Instruction::I64Const(i64::from(slot)),
                Instruction::I64Or,
            ]);
        }
        Ok(Ty::Value(VTy::Closure(sig_index)))
    }

    /// A top-level function named as a value (ADR-018): a closure with no
    /// environment whose table slot holds a wrapper that drops the
    /// environment parameter and calls the function.
    fn emit_function_value(&mut self, sig: &FuncSig, code: &mut Code) -> Ty {
        let mut function = Function::new([]);
        for i in 0..sig.params.len() as u32 {
            function.instruction(&Instruction::LocalGet(1 + i));
        }
        function.instruction(&Instruction::Call(sig.index));
        function.instruction(&Instruction::End);
        let sig_index = self.ctx.intern(ClosureSig {
            params: sig.params.clone(),
            result: sig.result,
        });
        let slot = self.ctx.lifted.len() as u32;
        self.ctx.lifted.push(Some((sig_index, function)));
        code.push(Instruction::I64Const(i64::from(slot)));
        Ty::Value(VTy::Closure(sig_index))
    }

    fn emit_block(&mut self, block: &HirBlockExpr, code: &mut Code) -> Result<Ty, WasmError> {
        let mut diverged = false;
        for stmt in &block.stmts {
            diverged |= self.emit_stmt(stmt, code)? == Ty::Never;
        }
        let ty = match &block.expr {
            Some(expr) => self.emit_expr(expr, code)?,
            None => Ty::Unit,
        };
        Ok(if diverged && ty == Ty::Unit {
            Ty::Never
        } else {
            ty
        })
    }

    /// `block { loop { <head>; body; br 0 } }`
    fn emit_loop(
        &mut self,
        head: LoopHead<'_>,
        body: &HirExpr,
        code: &mut Code,
    ) -> Result<(), WasmError> {
        // Each iteration starts from the record stack as it was before the
        // loop (ADR-021): a loop never grows it.
        let mark = self
            .rec_base()
            .map(|base| (base, self.rec_mark(base, code)));
        code.push(Instruction::Block(BlockType::Empty));
        code.push(Instruction::Loop(BlockType::Empty));
        if let Some((base, mark)) = mark {
            Self::rec_reset(base, mark, code);
        }
        self.depth += 2;
        self.loops.push(LoopLabels {
            break_depth: self.depth - 1,
            continue_depth: self.depth,
        });
        let result = self.emit_loop_body(head, body, code);
        self.loops.pop();
        self.depth -= 2;
        result?;
        code.push(Instruction::Br(0));
        code.push(Instruction::End);
        code.push(Instruction::End);
        Ok(())
    }

    fn emit_loop_body(
        &mut self,
        head: LoopHead<'_>,
        body: &HirExpr,
        code: &mut Code,
    ) -> Result<(), WasmError> {
        match head {
            LoopHead::Always => {}
            LoopHead::While(cond) => {
                if self.emit_scalar(cond, code)? != Num::Bool {
                    return unsupported("non-boolean `while` condition");
                }
                code.push(Instruction::I32Eqz);
                code.push(Instruction::BrIf(1));
            }
            LoopHead::Each {
                var,
                elem,
                stride,
                offset,
                data,
                len,
                idx,
            } => code.extend([
                // exit once idx == len
                Instruction::LocalGet(idx),
                Instruction::LocalGet(len),
                Instruction::I32GeU,
                Instruction::BrIf(1),
                // var = data[idx]
                Instruction::LocalGet(data),
                Instruction::LocalGet(idx),
                Instruction::I32Const(stride as i32),
                Instruction::I32Mul,
                Instruction::I32Add,
                load(elem, offset),
                Instruction::LocalSet(var),
                // idx += 1 before the body, so `continue` advances
                Instruction::LocalGet(idx),
                Instruction::I32Const(1),
                Instruction::I32Add,
                Instruction::LocalSet(idx),
            ]),
            LoopHead::Range { var, next, end, ty } => code.extend([
                Instruction::LocalGet(next),
                Instruction::LocalGet(end),
                if ty == Num::U64 {
                    Instruction::I64GeU
                } else {
                    Instruction::I64GeS
                },
                Instruction::BrIf(1),
                Instruction::LocalGet(next),
                Instruction::LocalTee(var),
                Instruction::I64Const(1),
                Instruction::I64Add,
                Instruction::LocalSet(next),
            ]),
        }
        if let Ty::Value(_) = self.emit_expr(body, code)? {
            code.push(Instruction::Drop);
        }
        Ok(())
    }

    /// Call the bump allocator for `size` bytes aligned to `align`, trapping
    /// if it fails; returns a fresh `i32` local holding the pointer.
    fn emit_alloc(&mut self, size: u32, align: u32, code: &mut Code) -> Result<u32, WasmError> {
        let Some(alloc) = self.ctx.alloc else {
            return unsupported("allocation in a module without an allocator");
        };
        let ptr = self.temp(ValType::I32);
        code.extend([
            Instruction::I32Const(size as i32),
            Instruction::I32Const(align as i32),
            Instruction::Call(alloc),
            Instruction::LocalTee(ptr),
            Instruction::I32Eqz,
            Instruction::If(BlockType::Empty),
            Instruction::Unreachable,
            Instruction::End,
        ]);
        Ok(ptr)
    }

    /// Emit each element of a collection literal into its own buffer; every
    /// element must be a scalar.
    fn emit_elements(
        &mut self,
        items: &[HirExpr],
        what: &str,
    ) -> Result<Vec<(Num, Code)>, WasmError> {
        items
            .iter()
            .map(|item| {
                let mut item_code = Code::new();
                match self.emit_value(item, &mut item_code)? {
                    VTy::Scalar(ty) => Ok((ty.settled(), item_code)),
                    _ => unsupported(format!("nested collection in a {}", what)),
                }
            })
            .collect()
    }

    /// `[a, b, ...]`: allocate the header and element buffer, then store
    /// each element. See the module docs for the layout.
    fn emit_list(&mut self, items: &[HirExpr], code: &mut Code) -> Result<Ty, WasmError> {
        let elements = self.emit_elements(items, "list")?;
        let Some(&(elem_ty, _)) = elements.first() else {
            return unsupported("empty list literal (element type unknown)");
        };
        if elements.iter().any(|(ty, _)| *ty != elem_ty) {
            return unsupported("list with mixed element types");
        }
        let elem = field_type(elem_ty.val())?;
        let len = elements.len() as u32;

        let header = self.emit_alloc(LIST_HEADER_SIZE, 4, code)?;
        let data = self.emit_alloc(len * elem.size(), elem.alignment(), code)?;
        code.extend([
            Instruction::LocalGet(header),
            Instruction::LocalGet(data),
            store(WasmFieldType::I32, LIST_PTR_OFFSET),
            Instruction::LocalGet(header),
            Instruction::I32Const(len as i32),
            store(WasmFieldType::I32, LIST_LEN_OFFSET),
        ]);
        for (k, (_, item_code)) in elements.into_iter().enumerate() {
            code.push(Instruction::LocalGet(data));
            code.extend(item_code);
            code.push(store(elem, k as u32 * elem.size()));
        }
        code.push(Instruction::LocalGet(header));
        Ok(Ty::Value(VTy::List(elem_ty)))
    }

    /// `(a, b, ...)`: allocate a struct with the tuple's layout and store
    /// each field.
    fn emit_tuple(&mut self, items: &[HirExpr], code: &mut Code) -> Result<Ty, WasmError> {
        let elements = self.emit_elements(items, "tuple")?;
        let shape = elements.iter().map(|(ty, _)| *ty).collect::<Vec<_>>();
        let id = self.ctx.tuple_layout(&shape)?;
        let layout = &self.ctx.tuples[id].1;
        let (size, align) = (layout.total_size, layout.alignment);

        let ptr = self.emit_alloc(size, align, code)?;
        for (k, (_, item_code)) in elements.into_iter().enumerate() {
            let field = &self.ctx.tuples[id].1.fields[k];
            code.push(Instruction::LocalGet(ptr));
            code.extend(item_code);
            code.push(store(field.wasm_type, field.offset));
        }
        code.push(Instruction::LocalGet(ptr));
        Ok(Ty::Value(VTy::Tuple(id)))
    }

    /// Construct variant `tag` of sum `id`: allocate the sum's block, store
    /// the tag, then the fields (positional for `Circle(r)` and unit
    /// variants, by name for `Rect { w: .., h: .. }`).
    fn emit_variant(
        &mut self,
        id: usize,
        tag: usize,
        args: VariantArgs,
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        let sum = self.ctx.sums[id].clone();
        let variant = &sum.variants[tag];
        let full = format!("{}.{}", sum.name, variant.name);
        let ptr = self.emit_alloc(sum.size, sum.align, code)?;
        code.extend([
            Instruction::LocalGet(ptr),
            Instruction::I32Const(tag as i32),
            store(WasmFieldType::I32, 0),
        ]);
        // (field index, value) in source order
        let values: Vec<(usize, &HirExpr)> = match args {
            VariantArgs::Positional(_) if variant.named => {
                return unsupported(format!(
                    "variant `{}` is built with `{{ field: value }}`",
                    full
                ))
            }
            VariantArgs::Positional(items) => {
                if items.len() != variant.fields.len() {
                    return unsupported(format!(
                        "variant `{}` takes {} value(s), got {}",
                        full,
                        variant.fields.len(),
                        items.len()
                    ));
                }
                items.iter().enumerate().collect()
            }
            VariantArgs::Named(_) if !variant.named => {
                return unsupported(format!("variant `{}` is built with `(values)`", full))
            }
            VariantArgs::Named(items) => {
                let mut seen = vec![false; variant.fields.len()];
                let mut out = Vec::new();
                for (sym, value) in items {
                    let fname = self.name(*sym).to_string();
                    let Some(k) = variant.fields.iter().position(|f| f.0 == fname) else {
                        return unsupported(format!("no field `{}` in variant `{}`", fname, full));
                    };
                    if std::mem::replace(&mut seen[k], true) {
                        return unsupported(format!("field `{}` given twice", fname));
                    }
                    out.push((k, value));
                }
                if let Some(k) = seen.iter().position(|s| !s) {
                    return unsupported(format!(
                        "missing field `{}` of variant `{}`",
                        variant.fields[k].0, full
                    ));
                }
                out
            }
        };
        for (k, value) in values {
            let (fname, want, stored, offset) = variant.fields[k].clone();
            code.push(Instruction::LocalGet(ptr));
            match self.emit_value(value, code)? {
                got if coerce(got, want, code) => {}
                got => {
                    return unsupported(format!(
                        "field `{}` of variant `{}` has type {:?}, the value is {:?}",
                        fname, full, want, got
                    ))
                }
            }
            if let VTy::Record(rid) = want {
                self.copy_top(rid, true, code)?;
            }
            code.push(store(stored, offset));
        }
        code.push(Instruction::LocalGet(ptr));
        Ok(Ty::Value(VTy::Sum(id)))
    }

    /// The test of a variant pattern on the sum value in local `value`:
    /// binds its sub-pattern variables in `scope` (loading the fields first,
    /// which is safe whatever the variant, see [`Sum`]) and leaves the
    /// boolean on the stack. `None` if `pat` is not a variant pattern (a
    /// wildcard or a binding of the whole value).
    fn sum_pattern(
        &mut self,
        id: usize,
        value: u32,
        pat: &HirPat,
        scope: &mut HashMap<Symbol, (u32, VTy)>,
        code: &mut Code,
    ) -> Result<Option<()>, WasmError> {
        let sum = self.ctx.sums[id].clone();
        let (name, subs): (String, &[HirPat]) = match pat {
            HirPat::Var(sym) => (self.name(*sym).to_string(), &[]),
            HirPat::Constructor(c) => (self.name(c.name).to_string(), &c.fields),
            _ => return Ok(None),
        };
        let variant_name = match name.rsplit_once('.') {
            Some((base, v)) if base == sum.name => v.to_string(),
            Some(_) => {
                return unsupported(format!(
                    "pattern `{}` is not a variant of `{}`",
                    name, sum.name
                ))
            }
            None => name.clone(),
        };
        let Some(tag) = sum.variants.iter().position(|v| v.name == variant_name) else {
            if matches!(pat, HirPat::Var(_)) && !name.contains('.') {
                return Ok(None); // a binding of the whole value
            }
            return unsupported(format!(
                "pattern `{}` is not a variant of `{}`",
                name, sum.name
            ));
        };
        let variant = &sum.variants[tag];
        let full = format!("{}.{}", sum.name, variant.name);
        // (field index, sub-pattern)
        let mut fields: Vec<(usize, &HirPat)> = Vec::new();
        if variant.named {
            for sub in subs {
                let (fname, p) = match sub {
                    HirPat::Var(sym) => (self.name(*sym).to_string(), sub),
                    HirPat::Constructor(c) if c.fields.len() == 1 => {
                        (self.name(c.name).to_string(), &c.fields[0])
                    }
                    other => {
                        return unsupported(format!("field pattern {:?} in `{}`", other, full))
                    }
                };
                let Some(k) = variant.fields.iter().position(|f| f.0 == fname) else {
                    return unsupported(format!("no field `{}` in variant `{}`", fname, full));
                };
                fields.push((k, p));
            }
        } else {
            if subs.len() != variant.fields.len()
                && !(subs.is_empty() && matches!(pat, HirPat::Var(_)))
            {
                return unsupported(format!(
                    "variant `{}` takes {} value(s), the pattern has {}",
                    full,
                    variant.fields.len(),
                    subs.len()
                ));
            }
            if matches!(pat, HirPat::Var(_)) && !variant.fields.is_empty() {
                return unsupported(format!(
                    "variant `{}` takes {} value(s), the pattern has 0",
                    full,
                    variant.fields.len()
                ));
            }
            fields.extend(subs.iter().enumerate());
        }
        let mut tests: Vec<Code> = Vec::new();
        for (k, p) in fields {
            let (_, vty, stored, offset) = variant.fields[k].clone();
            match p {
                HirPat::Wildcard => {}
                HirPat::Var(sym) => {
                    let local = self.temp(vty.val());
                    code.extend([
                        Instruction::LocalGet(value),
                        load(stored, offset),
                        Instruction::LocalSet(local),
                    ]);
                    scope.insert(*sym, (local, vty));
                }
                HirPat::Literal(HirLiteral::Int(n)) if matches!(vty, VTy::Scalar(t) if t.is_int()) =>
                {
                    tests.push(vec![
                        Instruction::LocalGet(value),
                        load(stored, offset),
                        Instruction::I64Const(*n),
                        Instruction::I64Eq,
                    ]);
                }
                HirPat::Literal(HirLiteral::Bool(b)) if vty == VTy::Scalar(Num::Bool) => {
                    tests.push(vec![
                        Instruction::LocalGet(value),
                        load(stored, offset),
                        Instruction::I32Const(i32::from(*b)),
                        Instruction::I32Eq,
                    ]);
                }
                other => {
                    return unsupported(format!("pattern {:?} on a field of `{}`", other, full))
                }
            }
        }
        code.extend([
            Instruction::LocalGet(value),
            load(WasmFieldType::I32, 0),
            Instruction::I32Const(tag as i32),
            Instruction::I32Eq,
        ]);
        for test in tests {
            code.extend(test);
            code.push(Instruction::I32And);
        }
        Ok(Some(()))
    }

    /// `Name { f: v, ... }`: every field of the record exactly once, in any
    /// order. Values are evaluated in source order and stored into a fresh
    /// allocation.
    fn emit_record(&mut self, record: &HirRecordExpr, code: &mut Code) -> Result<Ty, WasmError> {
        let name = self.name(record.name).to_string();
        if let Some(variant) = self.ctx.sum_variant(&name) {
            let (id, tag) = variant.map_err(WasmError::new)?;
            return self.emit_variant(id, tag, VariantArgs::Named(&record.fields), code);
        }
        let Some(id) = self.ctx.record(&name) else {
            return unsupported(format!("record `{}`", name));
        };
        let layout = self.ctx.records[id].layout.clone();
        let types = self.ctx.records[id].fields.clone();
        let mut seen = vec![false; types.len()];
        let ptr = match self.rec_base() {
            Some(base) => {
                let bytes = self.record_bytes(id);
                self.rec_alloc(base, bytes, code)
            }
            None => self.emit_alloc(layout.total_size, layout.alignment, code)?,
        };
        for (field_sym, value) in &record.fields {
            let field = self.name(*field_sym).to_string();
            let Some(k) = layout.fields.iter().position(|f| f.name == field) else {
                return unsupported(format!(
                    "record literal: no field `{}` in `{}`",
                    field, name
                ));
            };
            if std::mem::replace(&mut seen[k], true) {
                return unsupported(format!("record literal: field `{}` given twice", field));
            }
            code.push(Instruction::LocalGet(ptr));
            match self.emit_value(value, code)? {
                got if coerce(got, types[k], code) => {}
                got => {
                    return unsupported(format!(
                        "record literal: field `{}` of `{}` has type {:?}, the value is {:?}",
                        field, name, types[k], got
                    ))
                }
            }
            code.push(store(layout.fields[k].wasm_type, layout.fields[k].offset));
        }
        if let Some(k) = seen.iter().position(|s| !s) {
            return unsupported(format!(
                "record literal: missing field `{}` of `{}`",
                layout.fields[k].name, name
            ));
        }
        code.push(Instruction::LocalGet(ptr));
        Ok(Ty::Value(VTy::Record(id)))
    }

    /// `base.field` as an assignment target: the fused name `p.x` or a
    /// `Field` expression whose base is a plain name.
    fn field_place(&self, lhs: &HirExpr) -> Option<(String, String)> {
        let (base, field) = match lhs {
            HirExpr::Var(sym) => {
                let name = self.name(*sym);
                if self.find_local(*sym).is_some() || self.env.globals.contains_key(name) {
                    return None;
                }
                let (base, field) = name.rsplit_once('.')?;
                (base.to_string(), field.to_string())
            }
            HirExpr::Field(f) => match &f.base {
                HirExpr::Var(b) => (self.name(*b).to_string(), self.name(f.field).to_string()),
                _ => return None,
            },
            _ => return None,
        };
        Some((base, field))
    }

    /// `base.field = value` on a record (records are references: every copy
    /// of the pointer sees the write).
    fn emit_field_store(
        &mut self,
        base: &str,
        field: &str,
        value: &HirExpr,
        code: &mut Code,
    ) -> Result<Ty, WasmError> {
        let (index, ty) = self.lookup_name(base)?;
        let VTy::Record(id) = ty else {
            return unsupported(format!(
                "assignment to `{}.{}`: only record fields can be assigned",
                base, field
            ));
        };
        let record = &self.ctx.records[id];
        let Some(k) = record.layout.fields.iter().position(|f| f.name == field) else {
            return unsupported(format!("no field `{}` in `{}`", field, record.name));
        };
        let (want, slot) = (record.fields[k], record.layout.fields[k].clone());
        code.push(Instruction::LocalGet(index));
        match self.emit_expr(value, code)? {
            Ty::Value(got) if coerce(got, want, code) => {}
            Ty::Never => return Ok(Ty::Never),
            got => {
                return unsupported(format!(
                    "assignment to `{}.{}`: field type {:?}, value {:?}",
                    base, field, want, got
                ))
            }
        }
        code.push(store(slot.wasm_type, slot.offset));
        Ok(Ty::Unit)
    }

    /// Read field `field` of the tuple or record pointer on the stack (of
    /// type `base`).
    fn emit_tuple_field(&self, base: VTy, field: &str, code: &mut Code) -> Result<Ty, WasmError> {
        if let VTy::Record(id) = base {
            let record = &self.ctx.records[id];
            let Some(k) = record.layout.fields.iter().position(|f| f.name == field) else {
                return unsupported(format!("no field `{}` in `{}`", field, record.name));
            };
            let slot = &record.layout.fields[k];
            code.push(load(slot.wasm_type, slot.offset));
            return Ok(Ty::Value(record.fields[k]));
        }
        let VTy::Tuple(id) = base else {
            return unsupported(format!("field access `.{}`", field));
        };
        let (shape, layout) = &self.ctx.tuples[id];
        let found = field
            .parse()
            .ok()
            .and_then(|k: usize| Some((*shape.get(k)?, layout.fields.get(k)?)));
        let Some((ty, field)) = found else {
            return unsupported(format!("tuple field `.{}`", field));
        };
        code.push(load(field.wasm_type, field.offset));
        Ok(Ty::Value(VTy::Scalar(ty)))
    }

    /// `xs[i]` and `xs.len()` on a local list, which the parser produces as
    /// calls. Returns `None` if `func` is not one of those.
    /// The map named `base` (a local, a global, or a field of a local
    /// record), pushed on the stack.
    fn emit_map_base(&mut self, base: &str, code: &mut Code) -> Result<Option<usize>, WasmError> {
        if let Ok((local, ty)) = self.lookup_name(base) {
            let VTy::Map(id) = ty else { return Ok(None) };
            code.push(Instruction::LocalGet(local));
            return Ok(Some(id));
        }
        if let Some(&(index, VTy::Map(id))) = self.env.globals.get(base) {
            code.push(Instruction::GlobalGet(index));
            return Ok(Some(id));
        }
        let Some((record, field)) = base.rsplit_once('.') else {
            return Ok(None);
        };
        let Ok((local, ty @ VTy::Record(_))) = self.lookup_name(record) else {
            return Ok(None);
        };
        let mut base_code = vec![Instruction::LocalGet(local)];
        match self.emit_tuple_field(ty, field, &mut base_code)? {
            Ty::Value(VTy::Map(id)) => {
                code.extend(base_code);
                Ok(Some(id))
            }
            _ => Ok(None),
        }
    }

    /// Address of entry `idx` of the map in local `map`.
    fn map_entry(map: u32, idx: u32) -> [Instruction<'static>; 6] {
        [
            Instruction::LocalGet(map),
            load(WasmFieldType::I32, MAP_PTR_OFFSET),
            Instruction::LocalGet(idx),
            Instruction::I32Const(4), // log2(MAP_ENTRY_SIZE)
            Instruction::I32Shl,
            Instruction::I32Add,
        ]
    }

    /// Set `idx` to the first entry of the map in `map` whose key is not
    /// below the key in `key`; leave whether that entry has the key.
    fn emit_map_seek(&mut self, map: u32, key: u32, key_ty: Num, code: &mut Code) -> u32 {
        let idx = self.temp(ValType::I32);
        let below = if key_ty == Num::U64 {
            Instruction::I64GeU
        } else {
            Instruction::I64GeS
        };
        code.extend([
            Instruction::I32Const(0),
            Instruction::LocalSet(idx),
            Instruction::Block(BlockType::Empty),
            Instruction::Loop(BlockType::Empty),
            Instruction::LocalGet(idx),
            Instruction::LocalGet(map),
            load(WasmFieldType::I32, MAP_LEN_OFFSET),
            Instruction::I32GeU,
            Instruction::BrIf(1),
        ]);
        code.extend(Self::map_entry(map, idx));
        code.extend([
            load(WasmFieldType::I64, 0),
            Instruction::LocalGet(key),
            below,
            Instruction::BrIf(1),
            Instruction::LocalGet(idx),
            Instruction::I32Const(1),
            Instruction::I32Add,
            Instruction::LocalSet(idx),
            Instruction::Br(0),
            Instruction::End,
            Instruction::End,
            // found = idx < len && entry[idx].key == key
            Instruction::LocalGet(idx),
            Instruction::LocalGet(map),
            load(WasmFieldType::I32, MAP_LEN_OFFSET),
            Instruction::I32LtU,
            Instruction::If(BlockType::Result(ValType::I32)),
        ]);
        code.extend(Self::map_entry(map, idx));
        code.extend([
            load(WasmFieldType::I64, 0),
            Instruction::LocalGet(key),
            Instruction::I64Eq,
            Instruction::Else,
            Instruction::I32Const(0),
            Instruction::End,
        ]);
        idx
    }

    /// Copy entry `from` to entry `to` of the map in `map`.
    fn map_move(map: u32, from: u32, to: u32, code: &mut Code) {
        for word in [0, 8] {
            code.extend(Self::map_entry(map, to));
            code.extend(Self::map_entry(map, from));
            code.extend([
                load(WasmFieldType::I64, word),
                store(WasmFieldType::I64, word),
            ]);
        }
    }

    /// Emit an integer key of type `key_ty` into a fresh `i64` local.
    fn emit_map_key(
        &mut self,
        key: &HirExpr,
        key_ty: Num,
        code: &mut Code,
    ) -> Result<u32, WasmError> {
        match self.emit_value(key, code)? {
            got if coerce(got, VTy::Scalar(key_ty), code) => {}
            got => {
                return unsupported(format!(
                    "map key {:?} where the key type is {:?}",
                    got, key_ty
                ))
            }
        }
        let local = self.temp(ValType::I64);
        code.push(Instruction::LocalSet(local));
        Ok(local)
    }

    /// Emit a value of map value type `want` into a fresh local.
    fn emit_map_value(
        &mut self,
        value: &HirExpr,
        want: VTy,
        code: &mut Code,
    ) -> Result<u32, WasmError> {
        match self.emit_value(value, code)? {
            got if coerce(got, want, code) => {}
            got => {
                return unsupported(format!(
                    "map value {:?} where the value type is {:?}",
                    got, want
                ))
            }
        }
        if let VTy::Record(id) = want {
            self.copy_top(id, true, code)?;
        }
        let local = self.temp(want.val());
        code.push(Instruction::LocalSet(local));
        Ok(local)
    }

    /// `Map.new()`, `m[k]` and the map methods.
    fn emit_map_call(
        &mut self,
        func: Symbol,
        name: &str,
        args: &[HirExpr],
        code: &mut Code,
    ) -> Result<Option<Ty>, WasmError> {
        if name == "Map.new" {
            if !args.is_empty() {
                return unsupported("`Map.new()` takes no arguments");
            }
            let ptr = self.emit_alloc(MAP_HEADER_SIZE, 4, code)?;
            for offset in [MAP_PTR_OFFSET, MAP_LEN_OFFSET, MAP_CAP_OFFSET] {
                code.extend([
                    Instruction::LocalGet(ptr),
                    Instruction::I32Const(0),
                    store(WasmFieldType::I32, offset),
                ]);
            }
            code.push(Instruction::LocalGet(ptr));
            return Ok(Some(Ty::Value(VTy::NewMap)));
        }
        // m[k]
        if let (Ok((local, VTy::Map(id))), [key]) = (self.lookup(func), args) {
            let (key_ty, value_ty) = self.ctx.maps[id];
            let map = self.temp(ValType::I32);
            code.push(Instruction::LocalGet(local));
            code.push(Instruction::LocalSet(map));
            let key = self.emit_map_key(key, key_ty, code)?;
            let idx = self.emit_map_seek(map, key, key_ty, code);
            code.extend([
                Instruction::I32Eqz,
                Instruction::If(BlockType::Empty),
                Instruction::Unreachable,
                Instruction::End,
            ]);
            code.extend(Self::map_entry(map, idx));
            code.push(load(field_type(value_ty.val())?, MAP_VALUE_OFFSET));
            return Ok(Some(Ty::Value(value_ty)));
        }
        let Some((base, method)) = name.rsplit_once('.') else {
            return Ok(None);
        };
        if !matches!(
            method,
            "insert" | "remove" | "get_or" | "contains_key" | "len"
        ) {
            return Ok(None);
        }
        let mut base_code = Code::new();
        let Some(id) = self.emit_map_base(base, &mut base_code)? else {
            return Ok(None);
        };
        let (key_ty, value_ty) = self.ctx.maps[id];
        let stored = field_type(value_ty.val())?;
        let map = self.temp(ValType::I32);
        code.extend(base_code);
        code.push(Instruction::LocalSet(map));
        let arity = match method {
            "insert" | "get_or" => 2,
            "len" => 0,
            _ => 1,
        };
        if args.len() != arity {
            return unsupported(format!("`{}` takes {} argument(s)", method, arity));
        }
        if method == "len" {
            code.extend([
                Instruction::LocalGet(map),
                load(WasmFieldType::I32, MAP_LEN_OFFSET),
                Instruction::I64ExtendI32U,
            ]);
            return Ok(Some(Ty::Value(VTy::Scalar(Num::I64))));
        }
        let key = self.emit_map_key(&args[0], key_ty, code)?;
        match method {
            "contains_key" => {
                self.emit_map_seek(map, key, key_ty, code);
                Ok(Some(Ty::Value(VTy::Scalar(Num::Bool))))
            }
            "get_or" => {
                let default = self.emit_map_value(&args[1], value_ty, code)?;
                let idx = self.emit_map_seek(map, key, key_ty, code);
                code.push(Instruction::If(BlockType::Result(value_ty.val())));
                code.extend(Self::map_entry(map, idx));
                code.extend([
                    load(stored, MAP_VALUE_OFFSET),
                    Instruction::Else,
                    Instruction::LocalGet(default),
                    Instruction::End,
                ]);
                Ok(Some(Ty::Value(value_ty)))
            }
            "remove" => {
                let found = self.temp(ValType::I32);
                let idx = self.emit_map_seek(map, key, key_ty, code);
                let next = self.temp(ValType::I32);
                code.extend([
                    Instruction::LocalTee(found),
                    Instruction::If(BlockType::Empty),
                    // shift entries idx+1.. down by one
                    Instruction::Block(BlockType::Empty),
                    Instruction::Loop(BlockType::Empty),
                    Instruction::LocalGet(idx),
                    Instruction::I32Const(1),
                    Instruction::I32Add,
                    Instruction::LocalTee(next),
                    Instruction::LocalGet(map),
                    load(WasmFieldType::I32, MAP_LEN_OFFSET),
                    Instruction::I32GeU,
                    Instruction::BrIf(1),
                ]);
                Self::map_move(map, next, idx, code);
                code.extend([
                    Instruction::LocalGet(next),
                    Instruction::LocalSet(idx),
                    Instruction::Br(0),
                    Instruction::End,
                    Instruction::End,
                    Instruction::LocalGet(map),
                    Instruction::LocalGet(map),
                    load(WasmFieldType::I32, MAP_LEN_OFFSET),
                    Instruction::I32Const(1),
                    Instruction::I32Sub,
                    store(WasmFieldType::I32, MAP_LEN_OFFSET),
                    Instruction::End,
                    Instruction::LocalGet(found),
                ]);
                Ok(Some(Ty::Value(VTy::Scalar(Num::Bool))))
            }
            _ => {
                // insert
                let value = self.emit_map_value(&args[1], value_ty, code)?;
                let idx = self.emit_map_seek(map, key, key_ty, code);
                let Some(alloc) = self.ctx.alloc else {
                    return unsupported("allocation in a module without an allocator");
                };
                let cap = self.temp(ValType::I32);
                let fresh = self.temp(ValType::I32);
                let j = self.temp(ValType::I32);
                let prev = self.temp(ValType::I32);
                code.push(Instruction::If(BlockType::Empty));
                code.extend(Self::map_entry(map, idx));
                code.extend([
                    Instruction::LocalGet(value),
                    store(stored, MAP_VALUE_OFFSET),
                    Instruction::Else,
                    // full: copy the entries to an array twice the size
                    Instruction::LocalGet(map),
                    load(WasmFieldType::I32, MAP_LEN_OFFSET),
                    Instruction::LocalGet(map),
                    load(WasmFieldType::I32, MAP_CAP_OFFSET),
                    Instruction::I32Eq,
                    Instruction::If(BlockType::Empty),
                    // cap == 0 ? MAP_FIRST_CAP : cap * 2
                    Instruction::I32Const(MAP_FIRST_CAP),
                    Instruction::LocalGet(map),
                    load(WasmFieldType::I32, MAP_CAP_OFFSET),
                    Instruction::I32Const(1),
                    Instruction::I32Shl,
                    Instruction::LocalGet(map),
                    load(WasmFieldType::I32, MAP_CAP_OFFSET),
                    Instruction::I32Eqz,
                    Instruction::Select,
                    Instruction::LocalTee(cap),
                    Instruction::I32Const(MAP_ENTRY_SIZE as i32),
                    Instruction::I32Mul,
                    Instruction::I32Const(8),
                    Instruction::Call(alloc),
                    Instruction::LocalTee(fresh),
                    Instruction::I32Eqz,
                    Instruction::If(BlockType::Empty),
                    Instruction::Unreachable,
                    Instruction::End,
                    Instruction::I32Const(0),
                    Instruction::LocalSet(j),
                    Instruction::Block(BlockType::Empty),
                    Instruction::Loop(BlockType::Empty),
                    Instruction::LocalGet(j),
                    Instruction::LocalGet(map),
                    load(WasmFieldType::I32, MAP_LEN_OFFSET),
                    Instruction::I32GeU,
                    Instruction::BrIf(1),
                ]);
                for word in [0, 8] {
                    code.extend([
                        Instruction::LocalGet(fresh),
                        Instruction::LocalGet(j),
                        Instruction::I32Const(4),
                        Instruction::I32Shl,
                        Instruction::I32Add,
                    ]);
                    code.extend(Self::map_entry(map, j));
                    code.extend([
                        load(WasmFieldType::I64, word),
                        store(WasmFieldType::I64, word),
                    ]);
                }
                code.extend([
                    Instruction::LocalGet(j),
                    Instruction::I32Const(1),
                    Instruction::I32Add,
                    Instruction::LocalSet(j),
                    Instruction::Br(0),
                    Instruction::End,
                    Instruction::End,
                    Instruction::LocalGet(map),
                    Instruction::LocalGet(fresh),
                    store(WasmFieldType::I32, MAP_PTR_OFFSET),
                    Instruction::LocalGet(map),
                    Instruction::LocalGet(cap),
                    store(WasmFieldType::I32, MAP_CAP_OFFSET),
                    Instruction::End,
                    // shift entries idx.. up by one, from the end
                    Instruction::LocalGet(map),
                    load(WasmFieldType::I32, MAP_LEN_OFFSET),
                    Instruction::LocalSet(j),
                    Instruction::Block(BlockType::Empty),
                    Instruction::Loop(BlockType::Empty),
                    Instruction::LocalGet(j),
                    Instruction::LocalGet(idx),
                    Instruction::I32LeU,
                    Instruction::BrIf(1),
                    Instruction::LocalGet(j),
                    Instruction::I32Const(1),
                    Instruction::I32Sub,
                    Instruction::LocalSet(prev),
                ]);
                Self::map_move(map, prev, j, code);
                code.extend([
                    Instruction::LocalGet(prev),
                    Instruction::LocalSet(j),
                    Instruction::Br(0),
                    Instruction::End,
                    Instruction::End,
                ]);
                code.extend(Self::map_entry(map, idx));
                code.extend([Instruction::LocalGet(key), store(WasmFieldType::I64, 0)]);
                code.extend(Self::map_entry(map, idx));
                code.extend([
                    Instruction::LocalGet(value),
                    store(stored, MAP_VALUE_OFFSET),
                    Instruction::LocalGet(map),
                    Instruction::LocalGet(map),
                    load(WasmFieldType::I32, MAP_LEN_OFFSET),
                    Instruction::I32Const(1),
                    Instruction::I32Add,
                    store(WasmFieldType::I32, MAP_LEN_OFFSET),
                    Instruction::End,
                ]);
                Ok(Some(Ty::Unit))
            }
        }
    }

    /// `for k in m.keys()` and `for v in m.values()`, in key order; `None`
    /// if the loop is over something else.
    fn emit_map_loop(
        &mut self,
        sym: Symbol,
        for_expr: &crate::hir::HirForExpr,
        code: &mut Code,
    ) -> Result<Option<Ty>, WasmError> {
        let HirExpr::Call(call) = &for_expr.iter else {
            return Ok(None);
        };
        let HirExpr::Var(func) = call.func else {
            return Ok(None);
        };
        let name = self.name(func).to_string();
        let Some((base, method @ ("keys" | "values"))) = name.rsplit_once('.') else {
            return Ok(None);
        };
        let mut base_code = Code::new();
        let Some(id) = self.emit_map_base(base, &mut base_code)? else {
            return Ok(None);
        };
        if !call.args.is_empty() {
            return unsupported(format!("`{}` takes no arguments", method));
        }
        let (key_ty, value_ty) = self.ctx.maps[id];
        let (var_ty, offset) = if method == "keys" {
            (VTy::Scalar(key_ty), 0)
        } else {
            (value_ty, MAP_VALUE_OFFSET)
        };
        let elem = field_type(var_ty.val())?;
        let map = self.temp(ValType::I32);
        let data = self.temp(ValType::I32);
        let len = self.temp(ValType::I32);
        let idx = self.temp(ValType::I32);
        code.extend(base_code);
        code.extend([
            Instruction::LocalTee(map),
            load(WasmFieldType::I32, MAP_PTR_OFFSET),
            Instruction::LocalSet(data),
            Instruction::LocalGet(map),
            load(WasmFieldType::I32, MAP_LEN_OFFSET),
            Instruction::LocalSet(len),
            Instruction::I32Const(0),
            Instruction::LocalSet(idx),
        ]);
        self.scopes.push(HashMap::new());
        let head = LoopHead::Each {
            var: self.declare(sym, var_ty),
            elem,
            stride: MAP_ENTRY_SIZE,
            offset,
            data,
            len,
            idx,
        };
        let result = self.emit_loop(head, &for_expr.body, code);
        self.scopes.pop();
        result?;
        Ok(Some(Ty::Unit))
    }

    fn emit_list_call(
        &mut self,
        func: Symbol,
        name: &str,
        args: &[HirExpr],
        code: &mut Code,
    ) -> Result<Option<Ty>, WasmError> {
        // xs[i]
        if let (Ok((list, VTy::List(elem_ty))), [index]) = (self.lookup(func), args) {
            let elem = field_type(elem_ty.val())?;
            self.emit_int(index, "list index", code)?;
            let k = self.temp(ValType::I64);
            code.extend([
                Instruction::LocalSet(k),
                // trap unless k < len (unsigned, so negative k traps too)
                Instruction::LocalGet(k),
                Instruction::LocalGet(list),
                load(WasmFieldType::I32, LIST_LEN_OFFSET),
                Instruction::I64ExtendI32U,
                Instruction::I64GeU,
                Instruction::If(BlockType::Empty),
                Instruction::Unreachable,
                Instruction::End,
                // ptr + k * stride
                Instruction::LocalGet(list),
                load(WasmFieldType::I32, LIST_PTR_OFFSET),
                Instruction::LocalGet(k),
                Instruction::I32WrapI64,
                Instruction::I32Const(elem.size() as i32),
                Instruction::I32Mul,
                Instruction::I32Add,
                load(elem, 0),
            ]);
            return Ok(Some(Ty::Value(VTy::Scalar(elem_ty))));
        }
        // xs.len()
        if let (Some(base), []) = (name.strip_suffix(".len"), args) {
            if let Ok((list, VTy::List(_))) = self.lookup_name(base) {
                code.extend([
                    Instruction::LocalGet(list),
                    load(WasmFieldType::I32, LIST_LEN_OFFSET),
                    Instruction::I64ExtendI32U,
                ]);
                return Ok(Some(Ty::Value(VTy::Scalar(Num::I64))));
            }
        }
        Ok(None)
    }
}

/// Byte offset of the `k`th captured value in a closure environment.
fn env_offset(k: usize) -> u32 {
    8 * k as u32
}

/// Collect the variables `expr` reads that are not bound within it (in first
/// occurrence order, deduplicated). `bound` holds the symbols in scope.
///
/// Conservative for constructs the emitter rejects anyway: it may report a
/// name that is actually shadowed, which only causes an unneeded capture.
fn free_vars(expr: &HirExpr, bound: &mut Vec<Symbol>, out: &mut Vec<Symbol>) {
    let mut walk = |e: &HirExpr, bound: &mut Vec<Symbol>| free_vars(e, bound, out);
    match expr {
        HirExpr::Literal(_) => {}
        HirExpr::Var(sym) => {
            if !bound.contains(sym) && !out.contains(sym) {
                out.push(*sym);
            }
        }
        HirExpr::Binary(b) => {
            walk(&b.left, bound);
            walk(&b.right, bound);
        }
        HirExpr::Unary(u) => walk(&u.operand, bound),
        HirExpr::Cast(c) => walk(&c.expr, bound),
        HirExpr::Record(r) => r.fields.iter().for_each(|(_, v)| walk(v, bound)),
        HirExpr::Call(c) => {
            walk(&c.func, bound);
            c.args.iter().for_each(|a| walk(a, bound));
        }
        HirExpr::MethodCall(m) => {
            walk(&m.receiver, bound);
            m.args.iter().for_each(|a| walk(a, bound));
        }
        HirExpr::Field(f) => walk(&f.base, bound),
        HirExpr::Index(i) => {
            walk(&i.base, bound);
            walk(&i.index, bound);
        }
        HirExpr::Block(block) => {
            let mark = bound.len();
            for stmt in &block.stmts {
                match stmt {
                    HirStmt::Val(v) => {
                        walk(&v.init, bound);
                        pat_vars(&v.pat, bound);
                    }
                    HirStmt::Var(v) => {
                        walk(&v.init, bound);
                        pat_vars(&v.pat, bound);
                    }
                    HirStmt::Assign(a) => {
                        walk(&a.lhs, bound);
                        walk(&a.rhs, bound);
                    }
                    HirStmt::Expr(e) | HirStmt::Return(Some(e)) | HirStmt::Break(Some(e)) => {
                        walk(e, bound)
                    }
                    HirStmt::Return(None) | HirStmt::Break(None) | HirStmt::Continue => {}
                }
            }
            if let Some(e) = &block.expr {
                walk(e, bound);
            }
            bound.truncate(mark);
        }
        HirExpr::If(i) => {
            walk(&i.cond, bound);
            walk(&i.then_branch, bound);
            if let Some(e) = &i.else_branch {
                walk(e, bound);
            }
        }
        HirExpr::Match(m) => {
            walk(&m.scrutinee, bound);
            for arm in &m.arms {
                let mark = bound.len();
                pat_vars(&arm.pat, bound);
                if let Some(g) = &arm.guard {
                    walk(g, bound);
                }
                walk(&arm.body, bound);
                bound.truncate(mark);
            }
        }
        HirExpr::Lambda(l) => {
            let mark = bound.len();
            l.params.iter().for_each(|p| pat_vars(&p.pat, bound));
            walk(&l.body, bound);
            bound.truncate(mark);
        }
        HirExpr::Loop(l) => walk(&l.body, bound),
        HirExpr::While(w) => {
            walk(&w.cond, bound);
            walk(&w.body, bound);
        }
        HirExpr::For(f) => {
            walk(&f.iter, bound);
            let mark = bound.len();
            pat_vars(&f.pat, bound);
            walk(&f.body, bound);
            bound.truncate(mark);
        }
        HirExpr::Tuple(items) | HirExpr::List(items) => {
            items.iter().for_each(|e| walk(e, bound));
        }
    }
}

/// Push the variables bound by `pat`.
fn pat_vars(pat: &HirPat, bound: &mut Vec<Symbol>) {
    match pat {
        HirPat::Var(sym) => bound.push(*sym),
        HirPat::Constructor(c) => c.fields.iter().for_each(|p| pat_vars(p, bound)),
        HirPat::Tuple(ps) | HirPat::Or(ps) => ps.iter().for_each(|p| pat_vars(p, bound)),
        HirPat::Wildcard | HirPat::Literal(_) => {}
    }
}

/// Integer width conversion between a DOL value and the host ABI.
fn int_conversion(from: ValType, to: ValType) -> Option<Instruction<'static>> {
    match (from, to) {
        (ValType::I64, ValType::I32) => Some(Instruction::I32WrapI64),
        (ValType::I32, ValType::I64) => Some(Instruction::I64ExtendI32S),
        _ => None,
    }
}

/// Emit `if` around two branches, with the condition on the stack. It has a
/// value if every branch that completes has one of a common type; otherwise
/// branch values are discarded.
fn emit_if(then: (Ty, Code), otherwise: Option<(Ty, Code)>, code: &mut Code) -> Ty {
    let (then_ty, mut then_code) = then;
    let has_else = otherwise.is_some();
    let (else_ty, mut else_code) = otherwise.unwrap_or((Ty::Unit, Code::new()));
    let ty = match (then_ty, else_ty) {
        (Ty::Value(a), Ty::Value(b)) => a.join(b).map_or(Ty::Unit, Ty::Value),
        (Ty::Value(a), Ty::Never) | (Ty::Never, Ty::Value(a)) => Ty::Value(a),
        (Ty::Never, Ty::Never) => Ty::Never,
        _ => Ty::Unit,
    };
    if ty == Ty::Unit {
        if matches!(then_ty, Ty::Value(_)) {
            then_code.push(Instruction::Drop);
        }
        if matches!(else_ty, Ty::Value(_)) {
            else_code.push(Instruction::Drop);
        }
    }
    code.push(Instruction::If(match ty {
        Ty::Value(ty) => BlockType::Result(ty.val()),
        _ => BlockType::Empty,
    }));
    code.extend(then_code);
    if has_else {
        code.push(Instruction::Else);
        code.extend(else_code);
    }
    code.push(Instruction::End);
    if ty == Ty::Never {
        // Validation does not see that control cannot get here.
        code.push(Instruction::Unreachable);
    }
    ty
}

/// Emit a binary operator over two operands of type `ty`.
fn binary_op(op: HirBinaryOp, ty: Num, code: &mut Code) -> Result<Ty, WasmError> {
    use HirBinaryOp::*;
    use Instruction as I;
    let unsigned = ty.unsigned();
    let sign = |s: I<'static>, u: I<'static>| if unsigned { u } else { s };
    let (instruction, result) = match (op, ty.val()) {
        (Add, ValType::I64) => (I::I64Add, ty),
        (Sub, ValType::I64) => (I::I64Sub, ty),
        (Mul, ValType::I64) => (I::I64Mul, ty),
        (Div, ValType::I64) => (sign(I::I64DivS, I::I64DivU), ty),
        (Mod, ValType::I64) => (sign(I::I64RemS, I::I64RemU), ty),
        (Add, ValType::F64) => (I::F64Add, ty),
        (Sub, ValType::F64) => (I::F64Sub, ty),
        (Mul, ValType::F64) => (I::F64Mul, ty),
        (Div, ValType::F64) => (I::F64Div, ty),
        (Eq, ValType::I64) => (I::I64Eq, Num::Bool),
        (Ne, ValType::I64) => (I::I64Ne, Num::Bool),
        (Lt, ValType::I64) => (sign(I::I64LtS, I::I64LtU), Num::Bool),
        (Le, ValType::I64) => (sign(I::I64LeS, I::I64LeU), Num::Bool),
        (Gt, ValType::I64) => (sign(I::I64GtS, I::I64GtU), Num::Bool),
        (Ge, ValType::I64) => (sign(I::I64GeS, I::I64GeU), Num::Bool),
        (Eq, ValType::F64) => (I::F64Eq, Num::Bool),
        (Ne, ValType::F64) => (I::F64Ne, Num::Bool),
        (Lt, ValType::F64) => (I::F64Lt, Num::Bool),
        (Le, ValType::F64) => (I::F64Le, Num::Bool),
        (Gt, ValType::F64) => (I::F64Gt, Num::Bool),
        (Ge, ValType::F64) => (I::F64Ge, Num::Bool),
        (Eq, ValType::I32) => (I::I32Eq, ty),
        (Ne, ValType::I32) => (I::I32Ne, ty),
        // Rust's `&`: bitwise on integers, non-short-circuit on booleans
        // (an `i32` 0/1, so `i32.and`). `&&` is logical and on booleans only.
        (BitAnd, ValType::I64) => (I::I64And, ty),
        (BitAnd, ValType::I32) if ty == Num::Bool => (I::I32And, ty),
        (Or, ValType::I64) => (I::I64Or, ty),
        _ => return unsupported(format!("operator {:?} on {:?}", op, ty)),
    };
    code.push(instruction);
    if result == ty {
        // A sized integer wraps at its width.
        ty.wrap(code);
    }
    Ok(Ty::Value(VTy::Scalar(result)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lower::LoweringContext;

    fn lower(source: &str) -> (HirFunctionDecl, LoweringContext) {
        let file = crate::parse_dol_file(source).expect("parse");
        let mut ctx = LoweringContext::new();
        let crate::ast::Declaration::Function(func) = &file.declarations[0] else {
            panic!("expected a function");
        };
        (ctx.lower_function_decl(func), ctx)
    }

    fn emit_with(source: &str, module: &mut ModuleCtx) -> Result<Function, WasmError> {
        let (func, ctx) = lower(source);
        module.emit_function(&func, &ctx.symbols, &ModuleEnv::default())
    }

    fn emit(source: &str) -> Result<Function, WasmError> {
        emit_with(source, &mut ModuleCtx::default())
    }

    #[test]
    fn emits_loop_function() {
        let source = "fun f(n: i64) -> i64 {\n let i: i64 = 0\n while i < n {\n i = i + 1\n }\n return i\n}\n";
        assert!(emit(source).is_ok());
    }

    #[test]
    fn rejects_unknown_call_and_string() {
        assert!(emit("fun f() -> i64 {\n return g()\n}\n").is_err());
        assert!(emit("fun f() -> string {\n return \"s\"\n}\n").is_err());
    }

    #[test]
    fn rejects_const_defined_through_itself() {
        let (func, mut ctx) = lower("fun f() -> i64 {\n return A\n}\n");
        let value = HirExpr::Var(ctx.intern("A"));
        let mut env = ModuleEnv::default();
        env.consts.insert("A".into(), Const { value, ty: None });
        let err = ModuleCtx::default()
            .emit_function(&func, &ctx.symbols, &env)
            .expect_err("cycle");
        assert!(err.message.contains("itself"), "{}", err.message);
    }

    #[test]
    fn warns_on_mixed_signedness() {
        let mut module = ModuleCtx::default();
        emit_with(
            "fun f(a: i64, b: u64) -> bool {\n return a < b\n}\n",
            &mut module,
        )
        .unwrap();
        assert_eq!(module.warnings.len(), 1, "{:?}", module.warnings);
        emit_with("fun g(b: u64) -> bool {\n return 1 < b\n}\n", &mut module).unwrap();
        assert_eq!(module.warnings.len(), 1, "{:?}", module.warnings);
    }

    #[test]
    fn rejects_break_outside_loop() {
        assert!(emit("fun f() {\n break\n}\n").is_err());
    }

    #[test]
    fn allocates_detects_collection_literals() {
        let (with, _) = lower("fun f() -> i64 {\n let t = (1, 2)\n return 0\n}\n");
        let (without, _) = lower("fun f(x: i64) -> i64 {\n return x\n}\n");
        assert!(allocates(&with));
        assert!(!allocates(&without));
    }

    #[test]
    fn collection_literal_needs_an_allocator() {
        let err = emit("fun f() -> i64 {\n let xs = [1]\n return 0\n}\n")
            .expect_err("no allocator index was given");
        assert!(err.message.contains("allocator"), "{}", err.message);
    }

    #[test]
    fn tuple_layout_is_gene_style() {
        let mut module = ModuleCtx::default();
        // (bool, f64, bool): i32 @0, f64 @8, i32 @16, padded to 24
        let shape = [Num::Bool, Num::F64, Num::Bool];
        let id = module.tuple_layout(&shape).unwrap();
        let layout = &module.tuples[id].1;
        let offsets: Vec<u32> = layout.fields.iter().map(|f| f.offset).collect();
        assert_eq!(offsets, vec![0, 8, 16]);
        assert_eq!((layout.total_size, layout.alignment), (24, 8));
        // same shape reuses the layout
        assert_eq!(module.tuple_layout(&shape).unwrap(), id);
    }

    #[test]
    fn allocates_detects_capturing_lambdas() {
        let (capturing, _) =
            lower("fun f(x: i64) -> i64 {\n let g = |y: i64| y + x\n return g(1)\n}\n");
        let (closed, _) =
            lower("fun f(x: i64) -> i64 {\n let g = |y: i64| y + 1\n return g(x)\n}\n");
        assert!(allocates(&capturing));
        assert!(!allocates(&closed));
    }

    #[test]
    fn lifts_non_capturing_lambda() {
        let mut module = ModuleCtx::default();
        let source = "fun f(x: i64) -> i64 {\n let g = |y: i64| y + 1\n return g(x)\n}\n";
        assert!(emit_with(source, &mut module).is_ok());
        assert_eq!(
            module.closure_types(),
            vec![(vec![ValType::I32, ValType::I64], vec![ValType::I64])]
        );
        assert_eq!(module.into_lifted().len(), 1);
    }

    /// Negative oracle: a capturing closure without an allocator is rejected
    /// and leaves no half-lifted lambda behind.
    #[test]
    fn capture_without_allocator_rolls_back() {
        let mut module = ModuleCtx::default();
        let source = "fun f(x: i64) -> i64 {\n let g = |y: i64| y + x\n return g(1)\n}\n";
        let err = emit_with(source, &mut module).expect_err("no allocator");
        assert!(err.message.contains("allocator"), "{}", err.message);
        assert!(module.into_lifted().is_empty());

        let mut module = ModuleCtx::new(0, Some(0));
        assert!(emit_with(source, &mut module).is_ok());
        assert_eq!(module.into_lifted().len(), 1);
    }

    /// Negative oracle: captured variables are immutable after capture.
    #[test]
    fn rejects_assignment_to_captured_variable() {
        let after = "fun f(x: i64) -> i64 {\n let g = |y: i64| y + x\n x = 2\n return g(1)\n}\n";
        let err = emit_with(after, &mut ModuleCtx::new(0, Some(0))).expect_err("assign");
        assert!(err.message.contains("captured"), "{}", err.message);
    }

    #[test]
    fn rejects_untyped_lambda_parameter_and_non_function_call() {
        assert!(emit("fun f() -> i64 {\n let g = |y| y\n return g(1)\n}\n").is_err());
        assert!(emit("fun f(x: i64) -> i64 {\n return x(1)\n}\n").is_err());
    }
}
