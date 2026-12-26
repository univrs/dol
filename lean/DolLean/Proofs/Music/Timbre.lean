import DolLean.Gen.Music.Timbre

/-!
# Proofs of the timbre laws

Each theorem proves exactly the statement `dol` generated from
`worlds/lib/music/timbre.dol` (`DolLean.Gen.Music.Timbre`).
-/

namespace Music.Timbre

private theorem div_le (k : UInt64) : 1000 / k ≤ 1000 := by
  rw [UInt64.le_iff_toNat_le, UInt64.toNat_div]; exact Nat.div_le_self _ _

theorem a_sine_is_one_partial : a_sine_is_one_partial_stmt := by
  intro k hk; unfold weight sine; simp [hk]

theorem the_fundamental_is_full : the_fundamental_is_full_stmt := by
  intro t ht
  have h := UInt64.lt_iff_toNat_lt.mp ht
  have : t = 0 ∨ t = 1 ∨ t = 2 ∨ t = 3 := by
    simp only [UInt64.reduceToNat] at h
    rcases (by omega : t.toNat = 0 ∨ t.toNat = 1 ∨ t.toNat = 2 ∨ t.toNat = 3) with h|h|h|h
    · exact Or.inl (UInt64.toNat_inj.mp h)
    · exact Or.inr (Or.inl (UInt64.toNat_inj.mp h))
    · exact Or.inr (Or.inr (Or.inl (UInt64.toNat_inj.mp h)))
    · exact Or.inr (Or.inr (Or.inr (UInt64.toNat_inj.mp h)))
  rcases this with rfl|rfl|rfl|rfl <;> decide

theorem no_partial_is_louder_than_the_fundamental :
    no_partial_is_louder_than_the_fundamental_stmt := by
  intro t k
  unfold weight
  dsimp only
  repeat' split
  all_goals first | decide | exact div_le _

theorem a_square_has_only_odd_partials : a_square_has_only_odd_partials_stmt := by
  intro k hk; unfold weight square; simp [hk]

theorem noise_has_no_partials : noise_has_no_partials_stmt := by
  intro k; unfold weight noise; simp

end Music.Timbre
