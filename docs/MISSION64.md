# DOL-064 --- The 64-Line Challenge

> Freeze the language. Prove the execution. Earn the expansion.

**Status:** Proposed mission --- ready for maintainer approval\
**Date:** 2026-12-24\
**Scope:** DOL compiler, VUDO runtime, Nexus Commons\
**Decision:** Freeze feature expansion and prioritize an end-to-end executable application.\
**Reference:** https://github.com/anomalyco/blood · https://github.com/univrs/dol

## 1. Mission and rationale

Blood demonstrates a compact interactive checklist through `blood run ui.checklist.main`. DOL must demonstrate an equally approachable path from semantic intent to a working application, without abandoning ontology-first design.

The mission is to deliver a checklist authored in no more than 64 lines of DOL application source, compiled to executable WebAssembly, rendered interactively by VUDO, and governed by an executable publication invariant. After this core milestone, demonstrate persistence, portable identity, synchronization and evolution through the wider ecosystem.

**The first victory is a working application, not a new language feature.**

## 2. Freeze decision

At kickoff, record exact commits, compiler version, runtime version, ABI revision, toolchain and dependency lockfiles in `mission.lock.md`. The previously discussed DOL v0.9.0 is a candidate baseline, not a verified current checkout.

  --------------------------------------------------------------------------------------------------------
  Surface                               Policy during mission
  ------------------------------------- ------------------------------------------------------------------
  Grammar and keywords                  Frozen; no speculative syntax

  Type and effect systems               Frozen; correctness fixes only

  HIR/IR and compiler targets           Preserve existing contracts; repair lowering defects

  World kernel and memory model         Freeze documented contracts; fix violations

  Host ABI                              Freeze existing signatures and semantics; exceptions require ADR

  VUDO rendering                        Implement missing behavior within existing contracts

  Nexus networking                      No stack replacement; only mission-blocking fixes

  New products and unrelated examples   Deferred
  --------------------------------------------------------------------------------------------------------

A freeze does not mean freezing defects. Every exception requires a minimal reproduction, evidence that existing mechanisms cannot satisfy the acceptance test, alternatives considered, a compatibility assessment, a bounded patch and regression tests. Maintainer approval precedes contract changes. No new compiler backend, language construct or networking stack is authorized by this mission.

## 3. Reference application

The checklist displays four named items, completion toggles, a completed-item count and a Publish action. Publish is enabled only when every item is complete. Successful publication is visible and durable; after publication, checklist edits are rejected unless a separately specified revision workflow exists (out of scope).

State: checklist identity, stable item identities, labels, completion flags, publication status and schema version. Events: toggle item, publish. Derived state: completed count and eligibility. Rendering must derive from authoritative state rather than maintain a competing copy.

### Executable laws

-   L1: Item identifiers are unique within a checklist.
-   L2: Completed count equals the number of completed items.
-   L3: Publication requires a nonempty checklist with all items completed.
-   L4: Published checklists cannot be mutated by toggle events.
-   L5: Rejected events do not change authoritative state or emit publication effects.
-   L6: Duplicate publication requests cannot create duplicate publication effects.

The publication guard must be enforced at the authoritative transition boundary, not merely by disabling a button. Test direct calls and malformed events as well as UI interaction.

## 4. The line-count contract

Count all physical lines of authored application-specific DOL source, including comments, blank lines, documentation and application-specific imported DOL modules. Count a final unterminated line. Use normal repository formatting; no minification, generated source masquerading as authored code, or moving checklist-specific behavior into host code or libraries.

Generic runtime, renderer, reusable libraries, tests, build scripts and generated artifacts are excluded from the 64-line budget but disclosed separately. A reusable abstraction must not embed checklist-specific state or publication policy. Report authored DOL lines, application-specific non-DOL lines, generic dependencies and generated output independently. Target zero application-specific non-DOL execution logic. A functional result exceeding 64 lines is valuable progress, not a passed challenge.

## 5. Architecture and ownership

``` mermaid
flowchart TD
    A[checklist.dol: identity, state, behavior, laws] --> B[DOL compiler and validation]
    B --> C[WASM artifact and manifest]
    C --> D[VUDO capability-bound execution]
    D --> E[Generic GPU renderer and input]
    D --> F[Host persistence]
    D --> G[Nexus Commons: optional later gates]
```

DOL owns application semantics. VUDO owns execution, capabilities, input, rendering and host interfaces. Nexus owns Commons discovery and transport, not application semantics. Keep the private platform tier outside this mission. Use existing signed Spirit and content-addressed publication mechanisms where supported; distinguish artifact hash from persistent instance identity.

## 6. Milestones and exit gates

  -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
  Gate                    Deliverable                                                          Required evidence
  ----------------------- -------------------------------------------------------------------- ----------------------------------------------------------------------------------------------------------------------
  G0 Baseline             Pinned toolchain, Blood reference inspection, capability inventory   Reproducible baseline build; list unsupported features and exact blockers

  G1 Semantics            `checklist.dol` and transition tests                                 Compiler accepts source; L1--L6 pass positive and negative tests

  G2 Execution            WASM artifact                                                        Valid module runs in VUDO; host imports match documented ABI; no unauthorized capabilities

  G3 Interaction          GPU-rendered checklist                                               All toggles, count and Publish work; invalid direct publish rejected; source budget passes

  G4 Persistence          Durable instance state                                               Restart restores exact committed state; crash/retry does not duplicate publication

  G5 Distribution         Two-node synchronized checklist                                      Concurrent toggles converge under documented policy; partition/reconnect tests pass; publication invariant preserved

  G6 Portability          Signed Spirit summoned by hash                                       Second node verifies artifact and runs it; instance restoration separately demonstrated; tampered artifact rejected

  G7 Evolution            Add an optional item metadata field                                  Existing identities, completion and publication status survive migration; incompatible changes rejected

  G8 Release              Reproducible demo and verification report                            All applicable gates pass on pinned commits; clean checkout instructions and evidence published
  -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------

**Core challenge:** G0--G3. **Differentiation:** G4--G7. **Mission completion:** G8 after all gates. Do not delay the core demo for distributed features. Do not claim distributed correctness from a local demo.

### Distributed correctness contract

For G5, select and document the consistency model before implementation. A safe initial option is one authoritative writer per instance with fenced ownership and replicated read state; reject or queue mutations when authority is unavailable. Do not claim multi-writer offline publication. If using CRDTs for draft toggles, define conflict resolution and a coordinated publication boundary so a concurrent uncheck cannot invalidate a committed publication. Test replay, duplicate delivery, stale epochs, partitions and reconnection. Do not confuse content-addressed code distribution with live state migration.

## 7. Developer experience

Desired interface (illustrative, not a claim about current CLI support):

``` sh
dol check checklist.dol
dol compile checklist.dol
dol run checklist.dol
```

Use the actual supported CLI at G0 and document exact commands. Prefer a thin existing-tool orchestration script over adding a new CLI feature. Aim for one documented command from a prepared checkout to launch the demo. No hand-editing generated WASM or Rust to make the application work.

## 8. Immediate execution backlog

  -----------------------------------------------------------------------------------------------------------------------------
  Priority                Work item                                                                   Owner role
  ----------------------- --------------------------------------------------------------------------- -------------------------
  P0                      Pin DOL/VUDO/Nexus commits; inspect Blood example and record actual scope   Mission lead

  P0                      Inventory parser, checker, lowering, WASM, input and rendering support      Compiler/runtime owners

  P0                      Write executable acceptance tests before implementation                     Verification owner

  P0                      Author minimal DOL checklist using existing constructs                      DOL owner

  P0                      Compile and execute state transitions headlessly                            Compiler/runtime owners

  P0                      Connect generic VUDO input and renderer; record line count                  Runtime owner

  P1                      Add durable state and crash/replay tests                                    Runtime owner

  P1                      Define consistency policy and run two-node tests                            Nexus owner

  P1                      Verify signed publication, summon and migration                             Runtime/Nexus owners

  P1                      Add schema evolution test and release evidence                              DOL/verification owners
  -----------------------------------------------------------------------------------------------------------------------------

Roles are proposed, not assigned to named people. Start with G0 and G1; defer P1 implementation until the core demo passes. No calendar commitment is implied before baseline discovery.

## 9. Verification and release evidence

For every gate record commit hashes, exact commands, environment, expected result, actual result and artifact/log paths. Report PASS, FAIL, BLOCKED or NOT RUN; never substitute design intent for execution evidence. Test invalid publication, repeated publication, unknown item ID, empty checklist, post-publication toggle, malformed host input, unauthorized imports, restart and (later) distributed failure cases. Record build time, launch time, source size and WASM size as observations, not performance promises.

Suggested repository layout (adapt to existing conventions):

``` text
examples/checklist/
  checklist.dol
  README.md
  tests/
  evidence/
docs/missions/
  DOL-064.md
  mission.lock.md
```

Release a short demo video, source listing, reproducible commands, test report, line-count report and known limitations. No marketing claim of Blood parity beyond the verified checklist workflow.

## 10. Stop conditions and governance

If the application cannot be expressed using the frozen language, stop at the smallest failing example. Classify the blocker as specification ambiguity, compiler defect, missing runtime capability or genuinely missing language expressiveness. Fix the smallest layer that owns the problem. Record exceptions in ADRs. Do not redesign the language to escape a failing test.

Mission lead reviews gates in order and approves exceptions. Agents may implement the how; maintainers retain authority over the whether. Keep unrelated roadmap items in a deferred backlog. Resume feature expansion only after G8 or an explicit maintainer decision to revise or terminate the mission.

## 11. Definition of success

A developer can inspect a compact DOL source file, understand its identity, behavior and laws, run it as an interactive VUDO application and verify that invalid behavior is rejected. Subsequent gates demonstrate that the same semantic entity can persist, participate in the Commons, be summoned elsewhere and evolve without losing its identity or violating its laws.

Blood is the practical developer-experience reference, not a dependency or a competitor to defeat. DOL earns its larger ambition through a small working artifact.

**Ontos → Deon → Lion & Swan:** define what exists, enforce what must hold, then build worlds that live by those contracts.

------------------------------------------------------------------------

**Approval:** Pending maintainer approval. This document proposes the freeze; it does not modify repositories, establish a verified compiler baseline or certify any existing implementation. All gates are initially NOT RUN.
