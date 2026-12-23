import DolLean.Gen.Credit.Escrow

/-!
# Proofs of the credit escrow laws

Each theorem proves exactly the statement `dol` generated from
`examples/traits/credit.escrow.dol` (`DolLean.Gen.Credit.Escrow`);
`scripts/CheckLaws.lean` checks that binding. The arithmetic is `UInt64`,
wrapping as in WASM: conservation holds because wrapping addition and
subtraction still cancel, not because nothing overflows.
-/

namespace Credit.Escrow

theorem reserve_conserves : reserve_conserves_stmt := by
  intro e n h
  unfold reserve
  split
  · simp only; rw [← h]; grind
  · exact h

theorem commit_conserves : commit_conserves_stmt := by
  intro e n h
  unfold commit
  split
  · simp only; rw [← h]; grind
  · exact h

theorem release_conserves : release_conserves_stmt := by
  intro e n h
  unfold release
  split
  · simp only; rw [← h]; grind
  · exact h

theorem reserve_never_overdraws : reserve_never_overdraws_stmt := by
  intro e n
  unfold reserve
  split
  · rename_i hn; exact UInt64.sub_le hn
  · exact UInt64.le_refl _

theorem funded_never_changes : funded_never_changes_stmt := by
  intro e n
  refine ⟨⟨?_, ?_⟩, ?_⟩
  · unfold reserve; split <;> rfl
  · unfold commit; split <;> rfl
  · unfold release; split <;> rfl

end Credit.Escrow
