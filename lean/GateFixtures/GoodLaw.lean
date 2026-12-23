/-! Gate fixture: a law statement and the theorem that proves it. -/
namespace GateFixtures.GoodLaw
def twice (x : UInt8) : UInt8 := x + x
def twice_comm_stmt : Prop := ∀ (x : UInt8), twice x = x + x
theorem twice_comm : twice_comm_stmt := fun _ => rfl
end GateFixtures.GoodLaw
