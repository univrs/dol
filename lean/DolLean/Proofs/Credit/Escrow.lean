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

theorem fund_conserves : fund_conserves_stmt := by
  intro e n h
  unfold fund; simp only; rw [← h]; grind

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

/-! ## No balance ever wraps

`fits e` says the real (unbounded) total `spendable + reserved + consumed`
is below 2^64, written in `UInt64` as "no addition in it wrapped". Each
operation keeps it, so from an account that starts fitting, no reachable
state overflows, and the conservation laws above hold as real equalities,
not only modulo 2^64. The proofs move to `Nat` with `toNat`; the statements
stay in `UInt64`. -/

/-- `a + b` does not wrap exactly when the real sum is below 2^64. -/
theorem add_ge_iff (a b : UInt64) : a + b ≥ a ↔ a.toNat + b.toNat < 2 ^ 64 := by
  have ha := a.toNat_lt; have hb := b.toNat_lt
  simp only [GE.ge, UInt64.le_iff_toNat_le, UInt64.toNat_add, Nat.reducePow] at *
  omega

/-- `fits e` is the real total being below 2^64. -/
theorem fits_iff (e : Escrow) :
    fits e = true ↔ e.spendable.toNat + e.reserved.toNat + e.consumed.toNat < 2 ^ 64 := by
  unfold fits
  have := e.spendable.toNat_lt; have := e.reserved.toNat_lt; have := e.consumed.toNat_lt
  simp only [decide_eq_true_eq, add_ge_iff, UInt64.toNat_add, Nat.reducePow] at *
  omega

theorem total_never_overflows : total_never_overflows_stmt := by
  intro e n h
  rw [fits_iff] at h
  have := n.toNat_lt; have := e.spendable.toNat_lt; have := e.reserved.toNat_lt
  have := e.consumed.toNat_lt
  refine ⟨⟨?_, ?_⟩, ?_⟩
  · unfold reserve; split
    · rename_i hn; rw [fits_iff]
      simp only [UInt64.toNat_add, UInt64.toNat_sub_of_le _ _ hn, Nat.reducePow] at *
      rw [UInt64.le_iff_toNat_le] at hn; omega
    · rw [fits_iff]; exact h
  · unfold commit; split
    · rename_i hn; rw [fits_iff]
      simp only [UInt64.toNat_add, UInt64.toNat_sub_of_le _ _ hn, Nat.reducePow] at *
      rw [UInt64.le_iff_toNat_le] at hn; omega
    · rw [fits_iff]; exact h
  · unfold release; split
    · rename_i hn; rw [fits_iff]
      simp only [UInt64.toNat_add, UInt64.toNat_sub_of_le _ _ hn, Nat.reducePow] at *
      rw [UInt64.le_iff_toNat_le] at hn; omega
    · rw [fits_iff]; exact h

/-- Follows from the real total fitting: `reserved + n ≤ spendable + reserved`,
which is below 2^64. -/
theorem reserved_never_wraps : reserved_never_wraps_stmt := by
  intro e n h
  rw [fits_iff] at h
  refine ⟨⟨?_, ?_⟩, ?_⟩
  · unfold reserve; split
    · rename_i hn; simp only
      rw [add_ge_iff]; rw [UInt64.le_iff_toNat_le] at hn; omega
    · exact UInt64.le_refl _
  · unfold commit; split
    · rename_i hn; exact UInt64.sub_le hn
    · exact UInt64.le_refl _
  · unfold release; split
    · rename_i hn; exact UInt64.sub_le hn
    · exact UInt64.le_refl _

/-- The `fits` hypothesis is needed: without it `reserved` can wrap. An
account with `reserved` at the 64-bit maximum and one spendable credit
reserves it, and `reserved` wraps to 0. -/
theorem reserved_can_wrap_without_fits :
    ¬ ∀ (e : Escrow) (n : UInt64), (reserve e n).reserved ≥ e.reserved := by
  intro h
  have := h ⟨1, 18446744073709551615, 0, 0⟩ 1
  revert this; decide

/-- Funding has no limit yet, so it can wrap: funding the 64-bit maximum
into an account with one spendable credit leaves it with none, and
`funded` wraps the same way, so `fund_conserves` still holds and `fits`
cannot see it afterwards. A limit on `fund` will have to rule this out;
until then `total_never_overflows` covers reserve, commit and release only. -/
theorem fund_can_wrap :
    ¬ ∀ (e : Escrow) (n : UInt64), (fund e n).spendable ≥ e.spendable := by
  intro h
  have := h ⟨1, 0, 0, 1⟩ 18446744073709551615
  revert this; decide

end Credit.Escrow
