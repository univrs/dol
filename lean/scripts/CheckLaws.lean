import Lean

/-!
Statement binding for DOL laws (roadmap L4; Lean plan L2.1).

`dol` generates each law as `def <law>_stmt : Prop`. Its proof is a separate,
hand-written `theorem <law> : <law>_stmt` in the same namespace. This checks,
for every such statement under a root module (default `DolLean`), that the
theorem exists and proves exactly that statement. Lean's kernel then
guarantees the proof is about the generated statement; no text is compared.
`CheckAxioms.lean` separately rejects `sorry` and non-standard axioms.

Extra arguments name modules that must be part of the root's build, so a
generated module that nothing imports cannot pass unseen.

Usage: `lake env lean --run scripts/CheckLaws.lean [Root] [RequiredModule ...]`
-/
open Lean

unsafe def main (args : List String) : IO UInt32 := do
  let root := (args.headD "DolLean").toName
  let required := (args.drop 1).map String.toName
  initSearchPath (← findSysroot)
  let env ← importModules #[{ module := root }] {} (trustLevel := 0)
  let mut bad := 0
  for m in required do
    unless env.header.moduleNames.contains m do
      IO.eprintln s!"✗ module {m} is not imported by {root}: its laws would not be checked"
      bad := bad + 1
  let mut proved := 0
  for (name, ci) in env.constants.toList do
    let some idx := env.getModuleIdxFor? name | continue
    let modName := env.header.moduleNames[idx.toNat]!
    unless root.isPrefixOf modName do continue
    let .str pre last := name | continue
    unless last.endsWith "_stmt" do continue
    unless ci.type == .sort .zero do continue
    let law := Name.str pre (String.ofList (last.toList.take (last.length - 5)))
    match env.find? law with
    | some (.thmInfo t) =>
      if t.type == .const name [] then
        IO.println s!"✓ {law} proves {name}"
        proved := proved + 1
      else
        IO.eprintln s!"✗ {law} does not prove {name}: it states something else"
        bad := bad + 1
    | some _ =>
      IO.eprintln s!"✗ {law} is not a theorem"
      bad := bad + 1
    | none =>
      IO.eprintln s!"✗ {name} is open: no theorem {law}"
      bad := bad + 1
  IO.println s!"{proved} law(s) proved under {root}: {bad} problem(s)"
  return if bad == 0 then 0 else 1
