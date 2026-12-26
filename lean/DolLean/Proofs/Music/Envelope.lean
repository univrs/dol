import DolLean.Gen.Music.Envelope

/-!
# Proofs of the envelope laws

Each theorem proves exactly the statement `dol` generated from
`worlds/lib/music/envelope.dol` (`DolLean.Gen.Music.Envelope`).
-/

namespace Music.Envelope

theorem a_sound_begins_in_silence : a_sound_begins_in_silence_stmt := by
  intro e held ⟨ha, hh⟩
  have ha0 : e.attack_us ≠ 0 := by intro h0; rw [h0] at ha; exact absurd ha (by decide)
  unfold level held_level
  simp [hh, ha, ha0]

theorem silence_after_the_release : silence_after_the_release_stmt := by
  intro e t held ⟨ht, hr⟩
  unfold level
  have : ¬ t < held := UInt64.not_lt.mpr ht
  simp [this, hr]

theorem the_sustain_holds : the_sustain_holds_stmt := by
  intro e t held ⟨⟨⟨hs, ht⟩, ha⟩, hd⟩
  unfold level held_level sustain_level
  have h1 : ¬ t < e.attack_us := UInt64.not_lt.mpr ha
  have h2 : ¬ t - e.attack_us < e.decay_us := UInt64.not_lt.mpr hd
  have h3 : ¬ e.sustain > 1000 := UInt64.not_lt.mpr hs
  simp [ht, h1, h2, h3]

theorem a_hard_attack_starts_full : a_hard_attack_starts_full_stmt := by
  intro e held ⟨⟨ha, hd⟩, hh⟩
  have hd0 : e.decay_us ≠ 0 := by intro h0; rw [h0] at hd; exact absurd hd (by decide)
  unfold level held_level
  simp [hh, ha, hd, hd0]

end Music.Envelope
