import DolLean.Gen.Principle.Motion

/-!
# Proofs of Life (Principle 1)

Each theorem proves exactly the statement `dol` generated from
`worlds/lib/principle/motion.dol` (`DolLean.Gen.Principle.Motion`);
`scripts/CheckLaws.lean` checks that binding. `at` divides only by a
nonzero period (the generator translates `%` only under that guard), and
the proofs move to `Nat` with `toNat` where `fits` says nothing wraps.
-/

namespace Principle.Motion

/-- `a + b` does not wrap exactly when the real sum is below 2^64. -/
private theorem add_ge_iff (a b : UInt64) : a + b ≥ a ↔ a.toNat + b.toNat < 2 ^ 64 := by
  have ha := a.toNat_lt; have hb := b.toNat_lt
  simp only [GE.ge, UInt64.le_iff_toNat_le, UInt64.toNat_add, Nat.reducePow] at *
  omega

/-- `fits c t` is the real `start + t + period` being below 2^64. -/
private theorem fits_iff (c : Cycle) (t : UInt64) :
    fits c t = true ↔ c.start.toNat + t.toNat + c.period.toNat < 2 ^ 64 := by
  unfold fits
  have := c.start.toNat_lt; have := t.toNat_lt; have := c.period.toNat_lt
  simp only [decide_eq_true_eq, add_ge_iff, UInt64.toNat_add, Nat.reducePow] at *
  omega

theorem a_cycle_stays_in_its_period : a_cycle_stays_in_its_period_stmt := by
  intro c t h
  unfold «at»
  split
  · rename_i h0; rw [h0] at h; exact absurd h (by decide)
  · exact UInt64.mod_lt _ h

theorem no_period_is_rest : no_period_is_rest_stmt := by
  intro c t h
  unfold «at»
  simp [h]

theorem a_cycle_returns : a_cycle_returns_stmt := by
  intro c t h
  rw [fits_iff] at h
  unfold «at»
  split
  · rfl
  · apply UInt64.toNat_inj.mp
    have := c.start.toNat_lt; have := t.toNat_lt; have := c.period.toNat_lt
    simp only [UInt64.toNat_mod, UInt64.toNat_add, Nat.reducePow]
    rw [Nat.mod_eq_of_lt (a := t.toNat + c.period.toNat) (by omega),
      Nat.mod_eq_of_lt (a := c.start.toNat + (t.toNat + c.period.toNat)) (by omega),
      Nat.mod_eq_of_lt (a := c.start.toNat + t.toNat) (by omega),
      ← Nat.add_assoc, Nat.add_mod_right]

theorem life_keeps_moving : life_keeps_moving_stmt := by
  intro c t ⟨hp, h⟩
  rw [fits_iff] at h
  unfold «at»
  split
  · rename_i h0; rw [h0] at hp; exact absurd hp (by decide)
  · intro heq
    have hp' : 1 < c.period.toNat := by
      rw [GT.gt, UInt64.lt_iff_toNat_lt] at hp; simpa using hp
    have := c.start.toNat_lt; have := t.toNat_lt
    have hn := congrArg UInt64.toNat heq
    simp only [UInt64.toNat_mod, UInt64.toNat_add, Nat.reducePow, UInt64.toNat_one] at hn
    rw [Nat.mod_eq_of_lt (a := t.toNat + 1) (by omega),
      Nat.mod_eq_of_lt (a := c.start.toNat + (t.toNat + 1)) (by omega),
      Nat.mod_eq_of_lt (a := c.start.toNat + t.toNat) (by omega),
      ← Nat.add_assoc, Nat.add_mod] at hn
    have hr := Nat.mod_lt (c.start.toNat + t.toNat) (by omega : 0 < c.period.toNat)
    have h1 : 1 % c.period.toNat = 1 := Nat.mod_eq_of_lt hp'
    rw [h1] at hn
    by_cases hlt : (c.start.toNat + t.toNat) % c.period.toNat + 1 < c.period.toNat
    · rw [Nat.mod_eq_of_lt hlt] at hn; omega
    · have he : (c.start.toNat + t.toNat) % c.period.toNat + 1 = c.period.toNat := by omega
      rw [he, Nat.mod_self] at hn; omega

/-- The `fits` hypothesis is needed: when `start + t + period` wraps,
the phase need not come back after one period. -/
theorem a_cycle_can_skip_without_fits :
    ¬ ∀ (c : Cycle) (t : UInt64), «at» c (t + c.period) = «at» c t := by
  intro h
  have := h ⟨3, 0⟩ 18446744073709551614
  revert this; decide

end Principle.Motion
