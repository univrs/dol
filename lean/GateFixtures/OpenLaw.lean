/-! Gate fixture: a law statement with no proof. CheckLaws must reject it. -/
namespace GateFixtures.OpenLaw
def never_proved_stmt : Prop := ∀ (x : UInt8), x + 0 = x
end GateFixtures.OpenLaw
