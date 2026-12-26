import DolLean.Gen.Music.Rhythm

/-!
# Proofs of the rhythm laws

Each theorem proves exactly the statement `dol` generated from
`worlds/lib/music/rhythm.dol` (`DolLean.Gen.Music.Rhythm`), which imports
`music.harmony`'s `Ratio`: rhythm and pitch share one value.
-/

namespace Music.Rhythm

private theorem add_ge_iff (a b : UInt64) : a + b ≥ a ↔ a.toNat + b.toNat < 2 ^ 64 := by
  have ha := a.toNat_lt; have hb := b.toNat_lt
  simp only [GE.ge, UInt64.le_iff_toNat_le, UInt64.toNat_add, Nat.reducePow] at *
  omega

theorem silence_has_no_beat : silence_has_no_beat_stmt := by
  intro p t h; unfold beat; simp [h]

/-- Adding one period keeps the remainder, while nothing wraps. -/
private theorem mod_add_period (x P : UInt64) (h : x.toNat + P.toNat < 2 ^ 64) :
    (x + P) % P = x % P := by
  apply UInt64.toNat_inj.mp
  simp only [UInt64.toNat_mod, UInt64.toNat_add, Nat.reducePow] at *
  rw [Nat.mod_eq_of_lt h, Nat.add_mod_right]

theorem a_beat_returns : a_beat_returns_stmt := by
  intro p t h
  unfold fits at h
  simp only [decide_eq_true_eq, add_ge_iff, UInt64.toNat_add, Nat.reducePow] at h
  have hx : (t + p.offset).toNat + p.period.toNat < 2 ^ 64 := by
    simpa [UInt64.toNat_add] using h.2
  unfold beat
  split
  · rfl
  · rw [show t + p.period + p.offset = t + p.offset + p.period by grind, mod_add_period _ _ hx]

theorem the_voices_meet_on_the_downbeat : the_voices_meet_on_the_downbeat_stmt := by
  intro r bar ⟨⟨hn, hd⟩, hb⟩
  have hb0 : bar ≠ 0 := by intro h0; rw [h0] at hb; exact absurd hb (by decide)
  unfold lead follow onset
  simp [hb0, hn, hd]

theorem a_three_two_bar_has_three_and_two_onsets :
    a_three_two_bar_has_three_and_two_onsets_stmt := by
  unfold a_three_two_bar_has_three_and_two_onsets_stmt; decide

end Music.Rhythm
