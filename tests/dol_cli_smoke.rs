//! Smoke tests for the `dol` binary (requires the `vudo` feature; named
//! `vudo` up to dol 0.8.5).
//!
//! Guards against the binary silently failing to compile (e.g. a new
//! `EvalResult` variant not handled in the REPL loop).
#![cfg(feature = "vudo")]

use std::process::{Command, Stdio};

fn dol() -> Command {
    Command::new(env!("CARGO_BIN_EXE_dol"))
}

#[test]
fn dol_help_lists_subcommands() {
    let out = dol().arg("--help").output().expect("run dol --help");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    for sub in ["run", "compile", "check", "repl"] {
        assert!(stdout.contains(sub), "missing subcommand {sub}: {stdout}");
    }
}

#[test]
fn dol_repl_exits_cleanly_on_eof() {
    let out = dol()
        .arg("repl")
        .stdin(Stdio::null())
        .output()
        .expect("run dol repl");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}
