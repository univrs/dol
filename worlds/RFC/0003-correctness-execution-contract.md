> **RFC 0003** · Version 0.2.2 · Status: Draft (normative baseline) · Supersedes RFC 0002 (0.2.1)

I’ve structured 0.2.2 as a normative revision rather than another architectural brainstorm. It tightens the execution contract, makes fixed-point arithmetic the authoritative default until deterministic floating-point is proven, separates committed state from external effects, and establishes explicit freeze gates for the kernel, memory model, and host ABI.

The key distinction: the architecture can continue evolving, but the frozen contracts cannot silently change. New capabilities must be added through versioned extensions.

World Kernel & Multiverse Architecture

RFC 0.2.2 — Correctness and Execution Contract

Status: Draft — Proposed normative baseline
Version: 0.2.2
Date: 2026-12-05
Supersedes: RFC 0.2.1
Baseline compiler: DOL 0.8.3
Runtime target: VUDO WASM core-module ABI
Primary objective: Freeze the World Kernel, memory model, and host ABI before expanding the feature surface.

Normative language: MUST, MUST NOT, SHOULD, SHOULD NOT, and MAY are used as described in RFC 2119.

Implementation status:

* [0.8.3] — Confirmed in the tagged DOL 0.8.3 implementation, subject to the qualifications in this RFC.
* [PROPOSED] — New architecture or implementation requirement.
* [VERIFY] — Requires a Phase 0 test against the actual compiler, emitter, VM, or host.
* [FROZEN] — Normative contract that implementations MUST preserve once the corresponding freeze gate passes.

⸻

0. Executive Summary

RFC 0.2.2 establishes a correctness-first execution contract for a portable multiverse architecture built on DOL and VUDO.

The objective is not to build another game engine.

The objective is to establish a portable substrate in which independently authored worlds can be:

* Defined as DOL Spirits.
* Executed by a deterministic World Kernel.
* Hosted by independent physical and computational substrates.
* Identified through content-addressed definitions.
* Verified through snapshots and state hashes.
* Connected through portals.
* Distributed across independent nodes.
* Experienced through different clients without changing their declared semantics.

The core architectural principle is:

A Spirit defines a world. The World Kernel defines its lawful evolution. The host supplies the means of experiencing it. No host owns the world or silently redefines its semantics.

This revision resolves the most consequential ambiguities in RFC 0.2.1.

Area	RFC 0.2.2 decision
Kernel	Pure, transactional state-transition machine
Authoritative arithmetic	Fixed-point by default; deterministic floating point only after conformance
Execution	Explicit committed ticks, epochs, branches, and replay
System scheduling	Deterministic dependency graph and stable ordering
Memory	Separate persistent, simulation, and frame arenas
Allocation	No implicit or unbounded allocation after initialization
Rollback	Restore committed state and discard uncommitted effects
Host effects	Staged intents, executed only after commit
ABI	Stable core contract plus independently versioned capability extensions
Rendering	Presentation-only consumer of committed state
Physics	Kernel authority until an adapter passes conformance
Identity	Separate WorldId, InstanceId, SnapshotId, BranchId, and HostId
Distribution	Explicit authority boundaries between simulation, presence, definitions, and edits

The next implementation milestone is not another feature.

It is a verified, portable kernel.

⸻

1. Scope and Design Principles

1.1 Scope

This RFC specifies:

1. The World Kernel execution model.
2. Authoritative and presentation execution profiles.
3. Deterministic system scheduling.
4. Transactional tick semantics.
5. Snapshot, restore, replay, and state hashing.
6. Memory ownership, allocation, and layout.
7. The VUDO host ABI contract.
8. Capability negotiation and failure semantics.
9. World, instance, snapshot, and branch identity.
10. Conformance and freeze requirements.

It also establishes architectural boundaries for rendering, physics, identity, multiverse traversal, and distribution.

1.2 Non-goals

This RFC does not attempt to specify a complete:

* 3D rendering engine.
* Physics engine.
* Editor or authoring environment.
* Multiplayer game framework.
* Asset marketplace.
* Social identity system.
* Distributed database.
* Browser permission interface.
* General-purpose operating system.

These may be implemented above or alongside the World Kernel.

They MUST NOT become implicit dependencies of the authoritative kernel.

1.3 Architectural invariants

The following are normative.

I1 — Host independence

A valid world MUST be able to initialize, tick, snapshot, restore, and hash without a renderer, physics adapter, or network connection.

I2 — Semantic integrity

A host MUST NOT silently change the meaning of a world declaration, system, law, or execution profile.

I3 — Deterministic authority

An authoritative execution profile MUST define all inputs that can influence committed state.

I4 — Capability isolation

External effects MUST be mediated through explicitly granted capabilities.

I5 — Transactional execution

A failed tick MUST NOT partially commit authoritative state or publish uncommitted external effects.

I6 — Memory boundedness

A world MUST operate within an explicit memory budget.

I7 — Portable representation

Stable records MUST have documented binary layouts independent of compiler-internal gene representation.

I8 — Versioned evolution

Changes to kernel semantics, memory layouts, and ABI contracts MUST be versioned.

I9 — Local-first operation

A world MUST remain meaningful when network services are unavailable.

I10 — Verifiability

An independent implementation MUST be able to validate a world snapshot and reproduce its authoritative state hash.

⸻

2. Architecture

The architecture consists of five planes.

Plane	Responsibility	Principal implementation
1. Ontology and deontology	Defines entities, laws, relations, permissions, and world semantics	DOL
2. World execution	Executes state transitions and validates invariants	VUDO VM and World Kernel
3. Physical substrate	Supplies compute, storage, rendering, input, and physics	Host adapters
4. Identity and distribution	Establishes identity, signatures, discovery, and replication	VUDO, Mycelium, ENR
5. Experience and composition	Presents, authors, explores, and connects worlds	Browser, desktop, native, XR, and other clients

2.1 Execution boundary

The World Kernel is the authoritative center.

                    WORLD SPIRIT
                         |
                         v
                  WORLD KERNEL
             State transition and laws
                         |
             +-----------+-----------+
             |                       |
             v                       v
          INPUTS                 EFFECT INTENTS
             |                       |
             |                       v
             |                COMMIT BOUNDARY
             |                       |
             |                       v
             |                 HOST ADAPTERS
             |              /      |       \
             |             /       |        \
             v            v        v         v
        WORLD STATE   RENDER   PHYSICS   NETWORK
                         |
                         v
                    EXPERIENCE

The kernel consumes validated inputs and produces:

* A candidate authoritative state.
* A candidate state hash.
* A collection of staged effect intents.
* An execution result.

The host executes permitted external effects only after the authoritative transaction commits.

2.2 World Kernel responsibilities

The kernel MUST own:

* Entity identity and lifecycle.
* Component state.
* Resources.
* System scheduling.
* Event ordering.
* Authoritative time.
* Deterministic random state.
* Snapshot creation and restoration.
* State hashing.
* World invariants.
* Transaction boundaries.
* Effect-intent generation.

The kernel MUST NOT directly own:

* GPU resources.
* Browser or operating-system windows.
* Pointer lock.
* Network sockets.
* External storage.
* Physical device handles.
* Host-managed asset lifetimes.

These belong to host adapters.

⸻

3. World Execution Model

3.1 The World as a state-transition machine

The authoritative World Kernel is defined by:

S_{n+1}=F(S_n,I_n,C,R_n)

Where:

* S_n: last committed world state.
* I_n: validated, ordered input for logical tick n.
* C: immutable world configuration and execution profile.
* R_n: deterministic random state.
* F: the versioned World Kernel transition function.
* S_{n+1}: candidate next state.

The transition function also produces a set of effect intents:

F(S_n,I_n,C,R_n)=(S_{n+1},E_n,R_{n+1})

Where E_n is a staged set of external effects.

The kernel MUST NOT directly publish E_n while calculating the candidate state.

3.2 Transactional tick execution

Every authoritative tick follows this sequence:

1. BEGIN
2. Load last committed state
3. Validate and freeze tick inputs
4. Execute scheduled systems
5. Generate staged effect intents
6. Validate world invariants
7. Validate resource and fuel budgets
8. Calculate candidate state hash
9. COMMIT authoritative state
10. Publish permitted external effects
11. Record committed tick and execution epoch

If a failure occurs before step 9:

DISCARD candidate state
DISCARD staged effects
RESTORE last committed state
RECORD failure
APPLY recovery policy

A host MUST NOT publish an effect from an uncommitted tick.

3.3 External effect semantics

Effect intents MUST be classified.

Effect class	Example	Commit behavior
Presentation	Render a frame	Best-effort after commit
Device	Request pointer lock	Host-mediated
Storage	Persist a snapshot	Durable commit protocol
Network	Publish an event	Idempotent outbox
Identity	Request signature verification	Host-mediated result
Economic	Reserve or transfer credits	Separate authorization and transaction protocol

For effects that can be retried, each intent MUST have a stable identifier.

The host SHOULD maintain an effect outbox keyed by:

(InstanceId, BranchId, WorldTick, EffectSequence)

A retry MUST NOT cause duplicate execution where the underlying effect supports idempotency.

External effects that cannot be rolled back MUST NOT be performed inside the authoritative transition.

3.4 Tick, epoch, and branch

RFC 0.2.1 used a monotonic WorldTick while also allowing rollback. This revision separates logical time from runtime execution history.

Field	Meaning
WorldTick	Logical committed tick within a branch
ExecutionEpoch	Monotonically increasing execution attempt or recovery epoch
BranchId	Identity of a particular evolution branch
InstanceId	Identity of the running world instance

A replay MAY execute the same logical tick again.

The ExecutionEpoch MUST advance when a new recovery or replay attempt is recorded.

A BranchId MUST change when an operation creates a divergent authoritative history rather than restoring the same history.

3.5 Tick rate and frame loop

The initial authoritative profile uses:

* 60 Hz fixed timestep.
* dt=1/60 seconds.
* Frame-time clamp of 250 ms.
* Default maximum of four catch-up steps.
* Configurable catch-up limit.

The host frame loop is:

accumulator += min(frame_elapsed, 250ms)
while accumulator >= fixed_dt
  and steps < max_catchup_steps:
    execute_authoritative_tick()
    accumulator -= fixed_dt
    steps += 1
alpha = accumulator / fixed_dt
render_interpolated_state(alpha)

Presentation interpolation MUST NOT mutate authoritative state.

If the catch-up limit is reached, the host MUST follow a declared overload policy. It MUST NOT silently alter the authoritative tick duration.

⸻

4. Determinism and Arithmetic

4.1 Execution profiles

The architecture defines two initial profiles.

Profile A — Authoritative

Profile A controls state that must be reproducible and verifiable.

It MUST specify:

* Fixed simulation rate.
* Input ordering.
* Deterministic random algorithm.
* Arithmetic profile.
* System scheduling.
* State serialization.
* Hash algorithm.
* Resource limits.
* Physics authority.
* Execution profile version.

Profile A MUST NOT depend on wall-clock time, GPU output, network arrival order, or unrecorded host state.

Profile B — Presentation

Profile B controls non-authoritative experience.

It MAY use:

* f32 and f64.
* GPU operations.
* Interpolation.
* Prediction.
* Visual effects.
* Audio.
* Non-authoritative physics.
* Device-specific optimizations.

Profile B MUST NOT silently write presentation results into authoritative state.

Conversion from A to B is permitted and may incur computational cost.

Conversion from B to A MUST occur through an explicit, validated, quantized command or input.

4.2 Authoritative arithmetic policy

Decision: fixed-point arithmetic is the normative Profile A baseline.

DOL 0.8.3 has confirmed f32/f64 field layouts, but that does not establish deterministic arithmetic across all emitters and execution targets.

Therefore:

* Profile A MUST NOT depend on unverified floating-point behavior.
* Profile B MAY use ordinary floating-point arithmetic.
* A deterministic floating-point profile MAY be introduced after Phase 0 conformance.
* Passing a limited arithmetic test corpus does not automatically establish a general deterministic-float guarantee.

4.3 Initial fixed-point representations

The initial representation is:

Quantity	Representation	Intended use
Local position	Q16.16	Position within a sector
Sector coordinate	signed i64	Large-world spatial identity
World logical time	u64 ticks	Authoritative timeline
Rotation	normalized integer quaternion representation	Authoritative orientation
Scale	Q16.16	Authoritative transform scale
Input angles	quantized integer units	Player commands
Presentation transforms	f32/f64	Rendering and interpolation

For Q16.16:

x_{\text{real}}=\frac{x_{\text{integer}}}{2^{16}}

For authoritative rotation, the initial implementation SHOULD use four signed i32 components with a documented normalization and rounding algorithm. The exact encoding and normalization rules MUST be frozen by the transform conformance fixtures before Profile A rotation is considered interoperable.

Q32.32 MAY be introduced for quantities whose required range or precision exceeds Q16.16.

All arithmetic MUST specify:

* Overflow behavior.
* Division rounding.
* Negative-number rounding.
* Saturation behavior.
* Shift behavior.
* Normalization.
* Conversion behavior.

Undefined arithmetic behavior MUST NOT enter authoritative state.

4.4 Deterministic floating-point profile

A future DFS profile MAY be accepted only after all of the following are demonstrated:

1. NaN canonicalization is specified and enforced.
2. Relaxed SIMD is disabled.
3. FMA contraction behavior is controlled.
4. Subnormal and signed-zero behavior are specified.
5. Float-to-integer conversion is defined.
6. Transcendental operations use a pinned implementation.
7. Native, WASM, and VUDO outputs match bit-for-bit.
8. The conformance suite includes adversarial edge cases.

DFS MUST be separately versioned from the fixed-point profile.

⸻

5. Deterministic System Scheduling

5.1 System declarations

Every authoritative system MUST declare:

* Stable system identifier.
* Reads.
* Writes.
* Execution phase.
* Dependencies.
* Capability requirements.
* Determinism class.
* Resource budget.

5.2 Execution phases

The normative phase order is:

1. Input
2. PreSimulation
3. Simulation
4. Physics
5. PostSimulation
6. HierarchyPropagation
7. Snapshot
8. Presentation

Presentation systems are not authoritative and MUST NOT write to deterministic state.

5.3 Scheduling algorithm

Within each phase:

1. Construct a dependency graph.
2. Add explicit dependencies.
3. Detect conflicting read/write access.
4. Reject dependency cycles.
5. Calculate a deterministic topological order.
6. Break otherwise equivalent ordering ties using the stable system identifier.
7. Execute in that order.

Profile A MUST execute sequentially until parallel scheduling has a separately proven deterministic contract.

A scheduler MUST NOT rely on hash-map iteration order, memory addresses, thread scheduling, or compiler-dependent declaration order.

5.4 Entity iteration

Canonical entity order is ascending:

(EntityId.index, EntityId.generation)

The storage representation MAY change, but observable authoritative iteration order MUST remain stable.

⸻

6. Memory Model

6.1 DOL 0.8.3 constraints

The architecture must account for the following known limitations:

* The default heap ends at 65,536 bytes.
* Allocation returns zero when the heap is exhausted.
* The allocator does not automatically grow WASM memory.
* The allocator does not free individual allocations.
* The allocator lacks a complete 32-bit wraparound guard.
* Lists, tuples, closures, and other compiler-generated constructs may allocate implicitly.

These constraints make unrestricted per-tick and per-frame allocation unacceptable.

6.2 Three-arena model

The World Kernel uses three logically separate arenas.

Arena	Lifetime	Contents	Reset condition
Persistent	World or instance lifetime	Entities, components, resources, committed state	Explicit world destruction or controlled migration
Simulation	Tick lifetime	Candidate state, scratch data, temporary queries, staged effects	After tick commit or rollback
Frame	Render-frame lifetime	Render packet, interpolation data, presentation scratch	After host confirms packet consumption

Each arena MUST have:

* Base address.
* Capacity.
* Current cursor.
* Alignment policy.
* Overflow behavior.
* Ownership declaration.
* Lifetime boundary.

Arenas MUST NOT overlap.

6.3 Allocation contract

M5 — Normative memory rule

After initialization, Track B MUST NOT perform unbounded or implicit general-heap allocation during a tick or frame.

This includes allocations introduced by:

* List literals.
* Tuple construction.
* Capturing closures.
* Strings.
* Gene constructors.
* Temporary collections.
* Compiler-generated environments.

Any permitted allocation MUST be bounded, budgeted, and covered by a conformance test.

All hot-path buffers MUST be reserved during initialization or obtained from a correctly scoped arena.

6.4 No general heap rewind

A frame reset MUST NOT rewind the general heap pointer.

A reset operation is permitted only on a dedicated frame arena whose allocation boundary is independent of persistent and simulation memory.

host_frame_reset from RFC 0.2.1 is therefore removed from the stable host ABI.

If a frame-arena reset is required, it MUST be implemented as an arena-local operation, not a global heap rewind.

6.5 Arena failure semantics

If an arena cannot satisfy an allocation:

1. The allocator MUST return a defined failure.
2. The caller MUST NOT dereference a null or invalid pointer.
3. The current transaction MUST fail safely if authoritative state cannot be completed.
4. The runtime MUST report RESOURCE_LIMIT.
5. The last committed state MUST remain valid.

6.6 Memory budgeting

Every WorldManifest MUST declare:

* Initial WASM memory pages.
* Persistent arena capacity.
* Simulation arena capacity.
* Frame arena capacity.
* Maximum entities.
* Maximum components.
* Maximum staged effects.
* Maximum render items.
* Maximum lights.
* Maximum uploads per frame.
* Maximum fuel per tick.

The build process MUST verify that arena capacities fit inside the configured memory budget.

The Track B heap MUST be configured using the compiler’s supported build configuration and verified in generated WASM. The project MUST NOT assume that changing HEAP_END alone guarantees a correctly sized linear memory.

6.7 Allocation conformance

The memory suite MUST cover:

* Allocation at the exact limit.
* Allocation beyond the limit.
* Alignment boundaries.
* Integer overflow.
* Pointer wraparound.
* Null allocation handling.
* Arena reset isolation.
* Persistent pointer stability.
* Frame arena reuse.
* Simulation rollback.
* One-hour runtime allocation stability.

Acceptance criterion:

Track B linear memory and arena cursors MUST remain within their declared budgets over 216,000 frames, excluding explicitly permitted initialization and host-managed resource growth.

⸻

7. Stable Layout and Wire Records

7.1 Internal versus external layout

DOL gene layout is an implementation detail.

It MUST NOT be treated as a stable host ABI unless explicitly declared stable through a future compiler feature.

@layout(stable, v) remains a proposed DOL language feature.

Until it exists, stable records MUST be represented through manually specified wire formats and validated by conformance tests.

7.2 Confirmed layout facts

The following are reported for DOL 0.8.3:

Type	Size	Alignment
i32	4 B	4 B
i64	8 B	8 B
f32	4 B	4 B
f64	8 B	8 B
Enum	4 B	4 B
string / Vec / List / Option	4 B pointer	4 B
Nested gene	Inline	Own alignment
&Gene	4 B pointer	4 B

These are layout facts, not a guarantee that every corresponding expression, mutation, or runtime operation is supported by every emitter.

7.3 Stable wire-record requirements

Every stable record MUST specify:

* Record name.
* Version.
* Total size.
* Alignment.
* Field order.
* Field widths.
* Byte offsets.
* Endianness.
* Padding.
* Reserved fields.
* Validation rules.
* Maximum supported values.

All integer wire fields use little-endian encoding unless a protocol explicitly specifies otherwise.

Reserved bytes MUST be zero when encoded and MUST be validated when decoding.

Unknown major record versions MUST be rejected.

7.4 Interim byte containers

Until fixed-size arrays are supported:

* 32-byte opaque values MAY use four u64 limbs.
* 64-byte opaque values MAY use eight u64 limbs.
* Limb-to-byte ordering MUST be explicitly defined.
* Cryptographic implementations MUST consume the specified byte sequence, not host-native memory assumptions.

PublicKey MUST be treated as an opaque key container, not semantically as a digest.

⸻

8. Canonical World State and Snapshots

8.1 Canonical state

A WorldSnapshot MUST contain enough information to restore the complete authoritative state.

At minimum:

* WorldId.
* InstanceId.
* BranchId.
* WorldTick.
* ExecutionProfile identifier and version.
* Kernel version.
* Entity records.
* Component state.
* Authoritative resources.
* Deterministic random state.
* Required migration/version metadata.

Presentation-only state MUST be excluded.

8.2 Snapshot lifecycle

Snapshot creation follows:

Committed State
      |
      v
Canonical Serialization
      |
      v
Snapshot Bytes
      |
      v
Hash
      |
      v
Optional Signature
      |
      v
Persist / Replicate

A snapshot MUST represent a committed tick only.

8.3 Restore

Restore MUST:

1. Validate the snapshot format.
2. Validate world and execution-profile compatibility.
3. Validate the canonical representation.
4. Reconstruct authoritative state.
5. Recompute the state hash.
6. Compare the recomputed hash with the declared hash.
7. Commit the restored state only if validation succeeds.

A failed restore MUST NOT partially replace the current committed state.

8.4 State hash

The state hash MUST be calculated from canonical authoritative bytes.

The initial algorithm is SHA-256.

The hash input MUST include:

* Explicit format/version domain tag.
* World and instance identity as required by the snapshot format.
* Logical tick and branch identity.
* Canonical authoritative state.
* Deterministic random state.
* Execution profile identity.

The hash MUST exclude:

* GPU handles.
* Presentation transforms.
* Window dimensions.
* Pointer state.
* Host memory addresses.
* Network connection handles.
* Non-authoritative timestamps.

The exact byte sequence MUST be frozen through golden test vectors.

⸻

9. Identity and Canonicalization

9.1 Distinct identity types

A content-addressed definition and a running instance are not the same thing.

The following identities are normative:

Identity	Meaning
WorldId	Immutable authored world definition
InstanceId	One running or persisted instance
SnapshotId	One committed state snapshot
BranchId	One divergent evolution history
HostId	One execution host
EntityId	One entity within an instance

A portal MAY reference a WorldId, but traversal MUST resolve an InstanceId or an explicit instance-creation policy.

9.2 WorldId

WorldId is derived from a canonical manifest:

WorldId = SHA-256(domain_tag || 0x00 || canonical_manifest)

The domain tag MUST be fixed and versioned.

The manifest MUST exclude derived fields such as its own WorldId and signature.

The canonicalization specification MUST define treatment of:

* Unknown fields.
* Optional fields.
* Field ordering.
* Numeric values.
* Text encoding.
* Schema versions.
* Default values.

9.3 Canonical definitions

RFC 8949 deterministic CBOR is the proposed canonical representation for signed definitions.

The implementation MUST pin the exact deterministic encoding rules.

State snapshots use their separately specified fixed-layout canonical representation.

Definition canonicalization and state canonicalization MUST NOT be assumed to be the same format.

9.4 Signatures

The initial signature algorithm is Ed25519.

The proposed signing construction is:

Ed25519.Sign(private_key, SHA-256(domain_tag || 0x00 || canonical_bytes))

Each purpose MUST have a distinct domain tag, including:

* Manifest.
* Edit operation.
* Snapshot.
* Presence.
* Migration authorization.

A valid signature proves control of a key and integrity of signed bytes. It does not independently establish authorization.

Authorization MUST be evaluated separately.

⸻

10. Host ABI Contract

10.1 ABI design principles

The host ABI is the boundary between a portable World Kernel and a particular execution substrate.

It MUST be:

* Versioned.
* Explicit.
* Capability-gated.
* Memory-safe.
* Pointer-and-length based.
* Independent of host-native struct layout.
* Testable across native and browser implementations.

No ABI function may take or return floating-point parameters.

Floating-point values may appear inside documented linear-memory records.

10.2 Existing ABI compatibility

DOL 0.8.3 provides 16 existing imports in the vudo module.

They MUST remain compatible with existing 0.8.3 consumers.

#	Function	WASM signature
1	host_time_now	() -> i64
2	host_random_bytes	(i32, i32) -> i32
3	host_log	(i32, i32, i32) -> i32
4	host_storage_read	(i32, i32, i32, i32) -> i32
5	host_storage_write	(i32, i32, i32, i32) -> i32
6	host_storage_delete	(i32, i32) -> i32
7	host_network_connect	(i32, i32) -> i64
8	host_network_listen	(i32) -> i64
9	host_network_broadcast	(i32, i32) -> i64
10	host_network_recv	(i32, i32) -> i32
11	host_credit_balance	(i32) -> i64
12	host_credit_transfer	(i32, i32, i64) -> i32
13	host_credit_reserve	(i32, i64) -> i64
14	host_credit_release	(i64) -> i32
15	host_credit_consume	(i64) -> i32
16	host_credit_available	(i32) -> i64

The unit, monotonicity, and error behavior of host_time_now MUST be verified.

Existing imports MUST NOT be silently repurposed.

10.3 ABI versioning

New world-kernel capabilities MUST be exposed through a versioned import namespace:

vudo_world_v1

The legacy vudo namespace remains available for compatibility.

A future incompatible contract MUST use a new major namespace.

The initial world ABI is divided into capability families:

* world.time.v1
* world.input.v1
* world.render.v1
* world.physics.v1
* world.asset.v1
* world.storage.v1
* world.identity.v1
* world.network.v1

Each family is independently versioned.

10.4 Common function conventions

The following conventions apply:

Type	ABI representation
Pointer	i32
Length	i32
Handle	u32 carried as i32
Timestamp	i64
Status	i32
Record	Pointer plus explicit length
Floating-point field	Linear-memory record only

Pointer validation MUST check:

* Non-negative effective offset.
* Pointer and length range.
* Integer overflow.
* Linear-memory bounds.
* Required alignment.
* Record version.
* Record size.
* Output capacity.

The host MUST validate all guest-supplied memory ranges.

10.5 Status contract

The common status codes are:

Code	Name	Meaning
0	SUCCESS	Operation completed
-1	CAPABILITY_DENIED	Capability exists but is not granted
-2	INVALID_ARGUMENT	Invalid pointer, length, record, or argument
-3	RESOURCE_UNAVAILABLE	Host cannot currently provide the resource
-4	RESOURCE_LIMIT	Declared resource budget exceeded
-5	VERSION_MISMATCH	Unsupported ABI or record version
-6	INTERNAL_ERROR	Host-side failure
-7	STALE_HANDLE	Invalid or expired resource handle
-8	BUFFER_TOO_SMALL	Output capacity is insufficient
-9	OUT_OF_BOUNDS	Memory range is invalid
-10	NOT_FOUND	Requested object does not exist
+1	PENDING	Asynchronous operation has not completed

Function return values MUST distinguish status from result data.

A function MUST NOT use the same positive integer space for both arbitrary byte counts and status codes.

Where output is variable-length, the result MUST be written into a caller-supplied result record containing explicit status and length fields.

10.6 Initial world ABI surface

The following are proposed stable v1 contracts. Exact symbol spellings and generated signatures MUST be captured in the ABI source file and validated against the WASM linker.

Function	Purpose	Contract
host_capability_query	Discover capability state	Name/version input, structured result
host_time_monotonic_us	Monotonic host clock	Returns i64 microseconds
host_input_poll	Obtain input snapshot	Caller-owned output buffer and result record
host_pointer_lock	Request pointer lock	Enable flag and status
host_surface_info	Obtain surface dimensions	Versioned output record
host_gpu_create_mesh	Create mesh resource	Descriptor and output handle
host_gpu_create_texture	Create texture resource	Descriptor and output handle
host_gpu_create_material	Create material resource	Descriptor and output handle
host_gpu_destroy	Destroy host resource	Generation-tagged handle
host_gpu_submit	Submit render packet	Pointer and byte length
host_physics_move_character	Request movement result	Request and result records
host_physics_raycast	Request raycast result	Request and result records
host_asset_request	Begin asset retrieval	Content hash and request handle
host_asset_poll	Retrieve asset completion	Request handle and result record
host_world_fetch	Resolve world definition	WorldId and bounded output record
host_crypto_verify	Verify signature	Explicit key, context, message, and signature records

host_frame_reset is not part of the stable ABI.

host_asset_poll is required to complete the asynchronous asset contract.

The exact function signatures MUST be frozen in abi/vudo-world-v1.toml and generated or checked against:

* src/wasm/host_abi.rs
* VM linker.rs
* Browser vudo-host.ts
* Native host implementation
* ABI conformance tests

10.7 Asynchronous operations

An asynchronous request MUST return a request handle.

The request lifecycle is:

REQUESTED
    |
    v
PENDING
  /   \
 v     v
READY FAILED
  |
  v
CONSUMED

Handles MUST be generation-tagged.

A request MUST NOT remain permanently pending without a documented timeout or cancellation policy.

Completion results MUST be copied into guest-owned buffers with explicit lengths.

10.8 Resource handle lifetime

GPU, asset, and physics handles are host-managed.

A handle MUST include a generation or equivalent stale-reference protection.

The host MUST reject:

* Unknown handles.
* Destroyed handles.
* Handles from another VM instance.
* Handles from a different resource family.
* Handles whose generation no longer matches.

Handles MUST NOT be included in authoritative state hashes.

⸻

11. Capability Model

11.1 Capability states

Each capability has one of five states:

State	Meaning
Registered	Known to the ABI
Implemented	Host has an implementation
Granted	Guest may use it
Denied	Policy or user has rejected it
Unavailable	Host cannot provide it

The runtime MUST distinguish these states.

11.2 Capability failure behavior

A capability failure MUST NOT silently change world semantics.

Examples:

* Missing renderer: world continues ticking.
* Missing network: local-first operation continues.
* Missing pointer lock: alternative input remains available where supported.
* Missing physics adapter: authoritative kernel movement continues if the world profile permits it.
* Missing storage: persistence reports failure without pretending the snapshot was saved.

11.3 Capability changes

A host MAY change granted capabilities during execution.

However, capability changes MUST be delivered as explicit events at defined execution boundaries.

A capability change MUST NOT silently alter the behavior of a committed tick.

The WorldManifest MUST declare required and optional capabilities.

A world MUST fail validation before activation if it requires a capability that the host cannot supply.

⸻

12. Spatial and Transform Contract

12.1 Coordinate convention

The initial spatial convention follows glTF-compatible conventions:

* Right-handed coordinates.
* +Y up.
* Metres.
* Quaternion component order xyzw.
* Translation, rotation, scale composition.

The exact matrix convention and multiplication order MUST be fixed in the math conformance suite.

12.2 World position

The authoritative WorldPos representation is:

WorldPosA {
  sector_x: i64
  sector_y: i64
  sector_z: i64
  local_x: i32  // Q16.16
  local_y: i32  // Q16.16
  local_z: i32  // Q16.16
}

Sector edge length: 1,024 metres.

Local coordinates MUST be normalized to:

[-512 m, 512 m)

Normalization MUST use deterministic carry and borrow rules.

Boundary ties MUST be handled identically across implementations.

The presentation layer converts the authoritative position into camera-relative floating-point coordinates.

Sector deltas MUST be calculated in integer arithmetic before conversion to floating point.

12.3 Transform semantics

The transform contract MUST specify:

* Matrix storage order.
* Vector convention.
* Quaternion multiplication order.
* Parent-child composition.
* Normalization.
* Negative scale behavior.
* Interpolation.
* Camera-relative conversion.

Authoritative and presentation transforms MUST be distinguished.

A presentation transform MUST NOT overwrite an authoritative transform.

12.4 Hierarchy

Hierarchy edits MUST reject cycles.

The hierarchy MUST have a canonical parent-child representation.

Concurrent hierarchy edits MUST use a merge strategy that preserves acyclicity or explicitly rejects an invalid merged result.

⸻

13. Physics Contract

13.1 Authority

The World Kernel remains authoritative for Profile A movement and state.

A host physics engine is an adapter until it passes the required conformance tests.

13.2 Rapier

Rapier with a pinned release and enhanced-determinism, excluding SIMD and parallel features, is a deterministic candidate.

It MUST NOT be treated as authoritative merely because the feature is enabled.

It MUST pass:

* Cross-platform movement tests.
* Collision tests.
* Replay tests.
* Snapshot restoration tests.
* Boundary and contact tests.
* Identical-input state-hash tests.

Until then, Rapier results belong to Profile B or to a separately validated adapter profile.

13.3 Character controller

The initial controller MUST define:

* Gravity.
* Maximum slope.
* Step height.
* Ground detection.
* Jump impulse.
* Movement acceleration.
* Friction.
* Collision tolerance.
* Maximum movement distance per tick.

These parameters belong in the execution profile or world configuration.

They MUST NOT be hidden host defaults.

⸻

14. Rendering Contract

14.1 Separation

The Spirit declares what should be presented.

The host decides how to render it.

Rendering is not part of authoritative state evolution.

14.2 RenderPacket

RenderPacket v1 is a stable presentation record.

The initial proposed header contains:

version
flags
item_count
light_count
frame_id
camera_sector
view_matrix
projection_matrix
interpolation_alpha

Render items contain:

mesh_handle
material_handle
presentation_transform

The provisional sizes are:

* Header: 176 bytes.
* RenderItem: 48 bytes.

These sizes MUST be verified against an explicit offset and stride table before the format is frozen.

The final specification MUST define:

* Header size.
* Header alignment.
* Item offset.
* Item stride.
* Light offset.
* Light stride.
* Total packet size.
* Matrix storage order.
* Endianness.
* Reserved bytes.
* Maximum counts.
* Overflow validation.
* Host copy semantics.

The host MUST copy the guest packet before returning from host_gpu_submit.

It MUST NOT retain an unowned pointer into guest memory.

14.3 Rendering backends

The initial rendering stack is:

* wgpu.
* WebGPU as the preferred browser backend.
* WebGL2 as a lazy fallback.
* Native wgpu for desktop.

The baseline pipeline MUST NOT require compute shaders or indirect draws.

Rendering denial MUST NOT stop authoritative simulation.

⸻

15. World Identity and Evolution

15.1 Immutable definition versus mutable instance

A WorldId identifies an immutable authored definition.

A WorldId MUST NOT change because an instance advances, a participant joins, or a snapshot is created.

Mutable state belongs to InstanceId and SnapshotId.

15.2 World evolution

Source migration and state migration are separate operations.

DOL 0.8.3 source migration support does not establish executable state migration.

State migration remains proposed.

A state migration follows:

LOAD SNAPSHOT
    |
    v
VALIDATE SOURCE VERSION
    |
    v
EXECUTE PRIVILEGED MIGRATION
    |
    v
VALIDATE LAWS
    |
    v
CANONICALIZE STATE
    |
    v
RECOMPUTE HASH
    |
    v
COMMIT NEW SNAPSHOT

A migration MUST NOT overwrite the source snapshot.

The original state MUST remain recoverable until the migrated state has passed validation and committed successfully.

Migration requires an explicit world.migrate capability.

⸻

16. Multiverse and Portals

16.1 WorldGraph

WorldGraph describes world definitions and instances.

The initial lifecycle is:

DEFINED
   |
AVAILABLE
   |
VERIFIED
   |
LOADED
   |
ACTIVE
   |
SUSPENDED
   |
ARCHIVED

Verification failure is a distinct failure condition, not merely an unavailable state.

Every transition MUST specify:

* Preconditions.
* Required capabilities.
* Resource requirements.
* Failure behavior.
* Whether the transition is reversible.

An archived world MUST NOT be silently reactivated from an unverified snapshot.

16.2 World budgets

The initial client budget permits one Active world.

Loaded neighboring worlds MAY remain paused at their last committed snapshot.

Every loaded world MUST have independent:

* Memory budget.
* Fuel budget.
* Capability set.
* Snapshot identity.
* Instance identity.

16.3 Portal contract

The initial portal model supports rigid transforms only.

Scale MUST equal one.

A portal declares:

* Source WorldId.
* Destination WorldId.
* Source frame.
* Destination frame.
* Transform.
* Minimum clearance.
* Traversal policy.
* Destination resolution policy.

Portals MUST NOT inherit permissions.

Traversal MUST validate:

1. Destination definition.
2. Destination instance or creation policy.
3. Signature and integrity.
4. Capability requirements.
5. Destination availability.
6. Clearance.
7. Authorization.
8. Transfer of the traveler and permitted state.

A destination becoming unavailable during traversal MUST result in a defined failure or retry, never a partially completed transfer.

⸻

17. Distribution and Consistency

Different kinds of world information require different consistency models.

Data class	Consistency model
Authoritative simulation	Single authoritative host per instance
Player input	Ordered, validated, tick-indexed commands
Presence	Best-effort time-based updates
World definitions	Immutable content-addressed objects
Snapshots	Authoritative committed checkpoints
Collaborative edits	Typed CRDT or explicit conflict-resolution rules
Permissions	Signed authorization rules
Asset data	Content-addressed retrieval

17.1 Input

Authoritative input ordering is:

(WorldTick, PlayerKeyBytes, Sequence)

Input MUST be validated and frozen before the corresponding tick begins.

Late input MUST follow an explicit policy:

* Reject.
* Queue for a future tick.
* Roll back and replay, if rollback is supported by the execution profile.

17.2 Presence

Presence is non-authoritative.

PoseSnapshot updates MAY run at 10–20 Hz.

Clients MAY interpolate approximately 100 ms behind the latest observed state.

Presence MUST NOT directly overwrite authoritative player movement.

17.3 Collaborative edits

Edit operations use an envelope containing:

* Operation identifier.
* Author identity.
* Per-author counter.
* Causal dependencies.
* Typed merge rule.
* Signature.
* Replay protection window.

Supported merge rules MAY include:

* Last-write-wins register.
* Observed-remove set.
* Move tree.

Lamport or hybrid logical clock ordering is a tie-break, not a substitute for a merge rule.

Tombstones MUST NOT be garbage-collected until all required replicas acknowledge them or a documented retention policy supersedes that requirement.

CRDT semantics MUST NOT be applied indiscriminately to authoritative physics or simulation state.

17.4 Divergence recovery

When an instance detects a state-hash mismatch, the protocol MUST specify:

1. Which host is authoritative.
2. Whether the divergent node is paused.
3. Which snapshot is requested.
4. Whether replay is possible.
5. Whether the node can rejoin.
6. When the node must be rejected.

“Detected and repaired” is not a complete recovery protocol.

The initial implementation SHOULD request an authoritative snapshot and validate it before resuming.

⸻

18. Security and Isolation

Every world runs in its own VM instance.

The runtime MUST mediate every capability.

The manifest MUST declare:

* Memory limits.
* Fuel limits.
* Maximum entities.
* Maximum effects.
* Maximum uploads.
* Maximum render resources.
* Required capabilities.
* Optional capabilities.

Fuel SHOULD be budgeted separately for:

* Simulation.
* Snapshot and hashing.
* Migration.
* Presentation packet construction.

The runtime MUST validate every pointer, record length, handle, capability, and resource request.

A DOL law or declared invariant MUST NOT be treated as a substitute for runtime security enforcement.

A valid signature MUST NOT be treated as proof of authorization.

Untrusted Spirits MUST NOT receive unrestricted access to host resources.

⸻

19. DOL 0.8.3 Compiler and Emitter Contract

19.1 Actual emitter capabilities

DOL 0.8.3 contains a HIR-to-WASM function-body emitter with per-function AST fallback.

This is not a general replacement for the AST emitter.

The HIR path supports a limited set of constructs, including selected loops, lists, tuples, for-in-list operations, and closures.

The AST emitter has its own limitations.

A function MUST NOT be assumed to use HIR merely because the language construct appears in the supported list.

19.2 Emitter-path report

Every Track B build MUST produce an emitter report.

Example:

function                 emitter    reason
------------------------------------------------
kernel_tick              AST        gene context
integrate_transform      AST        field access
sort_entities            HIR        supported free function
build_render_packet      AST        host import

The build report MUST identify:

* Function name.
* Selected emitter.
* Fallback reason.
* Allocation behavior.
* Imported host functions.
* Any unsupported constructs.

19.3 Restricted hot paths

Until the relevant DOL features are verified:

* No implicit list allocation in hot paths.
* No capturing closures in hot paths.
* No element assignment relying on unsupported HIR behavior.
* No unsupported nested collection use.
* No assumption that typechecking proves numeric width correctness.

dol-check --typecheck is advisory.

Conformance tests MUST verify numeric widths, signedness, record layout, and host import compatibility.

19.4 Track A and Track B

Track A: DOL to Rust to WASM, with Rust-managed allocation and host adapters.

Track B: Direct DOL to WASM to VUDO.

Both tracks MUST consume the same conformance fixtures.

Track A and Track B MUST have independent phase-exit gates.

Track A progress MUST NOT be blocked solely by unfinished Track B compiler capabilities.

Track B MUST NOT be declared conformant until it passes the same behavioral contract.

⸻

20. Repository and ABI Source of Truth

The repository SHOULD adopt this structure:

worlds/
  RFC/
    0001-world-kernel.md
    0002-correctness-execution-contract.md
    ...
  manifest.toml
  abi/
    vudo-world-v1.toml
  src/
    kernel.dol
    entity.dol
    component.dol
    event.dol
    query.dol
    snapshot.dol
    hash.dol
    math.dol
    ecs.dol
    time.dol
    input.dol
    render.dol
    physics.dol
    player.dol
    terrain.dol
    identity.dol
    realm.dol
    net.dol
    host.dol
  host/
    web/
    native/
  conformance/
    arithmetic/
    value_layout/
    entity_identity/
    transform_math/
    deterministic_tick/
    system_schedule/
    world_snapshot/
    canonical_serialization/
    world_hash/
    law_evaluation/
    portal_math/
    capability_denial/
    memory_lifetime/
    heap_budget/
    abi/
    transactional_effects/
  examples/
    empty/
    cube/
    terrain/
    portal/
  bench/
    hash/
    ecs/
    fuel/
    heap/

20.1 ABI source of truth

abi/vudo-world-v1.toml is the authoritative ABI declaration.

It SHOULD generate or validate:

* Rust import declarations.
* VM linker registrations.
* Browser host declarations.
* Native host declarations.
* ABI documentation.
* Conformance test fixtures.

A change to one generated target MUST NOT silently diverge from the source specification.

⸻

21. Conformance Suite

Conformance is the mechanism by which this architecture becomes portable.

The same fixtures MUST be run against:

* Track A native.
* Track A WASM.
* Track B direct WASM.
* VUDO runtime.
* Browser host.
* Native host.

Not every host-specific capability test applies to every target, but the authoritative kernel fixtures MUST be shared.

21.1 Kernel tests

1. Empty world produces a stable initial hash.
2. 10,000 ticks produce the same authoritative hash.
3. System ordering is stable.
4. Entity iteration is canonical.
5. A dependency cycle is rejected.
6. A stale EntityId is rejected.
7. A failed tick leaves the last committed state unchanged.
8. Replaying from a snapshot produces the same final hash.
9. Random state restores exactly.
10. Presentation changes do not affect authoritative hashes.

21.2 Transaction tests

1. A staged network effect is not published before commit.
2. A failed tick discards staged effects.
3. Repeated effect delivery is idempotent where supported.
4. A host failure after commit does not roll back committed state.
5. Recovery records the execution epoch.
6. Replay does not duplicate committed external effects.

21.3 Memory tests

1. Exact-limit allocation.
2. Allocation overflow.
3. Alignment overflow.
4. Null allocation handling.
5. Frame arena reset isolation.
6. Simulation arena rollback.
7. Persistent state stability.
8. One-hour memory stability.
9. No hidden hot-path allocations.
10. Manifest budget enforcement.

21.4 ABI tests

1. Every import links correctly.
2. Every signature matches the ABI source.
3. Invalid pointers are rejected.
4. Invalid lengths are rejected.
5. Unsupported record versions are rejected.
6. Capability denial is distinguishable from unavailability.
7. Stale handles are rejected.
8. Asynchronous operations complete or fail according to contract.
9. Browser and native hosts return equivalent results for shared fixtures.
10. Host packet copying is verified.

21.5 Serialization and identity tests

1. Canonical definitions match golden vectors.
2. Snapshot bytes match golden vectors.
3. WorldId recomputes correctly.
4. SnapshotId recomputes correctly.
5. Signature verification succeeds.
6. One-bit modification fails verification.
7. Unknown major versions are rejected.
8. Padding and reserved bytes are validated.
9. Different host architectures produce identical canonical bytes.

⸻

22. Freeze Plan

This RFC introduces three explicit freeze gates.

A freeze is not merely a declaration in documentation. It is a contract backed by passing conformance tests.

22.1 Freeze A — World Kernel v1

The kernel freezes:

* Entity identity.
* Component lifecycle.
* System scheduling.
* Tick semantics.
* Transaction boundaries.
* Input ordering.
* Random-state behavior.
* Snapshot semantics.
* State-hash semantics.
* Authoritative/presentation separation.

Exit requirements:

* 10,000-tick reproducibility.
* Snapshot and replay equivalence.
* Deterministic scheduler.
* Transaction rollback tests.
* Golden state-hash vectors.
* No external effect published before commit.

After freeze, changes to these semantics require a new kernel major version or an explicitly compatible extension.

22.2 Freeze B — Memory Model v1

The memory model freezes:

* Arena ownership.
* Arena boundaries.
* Allocation rules.
* Alignment rules.
* Failure behavior.
* Stable wire-record conventions.
* Pointer and length validation.
* Packet lifetime semantics.

Exit requirements:

* No hidden unbounded allocation after initialization.
* One-hour Track B memory test.
* Allocation overflow tests.
* Arena isolation tests.
* Persistent state stability.
* Record-layout golden vectors.

After freeze, an implementation MAY optimize physical allocation internally, but MUST preserve the observable memory and lifetime contract.

22.3 Freeze C — Host ABI v1

The ABI freezes:

* Namespace.
* Function signatures.
* Status codes.
* Pointer/length semantics.
* Record headers.
* Handle lifetime.
* Capability states.
* Asynchronous operation semantics.
* Host packet-copy semantics.

Exit requirements:

* ABI source file complete.
* Generated or validated declarations.
* Browser and native conformance.
* All imports linked.
* Capability failure tests.
* Stale handle tests.
* Asynchronous completion tests.

After freeze, incompatible changes require a new ABI major version.

New capabilities MAY be added as versioned extension families without changing existing v1 semantics.

22.4 Freeze policy

Once all three gates pass:

1. The kernel v1 contract is frozen.
2. The memory v1 contract is frozen.
3. The host ABI v1 contract is frozen.
4. New features MUST use the frozen contracts.
5. Existing semantics MUST NOT be silently reinterpreted.
6. Incompatible changes require an explicit version transition.
7. Conformance tests become release gates.

This allows the platform to expand without turning every new feature into a potential kernel redesign.

⸻

23. Roadmap

The roadmap is now correctness-first.

Phase	Focus	Deliverable	Exit condition
P0	Verify DOL 0.8.3	Compiler, emitter, layout, allocator, ABI report	All assumptions recorded and critical failures understood
P1	Kernel	Pure state-transition machine	Kernel conformance suite passes
P2	Memory	Persistent, simulation, frame arenas	Memory conformance passes
P3	ABI	Versioned host boundary	Browser and native ABI tests pass
P4	Minimal presentation	Cube, camera, input	Presentation works without changing kernel hashes
P5	Spatial	Sectors, transforms, movement	Spatial conformance and jitter tests pass
P6	Identity and evolution	Canonical definitions, signatures, snapshots, migration	Export/verify/import equivalence
P7	Multiverse	WorldGraph and portals	Signed worlds resolve and traverse correctly
P8	Distribution	Authority, presence, edits, recovery	Divergence is detected and recovery is verified

Track A and Track B advance independently against shared fixtures.

The renderer is a demonstration of the substrate, not the measure of whether the substrate is correct.

⸻

24. Phase 0 Verification Checklist

Phase 0 MUST establish the actual capabilities of the tagged DOL 0.8.3 implementation.

1. Pin dol = "0.8.3" and record the exact source commit.
2. Record the tag date, crates.io publication timestamp, and docs.rs status separately.
3. Verify f32/f64 emission and arithmetic on both HIR and AST emitters.
4. Verify the actual emitter path for every hot function.
5. Test lists, tuples, closures, gene construction, and host imports.
6. Test allocator exhaustion and 32-bit overflow behavior.
7. Verify the configurable heap and initial memory-page configuration.
8. Verify host_time_now unit and monotonicity.
9. Compile and link the README-canonical host_log declaration.
10. Compile and link host_network_recv.
11. Prototype the init and frame export convention.
12. Measure fuel cost for a 60 Hz minimal tick.
13. Verify the proposed fixed-point arithmetic implementation.
14. Verify canonical byte ordering for limb-encoded cryptographic values.
15. Produce the first ABI conformance report.
16. Fix the docs.rs build so published documentation matches the release.

The phase MUST produce a machine-readable verification report.

⸻

25. Language and Compiler Requests to DOL

These requests are prioritized by their effect on the frozen architecture.

P0 — Required for efficient Track B implementation

* Dedicated region/frame arenas.
* Configurable heap end and memory sizing.
* Fixed-size arrays.
* HIR element assignment.
* Stable layout declaration.
* Exported entry points.
* Confirmed f32/f64 emission.
* Allocation failure safety.
* Width- and signedness-aware typechecking.

P1 — Required for broader language ergonomics

* Typed field access.
* Range iteration.
* Nested collections on HIR.
* String captures in closures.
* Canonical serialization support.
* Deterministic-profile lint.
* Executable state migration.

P2 — Future capabilities

* Law evaluation profiles.
* Deterministic execution annotations.
* Law-to-test generation.
* More advanced scheduler analysis.
* Compiler-generated conformance fixtures.

These requests MUST NOT be treated as prerequisites for implementing the initial kernel in Track A.

⸻

26. Open Decisions

The following are deliberately not frozen by RFC 0.2.2.

ID	Question	Required decision point
O1	Does DFS become a supported authoritative profile?	After arithmetic conformance
O2	Exact fixed-point quaternion encoding?	Before transform freeze
O3	Exact RenderPacket v1 offsets and strides?	Before presentation ABI freeze
O4	Final ABI function signatures?	Before ABI v1 freeze
O5	How are effect outboxes persisted and retried?	Before distribution phase
O6	Does Rapier qualify for authoritative use?	After cross-platform physics tests
O7	Which CRDT implementation and move-tree semantics?	Before collaborative editing
O8	What is the portal destination-instance policy?	Before multiverse traversal
O9	How are archived instances reactivated?	Before WorldGraph freeze
O10	What are the exact state-migration authorization rules?	Before migration implementation

No open decision may silently alter an already frozen contract.

⸻

27. Risk Register

Risk	Impact	Mitigation
DOL emitter limitations	High	Emitter-path reports and Track A fallback
Hidden heap allocation	High	Allocation instrumentation and arena model
Fixed-point implementation errors	High	Arithmetic golden vectors
Incomplete transaction semantics	High	Staged effects and commit tests
ABI drift	High	Single ABI source and conformance tests
Snapshot incompatibility	High	Canonical format and version validation
Nondeterministic system ordering	High	Stable dependency scheduler
Browser capability limitations	Medium	Explicit unavailable/denied semantics
Physics divergence	High	Kernel authority until adapter passes
Multiverse scope expansion	Medium	Freeze gates before feature expansion
Migration corruption	High	Immutable source snapshots and atomic commit

⸻

28. Final Architectural Decision

RFC 0.2.2 establishes the following priority:

Correctness before capability.

The initial objective is not to support every possible world, renderer, physics engine, network topology, or device.

It is to prove that a minimal world can be:

1. Authored as a DOL Spirit.
2. Initialized by the World Kernel.
3. Advanced through deterministic, committed ticks.
4. Snapshotted and restored.
5. Hashed and independently verified.
6. Executed under bounded memory and fuel.
7. Hosted without depending on a particular renderer or network.
8. Presented by different hosts without changing authoritative semantics.

Once that is proven, the same kernel can become the substrate for a much larger system.

The multiverse should grow by composition, not by continually changing the foundation.

One Spirit. One execution contract. Many hosts. Many worlds. No single host required.

⸻

Appendix A — Minimal Implementation Milestone

The first end-to-end implementation should contain only:

* One empty WorldManifest.
* One WorldId.
* One InstanceId.
* One authoritative execution profile.
* One EntityId.
* One minimal component.
* One deterministic system.
* One input record.
* One fixed-point arithmetic module.
* One committed tick.
* One snapshot.
* One state hash.
* One restore operation.
* One minimal host ABI implementation.

It should run headlessly.

It should produce the same final hash across the supported execution targets.

Only after that works should the project add the cube renderer.

Appendix B — Minimal Kernel Pseudocode

initialize(manifest):
    validate_manifest(manifest)
    validate_execution_profile(manifest.profile)
    reserve_memory_arenas(manifest.memory)
    initialize_world_state()
    initialize_random_state()
    return commit_initial_snapshot()
execute_tick(input):
    validate_input(input)
    freeze_input(input)
    begin_transaction()
    candidate = load_committed_state()
    effects = empty_effect_buffer()
    execute_systems_in_canonical_order(
        candidate,
        input,
        effects
    )
    validate_world_laws(candidate)
    validate_resource_budgets(candidate, effects)
    candidate_hash = hash_canonical_state(candidate)
    commit(candidate, candidate_hash)
    publish_effects_idempotently(effects)
    return committed_tick_result()
restore(snapshot):
    validate_snapshot(snapshot)
    candidate = deserialize_canonical_state(snapshot)
    validate_world_laws(candidate)
    candidate_hash = hash_canonical_state(candidate)
    if candidate_hash != snapshot.hash:
        return INVALID_SNAPSHOT
    commit_restored_state(candidate)
    return SUCCESS

This pseudocode is normative at the architectural level. The concrete DOL implementation may differ internally while preserving the observable contract.

Appendix C — Freeze Declaration Template

When each contract passes its conformance gate, the repository SHOULD record:

[kernel]
contract = "world-kernel-v1"
status = "frozen"
conformance_suite = "world-kernel-v1"
conformance_commit = "<commit>"
[memory]
contract = "world-memory-v1"
status = "frozen"
conformance_suite = "world-memory-v1"
conformance_commit = "<commit>"
[abi]
contract = "vudo-world-v1"
status = "frozen"
source = "abi/vudo-world-v1.toml"
conformance_suite = "vudo-world-v1"
conformance_commit = "<commit>"

The freeze declaration MUST reference actual passing test results and a repository commit. It MUST NOT be added merely because the RFC has been approved.

End of RFC 0.2.2

What I would treat as the immediate implementation order

* P0: prove the DOL 0.8.3 execution path — especially emitter selection, allocator behavior, and entry-point exports.
* P1: implement the headless transactional kernel in Track A — establish reproducible ticks, snapshots, rollback, and hashes.
* P2: implement the three arenas and the memory tests.
* P3: freeze the ABI source and validate browser/native hosts.
* Only then add the cube, spatial world, portals, and distribution.

One important distinction: RFC 0.2.2 defines the intended freeze contracts; it does not claim they are already implemented or proven. The three freeze declarations should be earned by conformance results, not granted by documentation.

My recommendation is to make the first repository milestone World Kernel v1 — Headless, Deterministic, Restorable. Everything else should be able to build on that without redefining what a world is.