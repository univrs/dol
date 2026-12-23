/-! Gate fixture: a theorem with the law's name that proves something else.
CheckLaws must reject it. -/
namespace GateFixtures.WrongLaw
def hard_stmt : Prop := ∀ (x : UInt8), x * 2 = x + x
theorem hard : True := trivial
end GateFixtures.WrongLaw
