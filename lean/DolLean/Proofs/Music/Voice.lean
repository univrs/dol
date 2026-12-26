import DolLean.Gen.Music.Voice

/-!
# Proofs of the voice laws

Each theorem proves exactly the statement `dol` generated from
`worlds/lib/music/voice.dol` (`DolLean.Gen.Music.Voice`). A clamped note
is always inside the sound ABI's ranges (RFC 0010 §4).
-/

namespace Music.Voice

private theorem within_ge (x lo hi : UInt64) (h : lo ≤ hi) : within x lo hi ≥ lo := by
  unfold within; split
  · exact UInt64.le_refl _
  · split
    · exact h
    · exact UInt64.not_lt.mp ‹_›

private theorem within_le (x lo hi : UInt64) (h : lo ≤ hi) : within x lo hi ≤ hi := by
  unfold within; split
  · exact h
  · split
    · exact UInt64.le_refl _
    · exact UInt64.not_lt.mp ‹_›

private theorem within_id (x lo hi : UInt64) (h1 : lo ≤ x) (h2 : x ≤ hi) : within x lo hi = x := by
  unfold within
  have : ¬ x < lo := UInt64.not_lt.mpr h1
  have : ¬ x > hi := UInt64.not_lt.mpr h2
  simp [*]

theorem a_clamped_note_is_valid : a_clamped_note_is_valid_stmt := by
  intro n t
  unfold valid
  apply decide_eq_true
  simp only [clamp]
  have z : (0 : UInt64) ≤ t := UInt64.zero_le
  refine ⟨⟨⟨⟨⟨⟨?_, ?_⟩, ?_⟩, ?_⟩, ?_⟩, ?_⟩, ?_⟩
  · exact within_le _ _ _ (by decide)
  · exact within_ge _ _ _ (by decide)
  · exact within_le _ _ _ (by decide)
  · exact within_le _ _ _ z
  · exact within_ge _ _ _ (by decide)
  · exact within_le _ _ _ (by decide)
  · exact within_le _ _ _ (by decide)

theorem a_valid_note_is_unchanged : a_valid_note_is_unchanged_stmt := by
  intro n t h
  simp only [valid, decide_eq_true_eq] at h
  obtain ⟨⟨⟨⟨⟨⟨hv, hp1⟩, hp2⟩, ho⟩, hl1⟩, hl2⟩, hd⟩ := h
  simp only [clamp]
  refine ⟨⟨⟨⟨?_, ?_⟩, ?_⟩, ?_⟩, ?_⟩
  · exact within_id _ _ _ hp1 hp2
  · exact within_id _ _ _ (UInt64.zero_le) ho
  · exact within_id _ _ _ hl1 hl2
  · exact within_id _ _ _ (UInt64.zero_le) hd
  · exact within_id _ _ _ (UInt64.zero_le) hv

end Music.Voice
