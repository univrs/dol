import DolLean.Gen.Music.Emotion

/-!
# Proofs of the emotion laws

Each theorem proves exactly the statement `dol` generated from
`worlds/lib/music/emotion.dol` (`DolLean.Gen.Music.Emotion`). The arithmetic
is `Int64`; its `/` truncates toward zero, as WASM's `div_s` does. The
profile laws are closed statements, decided by evaluation.
-/

namespace Music.Emotion

theorem valence_decides_the_mode : valence_decides_the_mode_stmt := by
  intro a v
  simp only [cues, bounded]
  split
  · rename_i h; simp only [decide_eq_decide]
    rw [Int64.lt_iff_toInt_lt] at h
    simp only [ge_iff_le, Int64.le_iff_toInt_le] at *
    constructor <;> intro <;> simp_all <;> omega
  · split
    · rename_i _ h; simp only [decide_eq_decide]
      rw [GT.gt, Int64.lt_iff_toInt_lt] at h
      simp only [ge_iff_le, Int64.le_iff_toInt_le] at *
      constructor <;> intro <;> simp_all <;> omega
    · rfl

theorem joy_is_faster_louder_and_higher_than_sadness :
    joy_is_faster_louder_and_higher_than_sadness_stmt := by
  unfold joy_is_faster_louder_and_higher_than_sadness_stmt; decide

theorem joy_and_tenderness_are_major_sadness_anger_and_fear_minor :
    joy_and_tenderness_are_major_sadness_anger_and_fear_minor_stmt := by
  unfold joy_and_tenderness_are_major_sadness_anger_and_fear_minor_stmt; decide

theorem anger_attacks_harder_than_tenderness : anger_attacks_harder_than_tenderness_stmt := by
  unfold anger_attacks_harder_than_tenderness_stmt; decide

theorem joy_is_bright_tenderness_warm_sadness_dull_anger_harsh :
    joy_is_bright_tenderness_warm_sadness_dull_anger_harsh_stmt := by
  unfold joy_is_bright_tenderness_warm_sadness_dull_anger_harsh_stmt; decide

theorem the_cues_never_leave_their_range : the_cues_never_leave_their_range_stmt := by
  unfold the_cues_never_leave_their_range_stmt; decide

end Music.Emotion
