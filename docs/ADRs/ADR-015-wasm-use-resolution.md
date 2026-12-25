# ADR-015: The WASM compiler resolves `use`

| Field | Value |
|-------|-------|
| **Status** | Accepted 2026-12-24 (Amir); implemented in the use-resolution PR |
| **Date** | 2026-12-24 |
| **Deciders** | Amir (maintainer) |
| **Supersedes** | N/A |
| **Superseded by** | N/A |

## Context

`use` is already in the language: grammar.ebnf `use_decl`, `ast::UseDecl`, `parse_dol_file`, `dol-build`'s `resolve_modules` and the Rust generator's `resolve_import`. The WASM compiler ignores it. `compile_file` turns each `use` into the warning "`use X` has no effect: imports are not resolved when compiling to WASM" (`src/wasm/compiler.rs`). MISSION64 G3 needs it: `checklist.dol` imports the reusable `ui` library (`worlds/lib/ui/`, proposed in `docs/missions/DOL-064-g0-runtime.md` §4), whose lines sit outside the 64-line budget.

**Minimal reproduction:** `tests/mission64_g0.rs::use_imports_resolve_from_the_entry_directory` (ignored; needs `--features vudo` for the `dol` CLI). `app.dol` does `use ui.num.{ twice }` with `ui/num.dol` beside it. `dol compile app.dol` fails, because `twice` is unknown.

**Existing mechanisms cannot fix it:** the only way to share code today is to paste it into the app file. That would count it against the 64-line budget and is disallowed by MISSION64 §4.

### Options considered

| Option | Note |
|--------|------|
| **A. Resolve `use` in the WASM path, with the layout agreed with the VUDO session** | No new syntax; same spelling as `examples/` |
| B. A build script that concatenates files | Hides library code inside the app; no errors at the `use` line |
| C. A new `include` construct | New syntax: forbidden by the freeze |

## Decision

**Proposed: A.**

**Resolution:**
- `use a.b.{ x, y }` loads `a/b.dol`. That file's `module a.b` header must match the path, or it is an error.
- Imports are brace lists only; there is no `*`. `as` renames an import.
- Search order: the entry file's directory first, then `<repo>/worlds/lib`. There is no new CLI flag; neither `dol compile` nor `dol-build` has a library-path option today.

**Errors:**
- an unknown module or item is a compile error that names the `use` line;
- an import cycle is an error;
- one name defined twice is an error unless one copy is renamed with `as`;
- a registry path (`@univrs/…`) is an error saying it cannot be resolved before G6.

**Merging and tree shaking:** imported declarations are merged into the compile unit before tree shaking. So only what the app reaches is emitted and counted in the artifact.

## Compatibility

- A file whose `use` resolves now compiles the imported code.
- A file whose `use` does not resolve now fails instead of warning. Every committed world in the repo has no `use`, so they compile to the same bytes.
- The library API (`compile_file` on a parsed `DolFile`) is unchanged. Resolution needs a path, so it runs in a new path-based entry point that `dol compile` uses.

## Bounded patch

A resolver module (`src/wasm/modules.rs`):
- it reads and parses the imported files;
- it checks the header, the items and cycles;
- it merges the selected declarations, including what they in turn need from their own module.

`dol compile` calls it. No grammar, AST or ABI change.

## Regression tests

- The ignored acceptance test above, un-ignored by the patch.
- New negative tests for:
  - an unknown module;
  - an unknown item;
  - a header mismatch;
  - a cycle;
  - a duplicate name;
  - an `as` rename;
  - a registry path.
