//! Roadmap step L11: every crate under `crates/` is built by a CI job or is
//! gone. The dol-* crates form the `crates/` workspace, and a CI job tests it.

use std::path::Path;

const WORKSPACE: &str = include_str!("../crates/Cargo.toml");
const CI: &str = include_str!("../.github/workflows/ci.yml");

#[test]
fn every_crate_under_crates_is_a_workspace_member() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates");
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(&root).unwrap() {
        let path = entry.unwrap().path();
        if path.join("Cargo.toml").exists() {
            let name = path.file_name().unwrap().to_str().unwrap().to_string();
            if !WORKSPACE.contains(&format!("\"{name}\"")) {
                missing.push(name);
            }
        }
    }
    assert!(missing.is_empty(), "not in crates/Cargo.toml: {missing:?}");
}

/// The text of each job in ci.yml (a job starts at a two-space header line).
fn jobs() -> Vec<String> {
    let mut jobs: Vec<String> = Vec::new();
    for line in CI.lines() {
        let header = line.starts_with("  ") && !line.starts_with("   ") && line.ends_with(':');
        if header {
            jobs.push(String::new());
        }
        if let Some(job) = jobs.last_mut() {
            job.push_str(line);
            job.push('\n');
        }
    }
    jobs
}

#[test]
fn ci_tests_the_crates_workspace() {
    let job = jobs()
        .into_iter()
        .find(|job| job.contains("working-directory: crates\n"))
        .expect("a ci.yml job with `working-directory: crates`");
    assert!(job.contains("cargo test --workspace"), "{job}");
}
