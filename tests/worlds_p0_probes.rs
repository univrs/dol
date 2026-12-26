//! RFC 0.2.2 Phase 0 probes (§24) against DOL 0.8.3's direct WASM backend.
//!
//! Each test pins one observed fact about the compiler or allocator. Tests
//! named `*_bug` assert the current, wrong behavior so that a fix flips them
//! red and forces the report in `worlds/conformance/p0/report.toml` to be
//! updated. Item numbers refer to the §24 checklist.
//!
//! Run with `cargo test --features wasm --test worlds_p0_probes`.

#![cfg(feature = "wasm")]

use metadol::parse_dol_file;
use metadol::wasm::alloc::BumpAllocator;
use metadol::wasm::WasmCompiler;
use wasmtime::{
    Caller, Config, Engine, Extern, ExternType, Instance, Linker, Memory, Module, Store, Val,
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Which emitter the caller asks `compile_file` to try first.
#[derive(Clone, Copy, Debug)]
enum Path {
    /// Default: HIR emitter with per-function AST fallback.
    Hir,
    /// `with_hir_emitter(false)`: AST emitter only.
    Ast,
}

struct Compiled {
    wasm: Vec<u8>,
    /// Functions the HIR emitter actually emitted.
    hir_routed: Vec<String>,
}

fn compile(src: &str, path: Path) -> Result<Compiled, String> {
    let file = parse_dol_file(src).map_err(|e| format!("parse: {e:?}"))?;
    let mut compiler = WasmCompiler::new().with_hir_emitter(matches!(path, Path::Hir));
    let wasm = compiler.compile_file(&file).map_err(|e| e.to_string())?;
    Ok(Compiled {
        wasm,
        hir_routed: compiler.hir_routed_functions().to_vec(),
    })
}

/// Compile and require a module that validates.
fn build(src: &str, path: Path) -> Compiled {
    let c = compile(src, path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    if let Err(e) = Module::new(&Engine::default(), &c.wasm) {
        panic!("{path:?}: emitted module does not validate: {e:#}");
    }
    c
}

/// Compile a source the emitters lower to invalid WASM, and return the
/// validation error. At P0 `compile_file` returned `Ok` with the invalid
/// bytes (B7). Since RFC 0004 D2 (5) it validates its output, so this is
/// always a compile error from validation. Panics on `Ok` or on any other
/// error.
fn invalid_module(src: &str, path: Path) -> String {
    match compile(src, path) {
        Ok(c) => panic!(
            "{path:?}: expected a validation error, got Ok (module valid: {})",
            Module::new(&Engine::default(), &c.wasm).is_ok()
        ),
        Err(e) => {
            assert!(e.contains("failed validation"), "{path:?}: {e}");
            e
        }
    }
}

fn compile_err(src: &str, path: Path) -> String {
    match compile(src, path) {
        Ok(_) => panic!("{path:?}: expected a compile error"),
        Err(e) => e,
    }
}

/// Instantiate with no imports.
fn instantiate(wasm: &[u8]) -> (Store<()>, Instance) {
    let engine = Engine::default();
    let module = Module::new(&engine, wasm).expect("valid module");
    let mut store = Store::new(&engine, ());
    let instance = Instance::new(&mut store, &module, &[]).expect("instantiate");
    (store, instance)
}

fn call(store: &mut Store<()>, inst: &Instance, name: &str, args: &[Val]) -> Result<Val, String> {
    let f = inst
        .get_func(&mut *store, name)
        .unwrap_or_else(|| panic!("no export `{name}`"));
    let mut out = [Val::I64(0)];
    let n = f.ty(&*store).results().len();
    f.call(&mut *store, args, &mut out[..n])
        .map_err(|e| format!("{e:#}"))?;
    Ok(out[0].clone())
}

fn call_i64(store: &mut Store<()>, inst: &Instance, name: &str, args: &[i64]) -> i64 {
    let args: Vec<Val> = args.iter().map(|&a| Val::I64(a)).collect();
    call(store, inst, name, &args).unwrap().unwrap_i64()
}

fn call_f64(store: &mut Store<()>, inst: &Instance, name: &str, args: &[f64]) -> f64 {
    let args: Vec<Val> = args.iter().map(|&a| Val::F64(a.to_bits())).collect();
    call(store, inst, name, &args).unwrap().unwrap_f64()
}

fn export_types(wasm: &[u8], name: &str) -> (Vec<String>, Vec<String>) {
    let module = Module::new(&Engine::default(), wasm).expect("valid module");
    let ty = module.get_export(name).expect("export");
    let ExternType::Func(f) = ty else {
        panic!("`{name}` is not a function")
    };
    (
        f.params().map(|t| t.to_string()).collect(),
        f.results().map(|t| t.to_string()).collect(),
    )
}

fn memory(store: &mut Store<()>, inst: &Instance) -> Memory {
    inst.get_memory(&mut *store, "memory")
        .expect("memory export")
}

/// Calls `name` until it traps; returns how many calls succeeded.
fn calls_until_trap(store: &mut Store<()>, inst: &Instance, name: &str, limit: usize) -> usize {
    for n in 0..limit {
        if call(store, inst, name, &[]).is_err() {
            return n;
        }
    }
    panic!("`{name}` never trapped in {limit} calls");
}

/// Static data starts at 0, the heap at 1024, and ends at 65536 (one page).
const HEAP_BASE: usize = 1024;
const HEAP_END: usize = 65536;

// ---------------------------------------------------------------------------
// Item 1: pinned version
// ---------------------------------------------------------------------------

/// The report was written against 0.8.3. Re-checked for 0.9.0, whose
/// breaking changes are in the source language: every other probe here
/// still passes unchanged. Look again at the next minor version.
#[test]
fn p0_01_crate_is_dol_0_9() {
    assert_eq!(env!("CARGO_PKG_NAME"), "dol");
    assert_eq!(env!("CARGO_PKG_VERSION_MAJOR"), "0");
    assert_eq!(env!("CARGO_PKG_VERSION_MINOR"), "9");
}

// ---------------------------------------------------------------------------
// Item 3: f32/f64 emission and arithmetic on HIR and AST
// ---------------------------------------------------------------------------

const F64_OPS: &str = r#"
fun lit() -> f64 { return 1.5 * 2.0 }
fun add(a: f64, b: f64) -> f64 { return a + b }
fun sub(a: f64, b: f64) -> f64 { return a - b }
fun mul(a: f64, b: f64) -> f64 { return a * b }
fun div(a: f64, b: f64) -> f64 { return a / b }
fun lt(a: f64, b: f64) -> bool { return a < b }
fun le(a: f64, b: f64) -> bool { return a <= b }
fun gt(a: f64, b: f64) -> bool { return a > b }
fun ge(a: f64, b: f64) -> bool { return a >= b }
fun eq(a: f64, b: f64) -> bool { return a == b }
fun ne(a: f64, b: f64) -> bool { return a != b }
"#;

fn check_f64_ops(path: Path) -> Vec<String> {
    let c = build(F64_OPS, path);
    let (mut s, i) = instantiate(&c.wasm);
    assert_eq!(call_f64(&mut s, &i, "lit", &[]), 3.0);
    // Bit-exact IEEE results, including the classic 0.1 + 0.2.
    assert_eq!(
        call_f64(&mut s, &i, "add", &[0.1, 0.2]).to_bits(),
        (0.1f64 + 0.2).to_bits()
    );
    assert_eq!(call_f64(&mut s, &i, "sub", &[1.0, 3.5]), -2.5);
    assert_eq!(call_f64(&mut s, &i, "mul", &[1e308, 10.0]), f64::INFINITY);
    assert_eq!(call_f64(&mut s, &i, "div", &[1.0, 3.0]), 1.0 / 3.0);
    assert!(call_f64(&mut s, &i, "div", &[0.0, 0.0]).is_nan());
    let cmp = |s: &mut Store<()>, name: &str, a: f64, b: f64| {
        call(s, &i, name, &[Val::F64(a.to_bits()), Val::F64(b.to_bits())])
            .unwrap()
            .unwrap_i32()
    };
    assert_eq!(cmp(&mut s, "lt", 1.0, 2.0), 1);
    assert_eq!(cmp(&mut s, "le", 2.0, 2.0), 1);
    assert_eq!(cmp(&mut s, "gt", 1.0, 2.0), 0);
    assert_eq!(cmp(&mut s, "ge", 2.0, 2.0), 1);
    assert_eq!(cmp(&mut s, "eq", f64::NAN, f64::NAN), 0);
    assert_eq!(cmp(&mut s, "ne", f64::NAN, f64::NAN), 1);
    c.hir_routed
}

#[test]
fn p0_03_f64_literals_arith_and_comparisons_run_on_hir() {
    let routed = check_f64_ops(Path::Hir);
    assert_eq!(
        routed,
        ["lit", "add", "sub", "mul", "div", "lt", "le", "gt", "ge", "eq", "ne"]
    );
}

#[test]
fn p0_03_f64_literals_arith_and_comparisons_run_on_ast() {
    assert!(check_f64_ops(Path::Ast).is_empty());
}

/// f32 is not a WASM f32 in signatures: both emitters widen it to f64.
#[test]
fn p0_03_f32_signature_is_widened_to_f64_on_hir() {
    let c = build("fun f(a: f32, b: f32) -> f32 { return a + b }", Path::Hir);
    assert_eq!(c.hir_routed, ["f"]);
    assert_eq!(
        export_types(&c.wasm, "f"),
        (vec!["f64".into(), "f64".into()], vec!["f64".into()])
    );
}

/// Compiler bug: the AST emitter widens the f32 signature to f64 but emits
/// `f32.add`, so the module does not validate (since B7 was fixed,
/// `compile_file` reports that as an error).
#[test]
fn p0_03_f32_arith_on_ast_emits_invalid_module_bug() {
    let err = invalid_module("fun f(a: f32, b: f32) -> f32 { return a + b }", Path::Ast);
    assert!(err.contains("expected f32, found f64"), "{err}");
}

/// Compiler bug: an f32 gene field is stored as f32 (4 bytes) but a method
/// returning it is typed f64, on both paths (methods always use the AST).
#[test]
fn p0_03_f32_gene_field_read_emits_invalid_module_bug() {
    let src = "gen V { x: f32\n fun gx() -> f32 { return x } }\n";
    for path in [Path::Hir, Path::Ast] {
        let err = invalid_module(src, path);
        assert!(err.contains("expected f64, found f32"), "{path:?}: {err}");
    }
}

/// `as` casts between `i64`, `u64`, `f64` and `bool` run on the HIR emitter
/// (roadmap L1); the AST emitter still rejects every cast. Casts to sized
/// types wait for sized integers, so they are errors on both paths.
#[test]
fn p0_03_as_casts_run_on_hir_only() {
    let to_f = "fun f(a: i64) -> f64 { return a as f64 }";
    let c = build(to_f, Path::Hir);
    assert_eq!(c.hir_routed, ["f"]);
    let (mut s, i) = instantiate(&c.wasm);
    let args = [Val::I64(-3)];
    assert_eq!(call(&mut s, &i, "f", &args).unwrap().unwrap_f64(), -3.0);

    let to_i = "fun f(a: f64) -> i64 { return a as i64 }";
    let c = build(to_i, Path::Hir);
    let (mut s, i) = instantiate(&c.wasm);
    assert_eq!(call_i64_from_f64(&mut s, &i, -2.9), -2);

    for src in [to_f, to_i] {
        let err = compile_err(src, Path::Ast);
        assert!(err.contains("Type casts not yet supported"), "{err}");
    }
    // Since L1b a cast to `i32` keeps the low 32 bits (HIR only).
    let to_i32 = "fun f(a: i64) -> i32 { return a as i32 }";
    let c = build(to_i32, Path::Hir);
    let (mut s, i) = instantiate(&c.wasm);
    let r = call(&mut s, &i, "f", &[Val::I64((1 << 32) + 5)]);
    assert_eq!(r.unwrap().unwrap_i32(), ((1i64 << 32) + 5) as i32);
    let err = compile_err(to_i32, Path::Ast);
    assert!(err.contains("only the HIR emitter"), "{err}");
}

fn call_i64_from_f64(store: &mut Store<()>, inst: &Instance, a: f64) -> i64 {
    let args = [Val::F64(a.to_bits())];
    call(store, inst, "f", &args).unwrap().unwrap_i64()
}

/// Float negation and untyped float locals: HIR is fine, the AST emitter
/// produces invalid WASM (documented limitation in src/wasm/mod.rs).
#[test]
fn p0_03_float_neg_and_float_local_only_valid_on_hir() {
    for (src, want) in [
        ("fun f(a: f64) -> f64 { return -a }", 1.5),
        ("fun f(a: f64) -> f64 { let b = a * 2.0\n return b }", -3.0),
    ] {
        let c = build(src, Path::Hir);
        assert_eq!(c.hir_routed, ["f"]);
        let (mut s, i) = instantiate(&c.wasm);
        assert_eq!(call_f64(&mut s, &i, "f", &[-1.5]), want);
        let err = invalid_module(src, Path::Ast);
        assert!(err.contains("expected i64, found f64"), "{err}");
    }
}

/// An `if`/`else` whose branches both `return` as the last statement of a
/// value-returning function (B6). Fixed on the HIR path; the AST path still
/// emits a module that does not validate.
#[test]
fn p0_03_if_else_both_return_only_valid_on_hir() {
    let float = "fun f(a: f64) -> f64 { if a > 0.0 { return a } else { return 0.0 - a } }";
    let int = "fun f(a: i64) -> i64 { if a > 0 { return a } else { return 0 - a } }";
    for src in [float, int] {
        let err = invalid_module(src, Path::Ast);
        assert!(err.contains("nothing on stack"), "{err}");
    }
    let (mut s, i) = instantiate(&build(float, Path::Hir).wasm);
    assert_eq!(call_f64(&mut s, &i, "f", &[-1.5]), 1.5);
    let (mut s, i) = instantiate(&build(int, Path::Hir).wasm);
    assert_eq!(call_i64(&mut s, &i, "f", &[-3]), 3);
}

// ---------------------------------------------------------------------------
// Item 4: which emitter each function uses
// ---------------------------------------------------------------------------

/// A Track B-shaped module (§19.2 example). `hir_routed_functions()` reports
/// which functions the HIR emitted; everything else fell back to the AST.
/// `ast_fallbacks()` gives the reasons.
#[test]
fn p0_04_emitter_path_per_function() {
    let src = r#"
gen Transform {
    x: i64
    vx: i64

    fun integrate(dt: i64) -> i64 {
        return x + vx * dt
    }
}

sex var TICK: i64 = 0

sex fun host_log(level: i64, msg: string) -> i64

fun sort_entities(n: i64) -> i64 {
    var i = 0
    var acc = 0
    while i < n {
        acc = acc + i
        i = i + 1
    }
    return acc
}

fun sum_list() -> i64 {
    var s = 0
    for v in [1, 2, 3] {
        s = s + v
    }
    return s
}

fun classify(a: i64) -> i64 {
    match a {
        0 => 1,
        _ => 2
    }
}

fun sum_range(n: i64) -> i64 {
    var s = 0
    for i in 0..n {
        s = s + i
    }
    return s
}

fun read_field(t: Transform) -> i64 {
    return t.x
}

sex fun kernel_tick() -> i64 {
    TICK = TICK + 1
    return TICK
}

sex fun build_render_packet() -> i64 {
    return host_log(1, "frame")
}

fun damp(v: f64) -> f64 {
    return v * 0.5
}
"#;
    // At P0 `read_field`'s gene-typed parameter made the whole module fail
    // to compile. Since roadmap L1 a record parameter is an i32 pointer and
    // the HIR emitter reads its field.
    let c = build(src, Path::Hir);
    assert!(
        c.hir_routed.iter().any(|f| f == "read_field"),
        "{:?}",
        c.hir_routed
    );

    let src = src.replace(
        "fun read_field(t: Transform) -> i64 {\n    return t.x\n}\n",
        "",
    );
    let c = build(&src, Path::Hir);
    // Expected (function -> emitter, observed reason from hir_emit.rs):
    //   Transform.integrate  AST  gene method (never offered to HIR)
    //   sort_entities        HIR  supported free function
    //   sum_list             HIR  for-in-list (allocates)
    //   classify             HIR  match expression
    //   sum_range            HIR  range `for`
    //   kernel_tick          HIR  reference to global
    //   build_render_packet  HIR  string literal / host import call
    //   damp                 HIR  f64 arithmetic
    assert_eq!(
        c.hir_routed,
        [
            "sort_entities",
            "sum_list",
            "classify",
            "sum_range",
            "kernel_tick",
            "build_render_packet",
            "damp"
        ]
    );

    let (mut s, i) = {
        let engine = Engine::default();
        let module = Module::new(&engine, &c.wasm).unwrap();
        let mut linker = Linker::new(&engine);
        linker
            .func_wrap("vudo", "host_log", |_: i32, _: i32, _: i32| -> i32 { 0 })
            .unwrap();
        let mut store = Store::new(&engine, ());
        let inst = linker.instantiate(&mut store, &module).unwrap();
        (store, inst)
    };
    assert_eq!(call_i64(&mut s, &i, "sort_entities", &[5]), 10);
    assert_eq!(call_i64(&mut s, &i, "sum_list", &[]), 6);
    assert_eq!(call_i64(&mut s, &i, "classify", &[0]), 1);
    assert_eq!(call_i64(&mut s, &i, "sum_range", &[5]), 10);
    assert_eq!(call_i64(&mut s, &i, "kernel_tick", &[]), 1);
    assert_eq!(call_i64(&mut s, &i, "build_render_packet", &[]), 0);
    assert_eq!(call_f64(&mut s, &i, "damp", &[3.0]), 1.5);
}

// ---------------------------------------------------------------------------
// Item 5: lists, tuples, closures, gene construction, host imports
// ---------------------------------------------------------------------------

const LIST_FN: &str = "fun f() -> i64 { let xs = [1, 2, 3]\n return xs.len() + xs[2] }";
const TUPLE_FN: &str = "fun f() -> i64 { let t = (1, 2.5, true)\n return t.0 }";
const CLOSURE_FN: &str =
    "fun f() -> i64 { let k = 40\n let g = |x: i64| -> i64 { x + k }\n return g(2) }";
const LAMBDA_FN: &str = "fun f() -> i64 { let g = |x: i64| -> i64 { x + 1 }\n return g(41) }";

#[test]
fn p0_05_collections_and_closures_run_only_on_hir() {
    for (src, want) in [
        (LIST_FN, 6),
        (TUPLE_FN, 1),
        (CLOSURE_FN, 42),
        (LAMBDA_FN, 42),
    ] {
        let c = build(src, Path::Hir);
        assert_eq!(c.hir_routed, ["f"], "{src}");
        let (mut s, i) = instantiate(&c.wasm);
        assert_eq!(call_i64(&mut s, &i, "f", &[]), want, "{src}");
        let err = compile_err(src, Path::Ast);
        assert!(err.contains("not yet supported"), "{err}");
    }
}

/// Implicit allocation: every call to a list/tuple/capturing-closure function
/// bump-allocates and never frees. Calls succeed until the 64 KiB heap is
/// exhausted, then trap (`unreachable`, the HIR null check). This is the
/// M5 hazard of §6.3: per-tick use of these constructs exhausts the heap.
#[test]
fn p0_05_hir_allocations_are_per_call_and_never_freed() {
    let heap = HEAP_END - HEAP_BASE;
    // (source, bytes allocated per call)
    // list: 8-byte header + 3 * 8-byte elements = 32
    // tuple (i64, f64, bool): 8 + 8 + 4 -> 24 after padding to align 8
    // capturing closure: one 8-byte environment slot per captured value
    for (src, per_call) in [(LIST_FN, 32), (TUPLE_FN, 24), (CLOSURE_FN, 8)] {
        let c = build(src, Path::Hir);
        let (mut s, i) = instantiate(&c.wasm);
        let n = calls_until_trap(&mut s, &i, "f", 100_000);
        assert_eq!(n, heap / per_call, "{src}");
        let err = call(&mut s, &i, "f", &[]).unwrap_err();
        assert!(err.contains("unreachable"), "{err}");
        // memory.grow is never emitted: still one page after exhaustion
        assert_eq!(memory(&mut s, &i).size(&s), 1);
    }
    // A non-capturing lambda does not allocate and needs no memory.
    let c = build(LAMBDA_FN, Path::Hir);
    let (mut s, i) = instantiate(&c.wasm);
    assert!(i.get_memory(&mut s, "memory").is_none());
    for _ in 0..10_000 {
        assert_eq!(call_i64(&mut s, &i, "f", &[]), 42);
    }
}

/// Gene struct literals compile on the HIR path and are values (ADR-021):
/// on the record stack, not the heap.
#[test]
fn p0_05_gene_struct_literal_runs_on_hir_and_is_a_value() {
    let src = "gen Point { x: i64\n y: i64 }\n\
               fun f() -> i64 { let p = Point { x: 1, y: 2 }\n return p.x + p.y }";
    let c = build(src, Path::Hir);
    assert_eq!(
        c.hir_routed,
        ["f"],
        "records take the HIR path (roadmap L1)"
    );
    let (mut s, i) = instantiate(&c.wasm);
    assert_eq!(call_i64(&mut s, &i, "f", &[]), 3);
    // Exported constructor: consecutive gene pointers are 16 bytes apart.
    let p1 = call(&mut s, &i, "new_Point", &[Val::I64(1), Val::I64(2)])
        .unwrap()
        .unwrap_i32();
    let p2 = call(&mut s, &i, "new_Point", &[Val::I64(3), Val::I64(4)])
        .unwrap()
        .unwrap_i32();
    // The record stack follows the 16-byte reserved start; the heap after
    // it. f()'s Point did not touch the heap.
    let heap_base = 16 + metadol::wasm::RECORD_STACK_BYTES as usize;
    assert_eq!(p1 as usize, heap_base, "f() allocated nothing on the heap");
    assert_eq!(p2 - p1, 16);
}

/// A host import call and a list in one function (P0: did not compile).
#[test]
fn p0_05_host_import_plus_list_in_one_function() {
    let src = "sex fun host_time_now() -> i64\n\
               sex fun f() -> i64 { let xs = [1, 2]\n return xs.len() + host_time_now() }";
    assert_eq!(build(src, Path::Hir).hir_routed, ["f"]);
}

// ---------------------------------------------------------------------------
// Item 6: allocator exhaustion and 32-bit overflow
// ---------------------------------------------------------------------------

/// A module containing only the compiler's bump allocator, with `alloc` and
/// the HEAP_BASE global exported, built from the public `BumpAllocator` API.
fn allocator_module(heap_start: u32, heap_end: u32, pages: u32) -> Vec<u8> {
    use wasm_encoder::{
        CodeSection, ExportKind, ExportSection, FunctionSection, Module as WModule, TypeSection,
    };
    let mut m = WModule::new();
    let mut types = TypeSection::new();
    let (params, results) = BumpAllocator::alloc_type_signature();
    types.function(params, results);
    m.section(&types);
    let mut funcs = FunctionSection::new();
    funcs.function(0);
    m.section(&funcs);
    BumpAllocator::emit_memory_section(&mut m, pages);
    BumpAllocator::emit_globals_with_end(&mut m, heap_start, heap_end);
    let mut exports = ExportSection::new();
    exports.export("alloc", ExportKind::Func, 0);
    exports.export("heap_base", ExportKind::Global, 0);
    exports.export("memory", ExportKind::Memory, 0);
    m.section(&exports);
    let mut code = CodeSection::new();
    code.function(&BumpAllocator::build_alloc_function());
    m.section(&code);
    m.finish()
}

struct Alloc {
    store: Store<()>,
    inst: Instance,
}

impl Alloc {
    fn new(heap_start: u32, heap_end: u32, pages: u32) -> Self {
        let (store, inst) = instantiate(&allocator_module(heap_start, heap_end, pages));
        Self { store, inst }
    }

    fn alloc(&mut self, size: u32, align: u32) -> u32 {
        let args = [Val::I32(size as i32), Val::I32(align as i32)];
        call(&mut self.store, &self.inst, "alloc", &args)
            .unwrap()
            .unwrap_i32() as u32
    }

    fn heap_base(&mut self) -> u32 {
        let Some(Extern::Global(g)) = self.inst.get_export(&mut self.store, "heap_base") else {
            panic!("no heap_base")
        };
        g.get(&mut self.store).unwrap_i32() as u32
    }
}

#[test]
fn p0_06_alloc_exact_limit_then_null() {
    let mut a = Alloc::new(1024, 65536, 1);
    assert_eq!(a.alloc(65536 - 1024, 1), 1024);
    assert_eq!(a.heap_base(), 65536);
    assert_eq!(a.alloc(1, 1), 0, "one byte past HEAP_END returns null");
    assert_eq!(a.heap_base(), 65536, "failed alloc leaves the cursor alone");
}

#[test]
fn p0_06_alloc_beyond_limit_returns_null() {
    let mut a = Alloc::new(1024, 65536, 1);
    assert_eq!(a.alloc(65536 - 1024 + 1, 1), 0);
    assert_eq!(a.heap_base(), 1024);
    assert_eq!(a.alloc(8, 8), 1024);
}

/// Fixed (B2): a request whose end would wrap 2^32 returns 0 and leaves
/// HEAP_BASE alone, so the next allocation follows the live one instead of
/// aliasing it.
#[test]
fn p0_06_alloc_size_overflow_returns_null_and_keeps_heap_base() {
    let mut a = Alloc::new(1024, 65536, 1);
    let first = a.alloc(64, 8);
    assert_eq!(first, 1024);
    let huge = a.alloc(u32::MAX - 63, 8); // 1088 + (2^32 - 64) would wrap to 1024
    assert_eq!(huge, 0, "overflowing request is rejected");
    assert_eq!(a.heap_base(), 1088, "HEAP_BASE unchanged on failure");
    assert_eq!(
        a.alloc(8, 8),
        first + 64,
        "no aliasing of the first allocation"
    );
}

/// Fixed (B2): the align-up is guarded too. With the cursor near 2^32,
/// `ptr + align - 1` would wrap; the allocator returns 0 and the cursor stays.
#[test]
fn p0_06_alloc_alignment_overflow_returns_null() {
    let mut a = Alloc::new(u32::MAX - 2, u32::MAX, 1);
    assert_eq!(a.alloc(16, 8), 0);
    assert_eq!(a.heap_base(), u32::MAX - 2, "cursor unchanged");
}

/// HEAP_END and memory size are independent: `emit_globals_with_end` with a
/// larger end than the declared pages hands out pointers past the end of
/// linear memory (§6.6: changing HEAP_END alone is not enough).
#[test]
fn p0_07_heap_end_is_not_tied_to_memory_pages() {
    let mut a = Alloc::new(1024, 4 * 65536, 1);
    let p = a.alloc(70_000, 8);
    assert_eq!(p, 1024);
    let mem_len = {
        let m = a.inst.get_memory(&mut a.store, "memory").unwrap();
        m.data_size(&a.store)
    };
    assert!(p as usize + 70_000 > mem_len, "allocation exceeds memory");
}

/// Fixed (B1): gene constructors (and struct literals) check the allocator
/// result. When the heap is exhausted, `new_Point` traps (`unreachable`)
/// instead of writing its fields at address 0, so static string data
/// survives (§6.5 item 2: the caller MUST NOT dereference a null pointer).
#[test]
fn p0_06_gene_constructor_traps_on_null() {
    let src = "gen Point { x: i64\n y: i64 }\n\
               sex fun host_log(level: i64, msg: string) -> i64\n\
               sex fun hello() -> i64 { return host_log(1, \"static string data\") }";
    let c = build(src, Path::Hir);
    let engine = Engine::default();
    let module = Module::new(&engine, &c.wasm).unwrap();
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap("vudo", "host_log", |_: i32, _: i32, _: i32| -> i32 { 0 })
        .unwrap();
    let mut s = Store::new(&engine, ());
    let i = linker.instantiate(&mut s, &module).unwrap();
    let mem = memory(&mut s, &i);
    // String pool at address 0: 4-byte length prefix, then the bytes.
    assert_eq!(&mem.data(&s)[4..22], b"static string data");

    let before = mem.data(&s)[0..64].to_vec();
    let mut ok = 0;
    let err = loop {
        match call(&mut s, &i, "new_Point", &[Val::I64(-1), Val::I64(-1)]) {
            Ok(p) => {
                assert_ne!(p.unwrap_i32(), 0, "constructor returned null");
                ok += 1;
            }
            Err(e) => break e,
        }
    };
    assert!(err.contains("unreachable"), "{err}");
    // 24 bytes of string data, then the record stack (ADR-021), then the heap.
    let heap_base = 24 + metadol::wasm::RECORD_STACK_BYTES as usize;
    assert_eq!(ok, (HEAP_END - heap_base) / 16);
    assert_eq!(mem.size(&s), 1, "no memory.grow");
    assert_eq!(&mem.data(&s)[0..64], &before[..], "string data unchanged");
}

/// Negative oracle: no WASM emitter in 0.8.3 ever emits `memory.grow`.
#[test]
fn p0_06_no_emitter_emits_memory_grow() {
    for (file, src) in [
        ("alloc.rs", include_str!("../src/wasm/alloc.rs")),
        ("compiler.rs", include_str!("../src/wasm/compiler.rs")),
        ("hir_emit.rs", include_str!("../src/wasm/hir_emit.rs")),
    ] {
        assert!(!src.contains("MemoryGrow"), "{file} emits memory.grow");
    }
}

// ---------------------------------------------------------------------------
// Item 7: heap and initial-page configuration
// ---------------------------------------------------------------------------

/// Updated by RFC 0004 D2 (4). At P0, `compile_file` hard-coded 1 page,
/// HEAP_BASE = 1024 and HEAP_END = 65536. Now `with_memory_pages(n)` sets
/// the initial pages, and HEAP_END is tied to them (`n * 64 KiB`). The
/// default stays 1 page (max 256), and there is still no `memory.grow`.
#[test]
fn p0_07_heap_and_pages_are_configurable() {
    let compiler_src = include_str!("../src/wasm/compiler.rs");
    assert!(!compiler_src.contains("ConstExpr::i32_const(65536)"));

    let memory_type = |pages: Option<u32>| {
        let file = parse_dol_file(LIST_FN).unwrap();
        let mut compiler = WasmCompiler::new();
        if let Some(p) = pages {
            compiler = compiler.with_memory_pages(p);
        }
        let wasm = compiler.compile_file(&file).unwrap();
        let module = Module::new(&Engine::default(), &wasm).unwrap();
        let Some(ExternType::Memory(m)) = module.get_export("memory") else {
            panic!("no memory export")
        };
        (m.minimum(), m.maximum())
    };
    assert_eq!(memory_type(None), (1, Some(256)));
    assert_eq!(memory_type(Some(16)), (16, Some(256)));
    assert_eq!(memory_type(Some(1024)), (1024, Some(1024)));
}

/// Fixed (B3, RFC 0004 D2 (4)). `compile_file` computed a heap start after
/// the string pool but never used it, so with more than ~1 KiB of string
/// literals the first gene landed inside string data. The heap now starts
/// after the string data and the reserved static region.
#[test]
fn p0_07_heap_base_follows_large_string_data() {
    let long = "x".repeat(2000);
    let src = format!(
        "gen Point {{ x: i64\n y: i64 }}\n\
         sex fun host_log(level: i64, msg: string) -> i64\n\
         sex fun hello() -> i64 {{ return host_log(1, \"{long}\") }}"
    );
    let c = build(&src, Path::Hir);
    let engine = Engine::default();
    let module = Module::new(&engine, &c.wasm).unwrap();
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap("vudo", "host_log", |_: i32, _: i32, _: i32| -> i32 { 0 })
        .unwrap();
    let mut s = Store::new(&engine, ());
    let i = linker.instantiate(&mut s, &module).unwrap();
    let p = call(&mut s, &i, "new_Point", &[Val::I64(0), Val::I64(0)])
        .unwrap()
        .unwrap_i32() as usize;
    assert!(p >= 4 + long.len(), "gen placed inside the string literal");
    assert_eq!(p % 8, 0);
    let mem = memory(&mut s, &i);
    assert!(
        mem.data(&s)[4..4 + long.len()].iter().all(|&b| b == b'x'),
        "string bytes clobbered"
    );
}

// ---------------------------------------------------------------------------
// Items 8–10: host imports
// ---------------------------------------------------------------------------

/// Item 8: `host_time_now` links as `() -> i64` and a `u64` declaration is
/// carried bit-for-bit. Unit and monotonicity are host-defined; see the
/// report (VM uses wall-clock `SystemTime` nanoseconds).
#[test]
fn p0_08_host_time_now_links_and_round_trips_u64() {
    let src = "sex fun host_time_now() -> u64\nsex fun now() -> u64 { return host_time_now() }";
    let c = build(src, Path::Hir);
    let engine = Engine::default();
    let module = Module::new(&engine, &c.wasm).unwrap();
    let mut linker = Linker::new(&engine);
    let t = u64::MAX - 5;
    linker
        .func_wrap("vudo", "host_time_now", move || -> i64 { t as i64 })
        .unwrap();
    let mut s = Store::new(&engine, ());
    let i = linker.instantiate(&mut s, &module).unwrap();
    assert_eq!(call_i64(&mut s, &i, "now", &[]) as u64, t);
}

/// Item 9: the README's canonical `host_log(level: i64, msg: string) -> i64`
/// compiles to `vudo.host_log(i32, i32, i32) -> i32`, links and runs.
#[test]
fn p0_09_readme_host_log_compiles_links_and_runs() {
    let readme = include_str!("../README.md");
    let decl = "sex fun host_log(level: i64, msg: string) -> i64";
    let body = "    return host_log(2, \"hello from DOL\")";
    assert!(
        readme.contains(decl) && readme.contains(body),
        "README drifted"
    );
    let src = format!("{decl}\n\nsex fun main() -> i64 {{\n{body}\n}}\n");
    let c = build(&src, Path::Hir);

    let engine = Engine::default();
    let module = Module::new(&engine, &c.wasm).unwrap();
    let imports: Vec<_> = module
        .imports()
        .map(|imp| {
            let ExternType::Func(f) = imp.ty() else {
                panic!()
            };
            (
                imp.module().to_string(),
                imp.name().to_string(),
                f.params().map(|p| p.to_string()).collect::<Vec<_>>(),
                f.results().map(|r| r.to_string()).collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        imports,
        [(
            "vudo".to_string(),
            "host_log".to_string(),
            vec!["i32".to_string(); 3],
            vec!["i32".to_string()]
        )]
    );
    let mut linker: Linker<Vec<(i32, String)>> = Linker::new(&engine);
    linker
        .func_wrap(
            "vudo",
            "host_log",
            |mut caller: Caller<'_, Vec<(i32, String)>>, level: i32, ptr: i32, len: i32| -> i32 {
                let Some(Extern::Memory(m)) = caller.get_export("memory") else {
                    return -1;
                };
                let bytes = m.data(&caller)[ptr as usize..(ptr + len) as usize].to_vec();
                caller
                    .data_mut()
                    .push((level, String::from_utf8(bytes).unwrap()));
                0
            },
        )
        .unwrap();
    let mut s = Store::new(&engine, Vec::new());
    let i = linker.instantiate(&mut s, &module).unwrap();
    let main = i.get_typed_func::<(), i64>(&mut s, "main").unwrap();
    assert_eq!(main.call(&mut s, ()).unwrap(), 0);
    assert_eq!(s.data(), &[(2, "hello from DOL".to_string())]);
}

/// Item 10: `host_network_recv(buf, cap)` compiles to `(i32, i32) -> i32`,
/// exports memory, links, and the host can write into the guest buffer.
/// DOL has no way to reserve a buffer, so the address is a raw integer that
/// the program must keep clear of the heap by hand.
#[test]
fn p0_10_host_network_recv_compiles_links_and_runs() {
    let src = "sex fun host_network_recv(buf: i64, cap: i64) -> i64\n\
               sex fun poll() -> i64 { return host_network_recv(60000, 64) }";
    let c = build(src, Path::Hir);
    let engine = Engine::default();
    let module = Module::new(&engine, &c.wasm).unwrap();
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap(
            "vudo",
            "host_network_recv",
            |mut caller: Caller<'_, ()>, ptr: i32, cap: i32| -> i32 {
                let Some(Extern::Memory(m)) = caller.get_export("memory") else {
                    return -2;
                };
                let msg = b"ping";
                if cap < msg.len() as i32 {
                    return -7;
                }
                m.write(&mut caller, ptr as usize, msg).unwrap();
                msg.len() as i32
            },
        )
        .unwrap();
    let mut s = Store::new(&engine, ());
    let i = linker.instantiate(&mut s, &module).unwrap();
    assert_eq!(call_i64(&mut s, &i, "poll", &[]), 4);
    let mem = memory(&mut s, &i);
    assert_eq!(&mem.data(&s)[60000..60004], b"ping");
}

// ---------------------------------------------------------------------------
// Item 11: init / tick / frame export convention
// ---------------------------------------------------------------------------

const ENTRY_POINTS: &str = r#"
sex var TICKS: i64 = 0

sex fun init() {
    TICKS = 0
}

sex fun tick() -> i64 {
    TICKS = TICKS + 1
    return TICKS
}

sex fun frame(alpha: f64) -> f64 {
    return alpha * 2.0
}

fun helper(x: i64) -> i64 {
    return x + 1
}
"#;

/// Every function, `sex` or not, is exported under its own name with the
/// declared signature; state in `sex var` globals persists between calls.
/// There is no visibility control: internal helpers are exported too.
#[test]
fn p0_11_init_tick_frame_are_exported_and_callable() {
    let c = build(ENTRY_POINTS, Path::Hir);
    let module = Module::new(&Engine::default(), &c.wasm).unwrap();
    let mut names: Vec<&str> = module.exports().map(|e| e.name()).collect();
    names.sort();
    assert_eq!(names, ["frame", "helper", "init", "tick"]);
    assert_eq!(export_types(&c.wasm, "init"), (vec![], vec![]));
    assert_eq!(export_types(&c.wasm, "tick"), (vec![], vec!["i64".into()]));
    assert_eq!(c.hir_routed, ["init", "tick", "frame", "helper"]);

    let (mut s, i) = instantiate(&c.wasm);
    call(&mut s, &i, "init", &[]).unwrap();
    for want in 1..=3 {
        assert_eq!(call_i64(&mut s, &i, "tick", &[]), want);
    }
    call(&mut s, &i, "init", &[]).unwrap();
    assert_eq!(call_i64(&mut s, &i, "tick", &[]), 1);
    assert_eq!(call_f64(&mut s, &i, "frame", &[0.25]), 0.5);
}

// ---------------------------------------------------------------------------
// Item 12: fuel (non-normative)
// ---------------------------------------------------------------------------

/// Raw Wasmtime 21 fuel for one `tick()` call. NOT the VUDO number: the VM
/// uses Wasmtime 27 with its own metering wrapper, so the report marks
/// item 12 deferred. This only shows the count is small and stable.
#[test]
fn p0_12_raw_wasmtime_fuel_for_minimal_tick() {
    let c = build(ENTRY_POINTS, Path::Hir);
    let mut config = Config::new();
    config.consume_fuel(true);
    let engine = Engine::new(&config).unwrap();
    let module = Module::new(&engine, &c.wasm).unwrap();
    let mut s = Store::new(&engine, ());
    s.set_fuel(1_000_000).unwrap();
    let i = Instance::new(&mut s, &module, &[]).unwrap();
    let tick = i.get_typed_func::<(), i64>(&mut s, "tick").unwrap();
    let mut costs = Vec::new();
    for _ in 0..60 {
        let before = s.get_fuel().unwrap();
        tick.call(&mut s, ()).unwrap();
        costs.push(before - s.get_fuel().unwrap());
    }
    assert!(costs.windows(2).all(|w| w[0] == w[1]), "{costs:?}");
    println!("raw wasmtime-21 fuel per tick: {}", costs[0]);
    assert!(costs[0] > 0 && costs[0] < 100, "{}", costs[0]);
}

// ---------------------------------------------------------------------------
// Item 13: fixed-point primitives (Q16.16 on i64)
// ---------------------------------------------------------------------------

const INT_OPS: &str = r#"
fun add(a: i64, b: i64) -> i64 { return a + b }
fun mul(a: i64, b: i64) -> i64 { return a * b }
fun div(a: i64, b: i64) -> i64 { return a / b }
fun rem(a: i64, b: i64) -> i64 { return a % b }
fun qmul(a: i64, b: i64) -> i64 { return (a * b) / 65536 }
fun qdiv(a: i64, b: i64) -> i64 { return (a * 65536) / b }
"#;

/// Sized integers (L1b) compile only through the HIR emitter.
const W32: &str = "fun w32(a: i32) -> i32 { return a + 1 }";

fn check_int_ops(path: Path) {
    let c = build(INT_OPS, path);
    let (mut s, i) = instantiate(&c.wasm);
    let mut f = |name: &str, a: i64, b: i64| call_i64(&mut s, &i, name, &[a, b]);
    // i64 wraps (two's complement), never traps or saturates
    assert_eq!(f("add", i64::MAX, 1), i64::MIN);
    assert_eq!(f("mul", i64::MAX, 2), -2);
    // signed division truncates toward zero; remainder takes the dividend's sign
    assert_eq!(f("div", -7, 2), -3);
    assert_eq!(f("rem", -7, 2), -1);
    assert_eq!(f("rem", 7, -2), 1);
    // Q16.16: 1.5 * 2.25 = 3.375, 3.375 / 1.5 = 2.25
    let q = |x: f64| (x * 65536.0) as i64;
    assert_eq!(f("qmul", q(1.5), q(2.25)), q(3.375));
    assert_eq!(f("qdiv", q(3.375), q(1.5)), q(2.25));
    // Rounding differs from an arithmetic shift: (-1 * 32768) / 65536 is 0
    // with div_s (toward zero), but -1 with `>> 16` (toward -inf).
    assert_eq!(f("qmul", -1, q(0.5)), 0);
    assert_eq!((-q(0.5)) >> 16, -1);
    // div by zero and MIN / -1 trap instead of returning a value
    let mut g = |name: &str, a: i64, b: i64| call(&mut s, &i, name, &[Val::I64(a), Val::I64(b)]);
    assert!(g("div", 1, 0).unwrap_err().contains("divide by zero"));
    assert!(g("div", i64::MIN, -1).unwrap_err().contains("overflow"));
    assert!(g("rem", 1, 0).unwrap_err().contains("divide by zero"));
}

#[test]
fn p0_13_i64_wrapping_and_division_on_hir() {
    check_int_ops(Path::Hir);
}

#[test]
fn p0_13_i64_wrapping_and_division_on_ast() {
    check_int_ops(Path::Ast);
}

/// Updated by RFC 0004 D2 (2), then L1b. At P0, `i32` was an i64 in the
/// exported signature. The export is an exact WASM `i32`, and since L1b an
/// `i32` also wraps at 32 bits inside the module, so Q16.16 code that relies
/// on i32 overflow behaves as in Rust (D3).
#[test]
fn p0_13_i32_is_exact_at_the_export_boundary() {
    {
        let path = Path::Hir;
        let c = build(W32, path);
        assert_eq!(
            export_types(&c.wasm, "w32"),
            (vec!["i32".into()], vec!["i32".into()])
        );
        let (mut s, i) = instantiate(&c.wasm);
        let w32 =
            |s: &mut Store<()>, a: i32| call(s, &i, "w32", &[Val::I32(a)]).unwrap().unwrap_i32();
        assert_eq!(w32(&mut s, 41), 42, "{path:?}");
        assert_eq!(w32(&mut s, i32::MAX), i32::MIN, "{path:?}");
    }
}

/// Since L1b, sized integers wrap at their width, which only the HIR
/// emitter does: the AST emitter refuses an `i32` function rather than
/// compile one that does not wrap.
#[test]
fn p0_13_i32_on_ast_is_refused() {
    let err = compile_err(W32, Path::Ast);
    assert!(err.contains("only the HIR emitter"), "{err}");
    let c = build(W32, Path::Hir);
    let (mut s, i) = instantiate(&c.wasm);
    assert_eq!(
        call(&mut s, &i, "w32", &[Val::I32(-2)])
            .unwrap()
            .unwrap_i32(),
        -1
    );
}

/// DOL 0.8.3 has no shift or bitwise-or operators: `>>` is function
/// composition, `<<` and `|` do not parse, and `^` is exponentiation (which
/// the WASM backend rejects). `&` is bitwise and on integers (`BitAnd`,
/// `i64.and`); `&&` is logical and on booleans only.
#[test]
fn p0_13_no_shift_or_bitwise_operators() {
    let shr = compile_err("fun f(a: i64) -> i64 { return a >> 2 }", Path::Hir);
    assert!(shr.contains("Compose"), "{shr}");
    for src in [
        "fun f(a: i64) -> i64 { return a << 2 }",
        "fun f(a: i64, b: i64) -> i64 { return a | b }",
    ] {
        assert!(compile_err(src, Path::Hir).starts_with("parse:"), "{src}");
    }
    let pow = compile_err("fun f(a: i64, b: i64) -> i64 { return a ^ b }", Path::Hir);
    assert!(pow.contains("Exponentiation"), "{pow}");

    let c = build("fun f(a: i64, b: i64) -> i64 { return a & b }", Path::Hir);
    assert_eq!(c.hir_routed, ["f"]);
    let (mut s, i) = instantiate(&c.wasm);
    assert_eq!(call_i64(&mut s, &i, "f", &[6, 3]), 2, "bitwise and");
    assert_eq!(call_i64(&mut s, &i, "f", &[-1, 0xFFFF]), 0xFFFF);
}

// ---------------------------------------------------------------------------
// Item 14: byte order of limb-encoded values
// ---------------------------------------------------------------------------

/// A 32-byte value as four u64 limbs (§7.4): fields are laid out in
/// declaration order at offsets 0, 8, 16, 24, each little-endian, and values
/// above i64::MAX survive. The limb-to-byte mapping is therefore
/// `bytes[8k..8k+8] = limb_k.to_le_bytes()`.
#[test]
fn p0_14_u64_limbs_are_little_endian_in_declaration_order() {
    let src = "gen Hash32 { l0: u64\n l1: u64\n l2: u64\n l3: u64 }\n";
    let c = build(src, Path::Hir);
    let (mut s, i) = instantiate(&c.wasm);
    let limbs: [u64; 4] = [
        0x0001_0203_0405_0607,
        0x0809_0A0B_0C0D_0E0F,
        0xF0E1_D2C3_B4A5_9687,
        u64::MAX,
    ];
    let args: Vec<Val> = limbs.iter().map(|&l| Val::I64(l as i64)).collect();
    let p = call(&mut s, &i, "new_Hash32", &args).unwrap().unwrap_i32() as usize;
    assert_eq!(p % 8, 0, "8-byte aligned");
    let mem = memory(&mut s, &i);
    let bytes = &mem.data(&s)[p..p + 32];
    let expected: Vec<u8> = limbs.iter().flat_map(|l| l.to_le_bytes()).collect();
    assert_eq!(bytes, expected.as_slice());
}
