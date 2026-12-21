//! Roadmap step C1: one `vudo` command. `vudo` is the VUDO CLI in univrs/vudo;
//! this crate installs its own compile/run/check/repl tool as `dol`. Every run
//! record needs the compiler version, so the library exports it.

const MANIFEST: &str = include_str!("../Cargo.toml");

fn binary_names() -> Vec<String> {
    MANIFEST
        .split("[[bin]]")
        .skip(1)
        .filter_map(|section| {
            section
                .lines()
                .find_map(|l| l.trim().strip_prefix("name = "))
                .map(|n| n.trim_matches('"').to_string())
        })
        .collect()
}

#[test]
fn dol_installs_no_binary_named_vudo() {
    let names = binary_names();
    assert!(!names.iter().any(|n| n == "vudo"), "{names:?}");
    assert!(names.iter().any(|n| n == "dol"), "{names:?}");
}

#[test]
fn library_exports_its_version() {
    assert_eq!(metadol::VERSION, env!("CARGO_PKG_VERSION"));
}
