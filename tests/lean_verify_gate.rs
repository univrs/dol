//! `dol-check --verify` (roadmap L4): the Lean gate fails on an added
//! `sorry`, an added axiom, a law changed so its proof no longer fits, and a
//! law with no proof; it passes on the committed credit escrow proofs.
//!
//! The Lean cases need a Lean toolchain (elan, see lean/README.md); CI's Rust
//! jobs have none, so they are ignored there and run with `--ignored`. CI's
//! Lean job checks the committed proofs and the gate's own fixtures.
#![cfg(feature = "cli")]

use std::path::Path;
use std::process::Command;

const ESCROW: &str = "examples/traits/credit.escrow.dol";
const PROOFS: &str = "lean/DolLean/Proofs/Credit/Escrow.lean";

/// A scratch copy of the Lean project and the escrow source, changed by
/// `edit`, then `dol-check --verify` on it. Returns (passed, output).
fn verify_with(edit: impl FnOnce(&Path)) -> (bool, String) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let copy = Command::new("cp")
        .args(["-r", "lean", root.to_str().unwrap()])
        .status()
        .expect("cp");
    assert!(copy.success());
    std::fs::create_dir_all(root.join("examples/traits")).unwrap();
    std::fs::copy(ESCROW, root.join(ESCROW)).unwrap();
    edit(root);
    let out = Command::new(env!("CARGO_BIN_EXE_dol-check"))
        .args(["--verify", ESCROW])
        .current_dir(root)
        .output()
        .expect("run dol-check");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

fn replace(path: &Path, from: &str, to: &str) {
    let s = std::fs::read_to_string(path).unwrap();
    assert!(s.contains(from), "{from} not in {}", path.display());
    std::fs::write(path, s.replacen(from, to, 1)).unwrap();
}

#[test]
#[ignore = "needs a Lean toolchain (elan); run with --ignored"]
fn the_escrow_laws_are_proved() {
    let (ok, out) = verify_with(|_| {});
    assert!(ok, "{out}");
    // escrow's 8 laws, and the `worlds/lib` libraries' proved in the same build
    for law in [
        "Credit.Escrow.reserve_conserves",
        "Credit.Escrow.funded_never_changes",
    ] {
        assert!(out.contains(&format!("✓ {law} proves")), "{out}");
    }
    assert!(out.contains("0 problem(s)"), "{out}");
}

#[test]
#[ignore = "needs a Lean toolchain (elan); run with --ignored"]
fn an_added_sorry_fails() {
    let (ok, out) = verify_with(|root| replace(&root.join(PROOFS), "  · exact h", "  · sorry"));
    assert!(!ok, "{out}");
    assert!(out.contains("sorryAx"), "{out}");
}

#[test]
#[ignore = "needs a Lean toolchain (elan); run with --ignored"]
fn an_added_axiom_fails() {
    let (ok, out) = verify_with(|root| {
        let p = root.join(PROOFS);
        let mut s = std::fs::read_to_string(&p).unwrap();
        s.push_str("\naxiom cheat : False\ntheorem Credit.Escrow.extra : 1 = 2 := cheat.elim\n");
        std::fs::write(p, s).unwrap();
    });
    assert!(!ok, "{out}");
    assert!(out.contains("depends on cheat"), "{out}");
}

#[test]
#[ignore = "needs a Lean toolchain (elan); run with --ignored"]
fn a_law_changed_under_its_proof_fails() {
    // `<` instead of `<=` is false (reserving 0 changes nothing), and the
    // proof of the old statement no longer fits the new one.
    let (ok, out) = verify_with(|root| {
        replace(
            &root.join(ESCROW),
            "reserve(e, n).spendable <= e.spendable",
            "reserve(e, n).spendable < e.spendable",
        )
    });
    assert!(!ok, "{out}");
}

#[test]
#[ignore = "needs a Lean toolchain (elan); run with --ignored"]
fn a_law_with_no_proof_fails() {
    let (ok, out) = verify_with(|root| {
        replace(
            &root.join(ESCROW),
            "    law reserve_never_overdraws",
            "    law commit_never_overdraws(e: Escrow, n: u64) {\n        commit(e, n).reserved <= e.reserved\n    }\n\n    law reserve_never_overdraws",
        )
    });
    assert!(!ok, "{out}");
    assert!(out.contains("commit_never_overdraws_stmt is open"), "{out}");
}

/// Needs no Lean: a file that cannot be translated is not verified, and the
/// reason is printed.
#[test]
fn an_untranslatable_file_is_not_verified() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("half.dol");
    std::fs::write(
        &file,
        "trait t.half {\n    fun half(x: u64, y: u64) -> u64 {\n        return x / y\n    }\n\n    law l(x: u64, y: u64) {\n        half(x, y) <= x\n    }\n}\n\ndocs {\n    Halving.\n}\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dol-check"))
        .arg("--verify")
        .arg(&file)
        .arg("--lean-dir")
        .arg(dir.path().join("no-lean-here"))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(text.contains("division"), "{text}");
    assert!(text.contains("not verified"), "{text}");
}
