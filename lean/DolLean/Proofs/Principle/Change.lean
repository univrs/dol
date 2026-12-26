import DolLean.Gen.Principle.Change

/-!
# Proofs of Being (Principle 0)

Each theorem proves exactly the statement `dol` generated from
`worlds/lib/principle/change.dol` (`DolLean.Gen.Principle.Change`);
`scripts/CheckLaws.lean` checks that binding. The arithmetic is `UInt64`,
wrapping as in WASM, so "the past is kept" needs `fits`: a count of
changes at 2^64 − 1 would wrap to 0 on the next change.
-/

namespace Principle.Change

theorem the_past_is_kept : the_past_is_kept_stmt := by
  intro t to h
  have h' : t.changes < t.changes + 1 := of_decide_eq_true h
  unfold change
  split
  · exact UInt64.le_refl _
  · exact UInt64.le_of_lt h'

theorem rest_changes_nothing : rest_changes_nothing_stmt := by
  intro t
  unfold change
  simp

theorem a_change_is_counted : a_change_is_counted_stmt := by
  intro t to h
  unfold change
  simp [h]

/-- The `fits` hypothesis is needed: a thing that already changed
2^64 − 1 times wraps its count to 0 on the next change. -/
theorem the_past_wraps_without_fits :
    ¬ ∀ (t : Thing) (to : UInt64), (change t to).changes ≥ t.changes := by
  intro h
  have := h ⟨0, 18446744073709551615⟩ 1
  revert this; decide

end Principle.Change
