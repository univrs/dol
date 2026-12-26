//! ABI source-of-truth check for RFC 0.2.2 §10.2–10.6 and §20.1.
//!
//! `worlds/abi/vudo-world-v1.toml` is the authoritative declaration of the
//! VUDO world host ABI. This file makes sure it cannot drift from the
//! compiler silently:
//!
//! * `[legacy]` must match `metadol::wasm::host_abi::HOST_FUNCTIONS` entry for
//!   entry: name, params, result, pointer params, string pairs, and order.
//! * `[world_v1]` must follow the §10.4 conventions: no floats, no
//!   `host_frame_reset`, no reuse of a legacy name, and the §10.5 status table.
//!   It must also match `WORLD_V1_FUNCTIONS` entry for entry (RFC 0004 D2).
//!
//! Run with `cargo test --features wasm --test worlds_abi_source`.

#![cfg(feature = "wasm")]

use std::collections::{BTreeMap, HashSet};

use metadol::parse_dol_file;
use metadol::wasm::host_abi::{HOST_FUNCTIONS, HOST_MODULE, WORLD_V1_FUNCTIONS, WORLD_V1_MODULE};
use metadol::wasm::WasmCompiler;

const ABI_TOML: &str = include_str!("../worlds/abi/vudo-world-v1.toml");

// ---------------------------------------------------------------------------
// Minimal TOML-subset reader
// ---------------------------------------------------------------------------

/// One `key = value` table. Values are kept as raw strings; arrays are split.
#[derive(Debug, Default, Clone)]
struct Table(BTreeMap<String, Value>);

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Str(String),
    Int(i64),
    Array(Vec<Value>),
}

impl Table {
    fn str(&self, key: &str) -> &str {
        match self.0.get(key) {
            Some(Value::Str(s)) => s,
            other => panic!("`{key}` is not a string: {other:?}"),
        }
    }

    fn int(&self, key: &str) -> i64 {
        match self.0.get(key) {
            Some(Value::Int(i)) => *i,
            other => panic!("`{key}` is not an integer: {other:?}"),
        }
    }

    fn strs(&self, key: &str) -> Vec<String> {
        match self.0.get(key) {
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| match v {
                    Value::Str(s) => s.clone(),
                    other => panic!("`{key}` holds a non-string {other:?}"),
                })
                .collect(),
            other => panic!("`{key}` is not an array: {other:?}"),
        }
    }

    fn ints(&self, key: &str) -> Vec<usize> {
        match self.0.get(key) {
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| match v {
                    Value::Int(i) => usize::try_from(*i).expect("non-negative index"),
                    other => panic!("`{key}` holds a non-integer {other:?}"),
                })
                .collect(),
            other => panic!("`{key}` is not an array: {other:?}"),
        }
    }
}

/// Parsed document: plain tables by name, arrays of tables by name.
#[derive(Debug, Default)]
struct Doc {
    tables: BTreeMap<String, Table>,
    arrays: BTreeMap<String, Vec<Table>>,
}

fn parse_scalar(raw: &str) -> Value {
    let raw = raw.trim();
    if let Some(inner) = raw.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        return Value::Str(inner.to_string());
    }
    let digits = raw.strip_prefix('+').unwrap_or(raw);
    Value::Int(
        digits
            .parse()
            .unwrap_or_else(|_| panic!("unsupported value `{raw}`")),
    )
}

fn parse_value(raw: &str) -> Value {
    let raw = raw.trim();
    match raw.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        Some(inner) if inner.trim().is_empty() => Value::Array(vec![]),
        Some(inner) => Value::Array(inner.split(',').map(parse_scalar).collect()),
        None => parse_scalar(raw),
    }
}

/// Parses the subset of TOML the ABI file uses. Panics on anything else, so
/// the file cannot grow syntax this reader silently misreads.
fn parse_doc(src: &str) -> Doc {
    enum Cur {
        None,
        Table(String),
        Array(String),
    }
    let mut doc = Doc::default();
    let mut cur = Cur::None;
    for (n, line) in src.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix("[[").and_then(|l| l.strip_suffix("]]")) {
            doc.arrays
                .entry(name.to_string())
                .or_default()
                .push(Table::default());
            cur = Cur::Array(name.to_string());
        } else if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            doc.tables.entry(name.to_string()).or_default();
            cur = Cur::Table(name.to_string());
        } else {
            let (key, value) = line
                .split_once(" = ")
                .unwrap_or_else(|| panic!("line {}: not `key = value`: {line}", n + 1));
            let table = match &cur {
                Cur::None => panic!("line {}: key outside a table", n + 1),
                Cur::Table(name) => doc.tables.get_mut(name).unwrap(),
                Cur::Array(name) => doc.arrays.get_mut(name).unwrap().last_mut().unwrap(),
            };
            let prev = table.0.insert(key.trim().to_string(), parse_value(value));
            assert!(prev.is_none(), "line {}: duplicate key `{key}`", n + 1);
        }
    }
    doc
}

fn doc() -> Doc {
    parse_doc(ABI_TOML)
}

fn val_name(t: impl std::fmt::Debug) -> String {
    format!("{t:?}").to_lowercase()
}

// ---------------------------------------------------------------------------
// [legacy] vs HOST_FUNCTIONS
// ---------------------------------------------------------------------------

/// The "no silent divergence" check (§20.1): the TOML legacy table and the
/// compiler's host table are the same list, in the same order.
#[test]
fn legacy_table_matches_compiler_host_functions_exactly() {
    let doc = doc();
    let legacy = &doc.tables["legacy"];
    assert_eq!(legacy.str("module"), HOST_MODULE);
    assert_eq!(legacy.str("status"), "frozen");

    let toml_fns = &doc.arrays["legacy.functions"];
    assert_eq!(legacy.int("count") as usize, toml_fns.len());
    assert_eq!(
        toml_fns.len(),
        HOST_FUNCTIONS.len(),
        "TOML and compiler disagree on the number of legacy imports"
    );
    assert_eq!(HOST_FUNCTIONS.len(), 16, "RFC §10.2 freezes 16 imports");

    for (i, (t, h)) in toml_fns.iter().zip(HOST_FUNCTIONS).enumerate() {
        assert_eq!(t.str("name"), h.name, "entry {i}: name/order");
        let params: Vec<String> = h.params.iter().map(val_name).collect();
        assert_eq!(t.strs("params"), params, "{}: params", h.name);
        assert_eq!(t.str("result"), val_name(h.result), "{}: result", h.name);
        assert_eq!(t.ints("ptr_params"), h.ptr_params, "{}: ptr_params", h.name);
        assert_eq!(t.ints("str_pairs"), h.str_pairs, "{}: str_pairs", h.name);
    }
}

/// The §10.2 table in the RFC text itself, copied verbatim, also matches.
/// This pins the RFC, the TOML, and the compiler to one list.
#[test]
fn legacy_table_matches_rfc_section_10_2() {
    let rfc: [(&str, &[&str], &str); 16] = [
        ("host_time_now", &[], "i64"),
        ("host_random_bytes", &["i32", "i32"], "i32"),
        ("host_log", &["i32", "i32", "i32"], "i32"),
        ("host_storage_read", &["i32", "i32", "i32", "i32"], "i32"),
        ("host_storage_write", &["i32", "i32", "i32", "i32"], "i32"),
        ("host_storage_delete", &["i32", "i32"], "i32"),
        ("host_network_connect", &["i32", "i32"], "i64"),
        ("host_network_listen", &["i32"], "i64"),
        ("host_network_broadcast", &["i32", "i32"], "i64"),
        ("host_network_recv", &["i32", "i32"], "i32"),
        ("host_credit_balance", &["i32"], "i64"),
        ("host_credit_transfer", &["i32", "i32", "i64"], "i32"),
        ("host_credit_reserve", &["i32", "i64"], "i64"),
        ("host_credit_release", &["i64"], "i32"),
        ("host_credit_consume", &["i64"], "i32"),
        ("host_credit_available", &["i32"], "i64"),
    ];
    let doc = doc();
    for (t, (name, params, result)) in doc.arrays["legacy.functions"].iter().zip(rfc) {
        assert_eq!(t.str("name"), name);
        assert_eq!(t.strs("params"), params);
        assert_eq!(t.str("result"), result);
    }
}

/// Every legacy entry still compiles to a `vudo` import of that exact type.
#[test]
fn every_legacy_entry_compiles_to_its_declared_import() {
    let engine = wasmtime::Engine::default();
    for t in &doc().arrays["legacy.functions"] {
        let name = t.str("name");
        let params = t.strs("params");
        let args: Vec<String> = (0..params.len()).map(|i| format!("a{i}: i64")).collect();
        let src = format!("sex fun {name}({}) -> i64\n", args.join(", "));
        let file = parse_dol_file(&src).expect("parse");
        let wasm = WasmCompiler::new()
            .compile_file(&file)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let module = wasmtime::Module::new(&engine, &wasm).expect("valid module");
        let imports: Vec<_> = module
            .imports()
            .map(|imp| {
                let wasmtime::ExternType::Func(f) = imp.ty() else {
                    panic!("non-function import")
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
            vec![(
                "vudo".to_string(),
                name.to_string(),
                params,
                vec![t.str("result").to_string()]
            )]
        );
    }
}

// ---------------------------------------------------------------------------
// [world_v1]
// ---------------------------------------------------------------------------

const WORLD_V1_NAMES: [&str; 17] = [
    "host_capability_query",
    "host_rule_check",
    "host_time_monotonic_us",
    "host_input_poll",
    "host_pointer_lock",
    "host_surface_info",
    "host_gpu_create_mesh",
    "host_gpu_create_texture",
    "host_gpu_create_material",
    "host_gpu_destroy",
    "host_gpu_submit",
    "host_physics_move_character",
    "host_physics_raycast",
    "host_asset_request",
    "host_asset_poll",
    "host_world_fetch",
    "host_crypto_verify",
];

#[test]
fn world_v1_lists_the_section_10_6_surface() {
    let doc = doc();
    let v1 = &doc.tables["world_v1"];
    assert_eq!(v1.str("module"), "vudo_world_v1");
    assert_eq!(v1.str("status"), "proposed");
    let fns = &doc.arrays["world_v1.functions"];
    assert_eq!(v1.int("count") as usize, fns.len());
    let names: Vec<&str> = fns.iter().map(|t| t.str("name")).collect();
    assert_eq!(names, WORLD_V1_NAMES);
    for t in fns {
        assert_eq!(t.str("status"), "proposed", "{}", t.str("name"));
    }
}

/// §10.1: no float params or results. §10.4: everything is i32 except i64
/// timestamps. `param_names` documents every param.
#[test]
fn world_v1_follows_abi_conventions() {
    let families: HashSet<&str> = [
        "world.core.v1",
        "world.time.v1",
        "world.input.v1",
        "world.render.v1",
        "world.physics.v1",
        "world.asset.v1",
        "world.storage.v1",
        "world.identity.v1",
        "world.network.v1",
        "world.sound.v1",
    ]
    .into_iter()
    .collect();
    for t in &doc().arrays["world_v1.functions"] {
        let name = t.str("name");
        let params = t.strs("params");
        for ty in params.iter().map(String::as_str).chain([t.str("result")]) {
            assert!(ty == "i32" || ty == "i64", "{name}: `{ty}` is not i32/i64");
        }
        assert_eq!(t.strs("param_names").len(), params.len(), "{name}");
        assert!(params.iter().all(|p| p == "i32"), "{name}: only i32 params");
        let i64_result_ok = name == "host_time_monotonic_us";
        assert_eq!(t.str("result") == "i64", i64_result_ok, "{name}: result");
        assert!(families.contains(t.str("family")), "{name}: family");
    }
}

/// Negative oracle (§6.4): `host_frame_reset` is not in the stable ABI.
/// It was excluded from `vudo_world_v1` for good in ABI review
/// (2026-12-05); prose may say so, but no import may declare it.
#[test]
fn host_frame_reset_is_absent() {
    let doc = doc();
    for key in ["legacy.functions", "world_v1.functions"] {
        for t in &doc.arrays[key] {
            assert_ne!(t.str("name"), "host_frame_reset", "{key}");
        }
    }
    // Outside comments, the name may appear only in free-text `notes`.
    for l in ABI_TOML.lines().map(str::trim_start) {
        if l.starts_with('#') || l.starts_with("notes = ") {
            continue;
        }
        assert!(!l.contains("host_frame_reset"), "{l}");
    }
}

/// Negative oracle (§10.2): no world_v1 function reuses a legacy name.
#[test]
fn world_v1_does_not_repurpose_legacy_names() {
    let doc = doc();
    let legacy: HashSet<&str> = doc.arrays["legacy.functions"]
        .iter()
        .map(|t| t.str("name"))
        .collect();
    let mut seen = HashSet::new();
    for t in &doc.arrays["world_v1.functions"] {
        let name = t.str("name");
        assert!(!legacy.contains(name), "{name} repurposes a legacy import");
        assert!(seen.insert(name), "{name} declared twice");
    }
}

/// RFC 0004 D2 (1): the TOML world_v1 table and the compiler's
/// `WORLD_V1_FUNCTIONS` are the same list, in the same order. Pointer params
/// are exactly the params named `*_ptr`; string pairs are the input `bytes`
/// ranges (`records_in` names the input pointers, in param order).
#[test]
fn world_v1_table_matches_compiler_world_functions_exactly() {
    let doc = doc();
    assert_eq!(doc.tables["world_v1"].str("module"), WORLD_V1_MODULE);
    let toml_fns = &doc.arrays["world_v1.functions"];
    assert_eq!(toml_fns.len(), WORLD_V1_FUNCTIONS.len());
    for (i, (t, h)) in toml_fns.iter().zip(WORLD_V1_FUNCTIONS).enumerate() {
        assert_eq!(t.str("name"), h.name, "entry {i}: name/order");
        let params: Vec<String> = h.params.iter().map(val_name).collect();
        assert_eq!(t.strs("params"), params, "{}: params", h.name);
        assert_eq!(t.str("result"), val_name(h.result), "{}: result", h.name);

        let names = t.strs("param_names");
        let ptrs: Vec<usize> = (0..names.len())
            .filter(|&i| names[i].ends_with("_ptr"))
            .collect();
        assert_eq!(ptrs, h.ptr_params, "{}: ptr_params", h.name);
        let records_in = t.strs("records_in");
        let str_pairs: Vec<usize> = ptrs
            .iter()
            .zip(&records_in)
            .filter(|(_, r)| r.as_str() == "bytes")
            .map(|(&p, _)| p)
            .collect();
        for &p in &str_pairs {
            let stem = names[p].trim_end_matches("_ptr");
            assert_eq!(names[p + 1], format!("{stem}_len"), "{}", h.name);
        }
        assert_eq!(str_pairs, h.str_pairs, "{}: str_pairs", h.name);
    }
}

/// RFC 0004 D2 (1): every world_v1 entry compiles to a `vudo_world_v1`
/// import of exactly the TOML type, whatever integer widths DOL declares.
#[test]
fn every_world_v1_entry_compiles_to_its_declared_import() {
    let engine = wasmtime::Engine::default();
    for t in &doc().arrays["world_v1.functions"] {
        let name = t.str("name");
        let params = t.strs("params");
        let args: Vec<String> = (0..params.len()).map(|i| format!("a{i}: i64")).collect();
        let src = format!("sex fun {name}({}) -> i64\n", args.join(", "));
        let file = parse_dol_file(&src).expect("parse");
        let wasm = WasmCompiler::new()
            .compile_file(&file)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let module = wasmtime::Module::new(&engine, &wasm).expect("valid module");
        let imports: Vec<_> = module
            .imports()
            .map(|imp| {
                let wasmtime::ExternType::Func(f) = imp.ty() else {
                    panic!("non-function import")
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
            vec![(
                "vudo_world_v1".to_string(),
                name.to_string(),
                params,
                vec![t.str("result").to_string()]
            )]
        );
    }
}

/// §10.5 status table: codes and names exactly as in the RFC, plus
/// `-11 SIGNATURE_INVALID` added in ABI review (2026-12-05).
#[test]
fn world_v1_status_codes_match_section_10_5() {
    let expected = [
        (0, "SUCCESS"),
        (-1, "CAPABILITY_DENIED"),
        (-2, "INVALID_ARGUMENT"),
        (-3, "RESOURCE_UNAVAILABLE"),
        (-4, "RESOURCE_LIMIT"),
        (-5, "VERSION_MISMATCH"),
        (-6, "INTERNAL_ERROR"),
        (-7, "STALE_HANDLE"),
        (-8, "BUFFER_TOO_SMALL"),
        (-9, "OUT_OF_BOUNDS"),
        (-10, "NOT_FOUND"),
        (-11, "SIGNATURE_INVALID"),
        (1, "PENDING"),
    ];
    let doc = doc();
    let got: Vec<(i64, &str)> = doc.arrays["world_v1.status_codes"]
        .iter()
        .map(|t| {
            assert!(!t.str("meaning").is_empty());
            (t.int("code"), t.str("name"))
        })
        .collect();
    assert_eq!(got, expected);
}

/// The legacy VM codes and the world_v1 codes disagree past -1 (e.g. -2 is
/// INVALID_MEMORY in the VM but INVALID_ARGUMENT in §10.5). That is allowed
/// only because they live in different namespaces; this test records it.
#[test]
fn legacy_and_world_v1_status_codes_diverge_after_minus_one() {
    let doc = doc();
    let table = |key: &str| -> BTreeMap<i64, String> {
        doc.arrays[key]
            .iter()
            .map(|t| (t.int("code"), t.str("name").to_string()))
            .collect()
    };
    let legacy = table("legacy.status_codes");
    let v1 = table("world_v1.status_codes");
    assert_eq!(legacy[&0], v1[&0]);
    assert_eq!(legacy[&-1], v1[&-1]);
    assert_ne!(legacy[&-2], v1[&-2]);
    assert_ne!(legacy[&-7], v1[&-7]);
}

/// The reader rejects syntax outside its subset instead of misreading it.
#[test]
#[should_panic(expected = "not `key = value`")]
fn toml_reader_rejects_unknown_syntax() {
    parse_doc("[a]\nkey: 1\n");
}

/// Every test the Phase 0 report cites as evidence exists, so no report line
/// points at a test that does not run.
#[test]
fn p0_report_cites_only_existing_tests() {
    let report = include_str!("../worlds/conformance/p0/report.toml");
    let sources = [
        ("worlds_p0_probes::", include_str!("worlds_p0_probes.rs")),
        ("worlds_abi_source::", include_str!("worlds_abi_source.rs")),
    ];
    let mut cited = 0;
    for (prefix, source) in sources {
        for (start, _) in report.match_indices(prefix) {
            let list = report[start + prefix.len()..]
                .split([';', '"'])
                .next()
                .unwrap_or_default();
            for item in list.split(',') {
                let name: String = item
                    .trim()
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                assert!(
                    source.contains(&format!("fn {name}(")),
                    "report cites missing test {prefix}{name}"
                );
                cited += 1;
            }
        }
    }
    assert!(cited > 30, "only {cited} citations found");
}

/// Guest export conventions in the world.core.v1 notes: `state_hash_ptr`
/// stays MANDATORY; `world_id_ptr` is an OPTIONAL, additive export that
/// returns the 32 raw WorldId bytes of §9.2 so a host can show which world
/// a guest is without re-deriving the manifest. Hosts must not require it.
#[test]
fn world_core_declares_state_hash_ptr_and_optional_world_id_ptr() {
    let doc = doc();
    let core = doc.arrays["world_v1.families"]
        .iter()
        .find(|t| t.str("name") == "world.core.v1")
        .expect("world.core.v1 family");
    let notes = core.str("notes");
    assert!(notes.contains("state_hash_ptr() -> i32"), "{notes}");
    assert!(
        notes.contains("Every world Spirit MUST export it"),
        "{notes}"
    );
    let at = notes
        .find("world_id_ptr() -> i32")
        .expect("world.core.v1 notes declare world_id_ptr() -> i32");
    let decl = &notes[at..];
    assert!(decl.contains("OPTIONAL"), "{decl}");
    assert!(decl.contains("32"), "{decl}");
    assert!(decl.contains("§9.2"), "{decl}");
    // An export, never an import.
    for t in &doc.arrays["world_v1.functions"] {
        assert_ne!(t.str("name"), "world_id_ptr");
    }
}

// ---------------------------------------------------------------------------
// RFC 0008 §9: world ABI function indices are append-only
// ---------------------------------------------------------------------------

/// A `norm_refusal` event names the refused host call by its position in
/// `[[world_v1.functions]]` (RFC 0008 §8, §9). Those positions are now part
/// of the event format: a new function goes at the end, and no entry moves.
/// Extend this table at the end; never edit a row.
const WORLD_V1_FUNCTION_INDEX: [(u32, &str); 17] = [
    (0, "host_capability_query"),
    (1, "host_rule_check"),
    (2, "host_time_monotonic_us"),
    (3, "host_input_poll"),
    (4, "host_pointer_lock"),
    (5, "host_surface_info"),
    (6, "host_gpu_create_mesh"),
    (7, "host_gpu_create_texture"),
    (8, "host_gpu_create_material"),
    (9, "host_gpu_destroy"),
    (10, "host_gpu_submit"),
    (11, "host_physics_move_character"),
    (12, "host_physics_raycast"),
    (13, "host_asset_request"),
    (14, "host_asset_poll"),
    (15, "host_world_fetch"),
    (16, "host_crypto_verify"),
];

#[test]
fn world_v1_function_indices_are_pinned_for_norm_refusals() {
    let fns = &doc().arrays["world_v1.functions"];
    assert!(
        fns.len() >= WORLD_V1_FUNCTION_INDEX.len(),
        "a world ABI function was removed: indices are append-only (RFC 0008 §9)"
    );
    for (index, name) in WORLD_V1_FUNCTION_INDEX {
        assert_eq!(
            fns[index as usize].str("name"),
            name,
            "function index {index} moved: append new functions at the end (RFC 0008 §9)"
        );
    }
}

/// The families a `permit spirit to use …` norm may name are the file's.
#[test]
fn norm_host_grants_name_the_abi_families() {
    let doc = doc();
    let names: Vec<&str> = doc.arrays["world_v1.families"]
        .iter()
        .map(|t| t.str("name"))
        .collect();
    assert_eq!(names, metadol::wasm::WORLD_FAMILIES);
}
