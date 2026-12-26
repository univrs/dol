import DolLean.Gen.Play.Frame

/-!
# Proofs of the frame of the Play

Each theorem proves exactly the statement `dol` generated from
`worlds/lib/play/frame.dol` (`DolLean.Gen.Play.Frame`);
`scripts/CheckLaws.lean` checks that binding. The narrative only grows:
Acts are counted in order, never removed, and never reordered.
-/

namespace Play.Frame

theorem the_narrative_only_grows : the_narrative_only_grows_stmt := by
  intro n a h
  have h' : n.acts < n.acts + 1 := of_decide_eq_true h
  unfold record
  split
  · exact UInt64.le_refl _
  · exact UInt64.le_of_lt h'

theorem time_runs_forward : time_runs_forward_stmt := by
  intro n a
  unfold record
  split
  · exact UInt64.le_refl _
  · rename_i h; exact UInt64.not_lt.mp h

theorem an_admitted_act_is_counted : an_admitted_act_is_counted_stmt := by
  intro n a h
  have h' : a.tick ≥ n.last_tick := of_decide_eq_true h
  unfold record
  split
  · rename_i hl; exact absurd h' (UInt64.not_le.mpr hl)
  · rfl

theorem the_past_is_not_rewritten : the_past_is_not_rewritten_stmt := by
  intro n a h
  have h' : ¬ a.tick ≥ n.last_tick := of_decide_eq_false h
  unfold record
  split
  · exact ⟨rfl, rfl⟩
  · rename_i hl; exact absurd (UInt64.not_lt.mp hl) h'

end Play.Frame
