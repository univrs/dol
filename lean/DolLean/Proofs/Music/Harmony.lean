import DolLean.Gen.Music.Harmony

/-!
# Proofs of the harmony laws

Each theorem proves exactly the statement `dol` generated from
`worlds/lib/music/harmony.dol` (`DolLean.Gen.Music.Harmony`);
`scripts/CheckLaws.lean` checks that binding. Ratios compare by
cross-multiplying in `UInt64`, wrapping as in WASM. The laws hold as
stated even under wrapping, because multiplication mod 2^64 is still
commutative and associative; `grind` decides them as ring identities.
-/

namespace Music.Harmony

theorem same_is_reflexive : same_is_reflexive_stmt := by
  intro a; simp [same]

theorem same_is_symmetric : same_is_symmetric_stmt := by
  intro a b h; simp only [same, decide_eq_true_eq] at *; exact h.symm

theorem stacking_order_is_free : stacking_order_is_free_stmt := by
  intro a b; simp only [same, stack]; grind

theorem unison_adds_nothing : unison_adds_nothing_stmt := by
  intro a; simp only [same, stack, unison]; grind

theorem octaves_are_doublings : octaves_are_doublings_stmt := by
  intro a; simp only [same, stack, octave, octave_up]; grind

theorem fifth_and_fourth_make_an_octave : fifth_and_fourth_make_an_octave_stmt := by
  show same (stack fifth fourth) octave = true; decide

theorem major_and_minor_thirds_make_a_fifth : major_and_minor_thirds_make_a_fifth_stmt := by
  show same (stack major_third minor_third) fifth = true; decide

theorem unison_keeps_the_pitch : unison_keeps_the_pitch_stmt := by
  intro b; simp [pitch_mhz, unison]

/-- `same` is not transitive on every pair of numbers: `0 : 0` is "the
same" as any ratio, so 1:1 ~ 0:0 ~ 2:1 while 1:1 ≁ 2:1. Transitivity needs
nonzero denominators and cross products that fit, as the library's docs
say; it is not a law of the library. -/
theorem same_needs_fits_to_be_transitive :
    ¬ ∀ (a b c : Ratio), same a b = true → same b c = true → same a c = true := by
  intro h
  have := h ⟨1, 1⟩ ⟨0, 0⟩ ⟨2, 1⟩ (by decide) (by decide)
  revert this; decide

end Music.Harmony
