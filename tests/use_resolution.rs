//! `use` resolution for the WASM path (ADR-015).
#![cfg(feature = "wasm")]

use metadol::wasm::modules::{resolve_file, resolve_source};
use metadol::wasm::{WasmCompiler, WasmRuntime};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);

/// A fresh directory holding `files` (relative path, content).
fn tree(files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "dol-use-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    for (path, content) in files {
        let p = dir.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }
    dir
}

fn compile(entry: &Path) -> Result<Vec<u8>, String> {
    let file = resolve_file(entry).map_err(|e| e.message)?;
    WasmCompiler::new()
        .compile_file(&file)
        .map_err(|e| e.message)
}

fn main_i64(entry: &Path) -> i64 {
    let wasm = compile(entry).unwrap_or_else(|e| panic!("compile failed: {e}"));
    let mut m = WasmRuntime::new().unwrap().load(&wasm).unwrap();
    m.call("main", &[]).unwrap()[0].i64().unwrap()
}

fn rejects(files: &[(&str, &str)], needle: &str) {
    let dir = tree(files);
    match compile(&dir.join("app.dol")) {
        Ok(_) => panic!("expected an error containing {needle:?}"),
        Err(e) => assert!(e.contains(needle), "expected {needle:?}, got {e:?}"),
    }
}

const NUM: &str = "module ui.num\n\
fun helper(x: i64) -> i64 {\n  return x * 2\n}\n\
pub fun twice(x: i64) -> i64 {\n  return helper(x)\n}\n\
pub fun unused(x: i64) -> i64 {\n  return x\n}\n\
pub const BASE: i64 = 100\n";

#[test]
fn imports_a_function_with_its_private_helper() {
    // The app has its own `helper`: the library's is merged as
    // `ui::num::helper`, so they do not clash.
    let dir = tree(&[
        ("ui/num.dol", NUM),
        (
            "app.dol",
            "module app\nuse ui.num.{ twice, BASE }\n\
             fun helper() -> i64 {\n  return 1\n}\n\
             fun main() -> i64 {\n  return twice(21) + BASE + helper()\n}\n",
        ),
    ]);
    assert_eq!(main_i64(&dir.join("app.dol")), 42 + 100 + 1);
    // Only what is used is merged.
    let file = resolve_file(&dir.join("app.dol")).unwrap();
    let names: Vec<&str> = file.declarations.iter().map(|d| d.name()).collect();
    assert!(names.contains(&"ui::num::twice") && names.contains(&"ui::num::helper"));
    assert!(!names.iter().any(|n| n.ends_with("unused")), "{names:?}");
    assert!(file.uses.is_empty());
}

#[test]
fn renames_with_as_and_finds_the_library_root() {
    // The entry lives two levels below a directory holding worlds/lib.
    let dir = tree(&[
        ("worlds/lib/ui/num.dol", NUM),
        (
            "worlds/spirits/app/app.dol",
            "module app\nuse ui.num.{ twice as dbl }\n\
             fun twice(x: i64) -> i64 {\n  return x\n}\n\
             fun main() -> i64 {\n  return dbl(5) + twice(1)\n}\n",
        ),
    ]);
    assert_eq!(main_i64(&dir.join("worlds/spirits/app/app.dol")), 11);
}

#[test]
fn modules_import_modules_and_share_host_imports() {
    // ui.text uses ui.num; both and the app declare one host import.
    let host = "sex fun host_time_monotonic_us() -> i64\n";
    let dir = tree(&[
        ("ui/num.dol", &format!("{NUM}{host}")),
        (
            "ui/text.dol",
            &format!(
                "module ui.text\nuse ui.num.{{ twice }}\n{host}\
                 pub fun quad(x: i64) -> i64 {{\n  return twice(twice(x))\n}}\n"
            ),
        ),
        (
            "app.dol",
            &format!(
                "module app\nuse ui.text.{{ quad }}\nuse ui.num.{{ twice }}\n{host}\
                 fun main() -> i64 {{\n  return quad(2) + twice(1)\n}}\n"
            ),
        ),
    ]);
    let file = resolve_file(&dir.join("app.dol")).unwrap();
    let hosts = file
        .declarations
        .iter()
        .filter(|d| d.name() == "host_time_monotonic_us")
        .count();
    assert_eq!(hosts, 1);
    let twice = file
        .declarations
        .iter()
        .filter(|d| d.name() == "ui::num::twice")
        .count();
    assert_eq!(twice, 1, "a function imported twice is merged once");
}

#[test]
fn imports_a_gen_and_its_variants() {
    let dir = tree(&[
        (
            "ui/shape.dol",
            "module ui.shape\npub gen Shape {\n  type: enum { Dot, Square(i64) }\n}\ndocs { A shape. }\n\
             pub fun side(s: Shape) -> i64 {\n  match s {\n    Shape.Square(k) => k,\n    Shape.Dot => 0\n  }\n}\n",
        ),
        (
            "app.dol",
            "module app\nuse ui.shape.{ Shape, side }\n\
             fun main() -> i64 {\n  let s = Shape.Square(7)\n  return side(s)\n}\n",
        ),
    ]);
    assert_eq!(main_i64(&dir.join("app.dol")), 7);
}

#[test]
fn a_local_binding_hides_a_module_name() {
    let dir = tree(&[
        ("ui/num.dol", NUM),
        (
            "app.dol",
            "module app\nuse ui.num.{ BASE }\n\
             fun main() -> i64 {\n  let x = BASE\n  return x\n}\n",
        ),
        (
            "ui/scope.dol",
            "module ui.scope\nfun helper() -> i64 {\n  return 5\n}\n\
             pub fun f() -> i64 {\n  let helper = 3\n  return helper\n}\n",
        ),
    ]);
    assert_eq!(main_i64(&dir.join("app.dol")), 100);
    let app2 = dir.join("app2.dol");
    std::fs::write(
        &app2,
        "module app2\nuse ui.scope.{ f }\nfun main() -> i64 {\n  return f()\n}\n",
    )
    .unwrap();
    assert_eq!(main_i64(&app2), 3);
}

#[test]
fn errors_name_the_use_line() {
    rejects(
        &[(
            "app.dol",
            "module app\n\nuse ui.nope.{ x }\nfun main() -> i64 {\n  return 0\n}\n",
        )],
        "app.dol:3: unknown module `ui.nope`",
    );
    rejects(
        &[
            ("ui/num.dol", NUM),
            ("app.dol", "module app\nuse ui.num.{ thrice }\n"),
        ],
        "no item `thrice` in module `ui.num`",
    );
    rejects(
        &[
            ("ui/num.dol", NUM),
            ("app.dol", "module app\nuse ui.num.{ helper }\n"),
        ],
        "`helper` is private to `ui.num`: mark it `pub`",
    );
    rejects(
        &[
            (
                "ui/num.dol",
                "module ui.other\npub fun f() -> i64 {\n  return 1\n}\n",
            ),
            ("app.dol", "module app\nuse ui.num.{ f }\n"),
        ],
        "declares `module ui.other`, but is imported as `ui.num`",
    );
    rejects(
        &[
            ("ui/num.dol", NUM),
            (
                "app.dol",
                "module app\nuse ui.num.{ twice }\nfun twice() -> i64 {\n  return 0\n}\n",
            ),
        ],
        "`twice` is defined twice: rename the import with `as`",
    );
    rejects(
        &[
            ("ui/num.dol", NUM),
            ("app.dol", "module app\nuse ui.num.*\n"),
        ],
        "name each item",
    );
    rejects(
        &[("app.dol", "module app\nuse @univrs/ui.{ text }\n")],
        "registry imports cannot be resolved before MISSION64 G6",
    );
    rejects(
        &[
            ("ui/num.dol", "module ui.num\nsex var COUNT: i64 = 0\n"),
            ("app.dol", "module app\nuse ui.num.{ COUNT }\n"),
        ],
        "a module's state is reached through its functions",
    );
}

#[test]
fn import_cycles_are_errors() {
    rejects(
        &[
            (
                "a/x.dol",
                "module a.x\nuse a.y.{ g }\npub fun f() -> i64 {\n  return 1\n}\n",
            ),
            (
                "a/y.dol",
                "module a.y\nuse a.x.{ f }\npub fun g() -> i64 {\n  return 2\n}\n",
            ),
            ("app.dol", "module app\nuse a.x.{ f }\n"),
        ],
        "import cycle: a.x -> a.y -> a.x",
    );
}

#[test]
fn a_file_without_use_is_unchanged() {
    let dir = tree(&[(
        "app.dol",
        "module app\nfun main() -> i64 {\n  return 9\n}\n",
    )]);
    let src = std::fs::read_to_string(dir.join("app.dol")).unwrap();
    assert_eq!(
        resolve_file(&dir.join("app.dol")).unwrap(),
        metadol::parse_dol_file(&src).unwrap()
    );
}

const HARMONY: &str = "module music.harmony @ 0.1.0\n\
pub gen Ratio {\n    num: i64\n    den: i64\n}\n\
docs {\n    Two frequencies compared, num:den.\n}\n\
pub trait music.harmony {\n\
    fun same(a: Ratio, b: Ratio) -> bool {\n        return a.num * b.den == b.num * a.den\n    }\n\
    fun stack(a: Ratio, b: Ratio) -> Ratio {\n        return Ratio { num: a.num * b.num, den: a.den * b.den }\n    }\n\
    fun octave() -> Ratio {\n        return Ratio { num: 2, den: 1 }\n    }\n\
    law fifth_and_fourth_make_an_octave() {\n        same(stack(Ratio { num: 3, den: 2 }, Ratio { num: 4, den: 3 }), octave())\n    }\n\
}\n\
docs {\n    Intervals add by multiplying.\n}\n";

/// ADR-015 amendment: a library may hold a `pub trait`; its `fun`s are
/// imported like module functions (with the trait functions and `gen`s they
/// use), and its laws are not merged into the world.
#[test]
fn imports_the_funs_of_a_library_trait() {
    let dir = tree(&[
        ("music/harmony.dol", HARMONY),
        (
            "app.dol",
            "module app\nuse music.harmony.{ Ratio, same, stack }\n\
             fun main() -> i64 {\n  let r = stack(Ratio { num: 3, den: 2 }, Ratio { num: 4, den: 3 })\n  if same(r, Ratio { num: 2, den: 1 }) {\n    return 1\n  }\n  return 0\n}\n",
        ),
    ]);
    assert_eq!(main_i64(&dir.join("app.dol")), 1);
    let file = resolve_file(&dir.join("app.dol")).unwrap();
    let names: Vec<&str> = file.declarations.iter().map(|d| d.name()).collect();
    assert!(names.contains(&"music::harmony::same"), "{names:?}");
    assert!(!names.iter().any(|n| n.ends_with("octave")), "{names:?}");
    assert!(
        !file
            .declarations
            .iter()
            .any(|d| matches!(d, metadol::ast::Declaration::Trait(_))),
        "the trait and its laws stay in the library"
    );
}

/// ADR-015 amendment: the funs of a private trait serve the module but are
/// not importable; a library trait holds `fun`s and `law`s only, is not
/// generic, and shares one namespace with the module's other items.
#[test]
fn library_trait_errors() {
    let private = HARMONY.replace("pub trait", "trait");
    rejects(
        &[
            ("music/harmony.dol", &private),
            ("app.dol", "module app\nuse music.harmony.{ same }\n"),
        ],
        "`same` is private to `music.harmony`",
    );
    let clash = format!("{HARMONY}pub fun same(x: i64) -> i64 {{\n    return x\n}}\n");
    rejects(
        &[
            ("music/harmony.dol", &clash),
            ("app.dol", "module app\nuse music.harmony.{ same }\n"),
        ],
        "`same` is defined twice in the module",
    );
    let generic = "module music.box\npub trait music.box<T> {\n    fun id(x: T) -> T {\n        return x\n    }\n}\ndocs {\n    A box.\n}\n";
    rejects(
        &[
            ("music/box.dol", generic),
            ("app.dol", "module app\nuse music.box.{ id }\n"),
        ],
        "a generic trait cannot be imported yet",
    );
    let rule = "module music.law\nrule music.positive {\n    holds {\n        1 > 0\n    }\n}\ndocs {\n    Always.\n}\n";
    rejects(
        &[
            ("music/law.dol", rule),
            ("app.dol", "module app\nuse music.law.{ x }\n"),
        ],
        "holds functions, constants, `gen`s, `sex var`s and traits only",
    );
}

/// Every `.dol` file under `worlds/lib`, by path relative to it.
fn lib_bundle() -> HashMap<String, String> {
    fn walk(root: &Path, dir: &Path, out: &mut HashMap<String, String>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(root, &p, out);
            } else if p.extension().is_some_and(|x| x == "dol") {
                let rel = p.strip_prefix(root).unwrap();
                let key = rel
                    .iter()
                    .map(|c| c.to_str().unwrap())
                    .collect::<Vec<_>>()
                    .join("/");
                out.insert(key, std::fs::read_to_string(&p).unwrap());
            }
        }
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("worlds/lib");
    let mut out = HashMap::new();
    walk(&root, &root, &mut out);
    out
}

/// For the browser compiler: `use` resolves against a bundle of sources
/// held in memory, keyed by path (`ui/frame.dol`), and gives exactly what
/// resolving the same files on disk gives.
#[test]
fn resolves_from_memory_like_from_disk() {
    let entry = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("worlds/apps/checklist.dol");
    let from_disk = compile(&entry).unwrap();
    let source = std::fs::read_to_string(&entry).unwrap();
    let file = resolve_source("checklist.dol", &source, &lib_bundle()).unwrap();
    let from_memory = WasmCompiler::new().compile_file(&file).unwrap();
    assert_eq!(from_memory, from_disk);
}

#[test]
fn memory_bundle_errors() {
    let bundle = |files: &[(&str, &str)]| -> HashMap<String, String> {
        files
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    let err = |files: &[(&str, &str)], app: &str| -> String {
        resolve_source("app.dol", app, &bundle(files))
            .unwrap_err()
            .message
    };
    let e = err(&[], "module app\nuse ui.num.{ twice }\n");
    assert!(
        e.contains("app.dol:2") && e.contains("unknown module `ui.num`"),
        "{e}"
    );
    assert!(e.contains("ui/num.dol"), "names the key it looked for: {e}");
    let e = err(
        &[("ui/num.dol", "module ui.other\n")],
        "module app\nuse ui.num.{ twice }\n",
    );
    assert!(e.contains("ui/num.dol declares `module ui.other`"), "{e}");
    // a bundled module works like one on disk
    let file = resolve_source(
        "app.dol",
        "module app\nuse ui.num.{ twice }\npub fun main() -> i64 {\n    return twice(21)\n}\n",
        &bundle(&[("ui/num.dol", NUM)]),
    )
    .unwrap();
    let wasm = WasmCompiler::new().compile_file(&file).unwrap();
    let mut m = WasmRuntime::new().unwrap().load(&wasm).unwrap();
    assert_eq!(m.call("main", &[]).unwrap()[0].i64().unwrap(), 42);
}
