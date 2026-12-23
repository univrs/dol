#!/usr/bin/env bash
# DOL Lean verification gate (docs/design/DOL-LEAN4-ALIGNMENT.md, Phase L2).
#   scripts/verify.sh [Module ...] build DolLean, reject sorry / non-standard axioms,
#                                  and require every DOL law statement (`<law>_stmt`)
#                                  to be proved by its theorem `<law>`; each Module
#                                  named must be imported by DolLean
#   scripts/verify.sh --self-test  check that the gate rejects bad fixtures
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.elan/bin:$PATH"

gate() { lake env lean --run scripts/CheckAxioms.lean "$1"; }
laws() { lake env lean --run scripts/CheckLaws.lean "$@"; }

if [[ "${1:-}" == "--self-test" ]]; then
  lake build GateFixtures.Good GateFixtures.BadSorry GateFixtures.BadAxiom \
    GateFixtures.BadNativeDecide GateFixtures.BadImplementedBy GateFixtures.BadExtern \
    GateFixtures.GoodLaw GateFixtures.OpenLaw GateFixtures.WrongLaw >/dev/null 2>&1 || true
  fail=0
  gate GateFixtures.Good >/dev/null || { echo "✗ gate rejected a proved theorem"; fail=1; }
  if gate GateFixtures.BadSorry >/dev/null 2>&1; then echo "✗ gate accepted sorry"; fail=1; fi
  if gate GateFixtures.BadAxiom >/dev/null 2>&1; then echo "✗ gate accepted a custom axiom"; fail=1; fi
  if gate GateFixtures.BadNativeDecide >/dev/null 2>&1; then echo "✗ gate accepted native_decide"; fail=1; fi
  if gate GateFixtures.BadImplementedBy >/dev/null 2>&1; then echo "✗ gate accepted @[implemented_by]"; fail=1; fi
  if gate GateFixtures.BadExtern >/dev/null 2>&1; then echo "✗ gate accepted @[extern]"; fail=1; fi
  laws GateFixtures.GoodLaw >/dev/null || { echo "✗ gate rejected a proved law"; fail=1; }
  if laws GateFixtures.OpenLaw >/dev/null 2>&1; then echo "✗ gate accepted a law with no proof"; fail=1; fi
  if laws GateFixtures.WrongLaw >/dev/null 2>&1; then echo "✗ gate accepted a theorem that proves another statement"; fail=1; fi
  if laws GateFixtures.GoodLaw GateFixtures.NotImported >/dev/null 2>&1; then echo "✗ gate accepted a module that is not imported"; fail=1; fi
  [[ $fail == 0 ]] && echo "✓ gate self-test passed (accepts proofs; rejects sorry, custom axioms, native_decide, implemented_by, extern, open laws, wrong statements, unimported modules)"
  exit $fail
fi

lake build DolLean
gate DolLean
laws DolLean "$@"
