//! `use` resolution for the WASM path (ADR-015).
#![cfg(feature = "wasm")]

use metadol::wasm::modules::resolve_file;
use metadol::wasm::{WasmCompiler, WasmRuntime};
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
