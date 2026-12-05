> **RFC 0001** · Version 0.1.0 · Status: Draft · Superseded by RFC 0002 (0.2.1)

DOL RFC: World Kernel & Multiverse Execution Architecture

Version: 0.1.0
Status: Draft — Proposed Architecture
Project: Univrs / DOL / VUDO
Classification: Core Architecture RFC
Date: December 2026
Scope: World ontology, deterministic execution, host capabilities, memory, rendering, identity, and multiverse interoperability

────────

Abstract

This RFC proposes the foundational execution architecture for a system of independently authored, executable, portable, and interoperable worlds, collectively described as A World of 3D Worlds.

The central proposition is that a world should be represented as a DOL Spirit: a formally described collection of entities, relationships, laws, systems, capabilities, and evolutionary transitions.

The VUDO runtime provides the execution substrate. Hosts provide physical and computational capabilities, including rendering, input, physics, storage, networking, and cryptographic verification. The network enables independently executed worlds to discover, exchange, and compose with one another.

The architecture separates five fundamental concerns:

1. Ontology: What exists?
2. Deontology: What governs what exists?
3. Execution: How does the world evolve?
4. Substrate: What capabilities make the world observable and interactive?
5. Interoperability: How do independent worlds identify, discover, trust, and interact with one another?

The RFC establishes a minimal World Kernel, a deterministic state-transition model, a versioned host capability interface, explicit memory semantics, canonical serialization, cryptographic world identity, and a roadmap toward a distributed multiverse.

The initial implementation targets DOL v0.8.x, VUDO, WebAssembly, Rust code generation, and browser/native hosts.

The architecture is designed to evolve independently of any particular rendering engine, physics implementation, operating system, or network provider.

Core principle: A world is a Spirit. A host provides the means to experience it. No single host owns the world.

────────

1. Motivation and Design Philosophy

1.1 The problem

Existing virtual-world architectures generally couple world definitions to particular engines, platforms, services, or centralized infrastructure.

This creates several limitations:

• Worlds are often inseparable from their original execution engine.
• Their rules and internal structures are embedded in implementation-specific code.
• Their identities are controlled by proprietary platforms.
• Their persistence and ownership depend on centralized infrastructure.
• Their evolution is frequently an application migration problem rather than a formally described transition.
• Interoperability between independently developed worlds requires bespoke integrations.

A different approach is possible.

Instead of treating a world as an application that happens to contain objects, treat it as a formally specified system that can be instantiated by different execution environments.

DOL provides the language for describing that system.

VUDO provides the runtime for executing it.

The host provides the physical capabilities through which it becomes observable.

The network enables independent instances to communicate.

1.2 Foundational proposition

A world is an independently identifiable and executable system of:

• Entities.
• Components.
• Relationships.
• Laws.
• Systems.
• Events.
• Resources.
• Capabilities.
• State transitions.
• Evolutionary versions.

A world does not require a graphical representation to exist.

A 3D environment is one possible presentation of a world.

Other representations may include:

• Economic simulations.
• Governance systems.
• Scientific models.
• Digital twins.
• Collaborative environments.
• Distributed organizations.
• Agent societies.
• Knowledge systems.

The World Kernel must therefore remain independent of the rendering subsystem.

1.3 Architectural principles

|Principle                 |Requirement                                                           |
|--------------------------|----------------------------------------------------------------------|
|Ontology first            |World structure is specified before implementation                    |
|Deontological constraints |Laws and permissions are explicit                                     |
|Host independence         |World identity does not depend on its renderer                        |
|Execution portability     |Compatible hosts can execute the same Spirit                          |
|Deterministic core        |Authoritative state transitions have defined reproducibility semantics|
|Local sovereignty         |A world can execute without a mandatory central server                |
|Content-addressed identity|World definitions have verifiable identities                          |
|Capability security       |Hosts expose only explicitly granted capabilities                     |
|Evolution                 |World versions support formally described migration                   |
|Composability             |Worlds can discover and interact with other worlds                    |

────────

2. Conceptual Architecture

2.1 The five architectural planes

The system is divided into five logical planes.

Plane 1 — Ontology and Deontology

Technology: DOL

Defines:

• What entities exist.
• What properties they possess.
• What relationships connect them.
• What laws govern them.
• What operations are permitted.
• How definitions evolve.

Plane 2 — World Execution

Technology: VUDO VM / DOL execution backends

Provides:

• World instantiation.
• State management.
• Entity and component storage.
• System scheduling.
• Event processing.
• Tick execution.
• Fuel accounting.
• Snapshot management.
• Capability enforcement.

Plane 3 — Physical Substrate

Technology: Host adapters

Provides:

• GPU rendering.
• Input devices.
• Physics engines.
• Asset loading.
• Storage.
• Cryptographic operations.
• Time services.

Plane 4 — Identity and Distribution

Technology: VUDO / Mycelium / ENR

Provides:

• World identity.
• Signing and verification.
• World discovery.
• Peer communication.
• Presence.
• State synchronization.
• Ownership and delegation.

Plane 5 — Experience and Composition

Technology: Browser, native applications, future clients

Provides:

• 3D visualization.
• Interactive exploration.
• World editors.
• Agent interfaces.
• Portal traversal.
• Cross-world experiences.

2.2 Reference architecture

flowchart TB
    DOL["DOL — Ontology / Deontology"]
    K["VUDO World Kernel"]
    E["Execution Engine"]
    H["Versioned Host ABI"]
    GPU["Rendering Host"]
    PHY["Physics Host"]
    INPUT["Input Host"]
    CRYPTO["Identity / Crypto Host"]
    NET["Mycelium / Network"]
    W["Executable Worlds"]
    M["Multiverse / World Graph"]

    DOL --> K
    K --> E
    E --> H
    H --> GPU
    H --> PHY
    H --> INPUT
    H --> CRYPTO
    H --> NET
    E --> W
    NET --> M
    W --> M

2.3 Ownership boundaries

The following ownership rules are normative.

|Concern                  |Owner             |
|-------------------------|------------------|
|World ontology           |DOL Spirit        |
|World laws               |DOL Spirit        |
|Authoritative world state|World Kernel      |
|System scheduling        |World Kernel      |
|Fuel and execution limits|VUDO runtime      |
|GPU resources            |Rendering host    |
|Physical input           |Input host        |
|Collision implementation |Physics host      |
|Cryptographic primitives |Identity host     |
|World discovery          |Network layer     |
|Presentation             |Client application|

A host may optimize the execution of a world, but it MUST NOT silently redefine the world’s declared semantics.

────────

3. World Kernel

3.1 Definition

The World Kernel is the minimum execution contract required to instantiate and evolve a DOL-defined world.

It MUST function without a renderer, physics engine, network connection, or graphical interface.

A valid kernel implementation MUST support:

1. World initialization.
2. Entity identity.
3. Component storage.
4. Resource storage.
5. System execution.
6. Event processing.
7. Discrete state transitions.
8. Rule evaluation.
9. Snapshot creation.
10. State hashing.

3.2 Core primitives

The following conceptual primitives define the initial kernel.

|Primitive      |Purpose                           |
|---------------|----------------------------------|
|`World`        |Identifiable execution environment|
|`WorldState`   |Current authoritative state       |
|`WorldConfig`  |Immutable execution configuration |
|`EntityId`     |Generational entity identifier    |
|`Component`    |Typed entity property             |
|`Resource`     |World-wide shared state           |
|`System`       |State transformation              |
|`Event`        |Discrete occurrence               |
|`Query`        |Entity selection                  |
|`WorldTick`    |Discrete execution step           |
|`WorldSnapshot`|Restorable state checkpoint       |
|`WorldHash`    |Canonical state digest            |
|`Capability`   |Authorized operation              |
|`WorldManifest`|World identity and configuration  |

3.3 Entity identity

Entities MUST use generational identifiers.

Conceptual representation:

gen EntityId {
    has index: u32
    has generation: u32
}

Requirements:

• Recycled entity indices MUST increment their generation.
• Stale entity references MUST be detectable.
• Entity identifiers MUST NOT be treated as permanent global identities.
• Serialization MUST preserve the generational pair.
• Distributed identities MUST include the relevant world identity.

3.4 Components

Components describe properties associated with entities.

Examples:

• Transform.
• Velocity.
• Collider.
• CharacterController.
• Ownership.
• Health.
• Inventory.
• Appearance.
• AgentIdentity.

Components SHOULD use stable type identifiers.

Component storage SHOULD initially use a struct-of-arrays architecture where practical.

The kernel MUST distinguish persistent authoritative components from transient derived data.

3.5 Systems

Systems transform world state.

A system MUST declare:

• Its inputs.
• Its outputs or write permissions.
• Its execution phase.
• Its dependencies.
• Its required capabilities.
• Its determinism classification.

Conceptual scheduling phases:

1. Input
2. PreSimulation
3. Simulation
4. Physics
5. PostSimulation
6. HierarchyPropagation
7. Snapshot
8. Presentation

The scheduler MUST define ordering when systems have conflicting read/write access.

Independent systems MAY execute concurrently only when their declared access patterns permit it.

3.6 Events

Events represent discrete occurrences.

Examples:

• EntityCreated.
• EntityDestroyed.
• CollisionDetected.
• PortalEntered.
• WorldActivated.
• WorldSuspended.
• OwnershipChanged.
• ResourceTransferred.

Events MUST have stable identifiers and explicit ordering semantics.

The kernel SHOULD distinguish authoritative events from presentation-only events.

────────

4. Deterministic World Execution

4.1 State transition model

The authoritative world is defined as a discrete sequence of state transitions.

WorldState[n]
    +
InputFrame[n]
    +
WorldRulesVersion
    +
SimulationVersion
    +
DeterministicSeed
        |
        v
WorldState[n+1]
        |
        v
WorldHash[n+1]

Formally:

[
S_{n+1}=F(S_n,I_n,C,R)
]

Where:

• (S_n) = authoritative state at tick n.
• (I_n) = ordered input frame.
• (C) = immutable world configuration.
• (R) = execution and rules version.
• (F) = defined state-transition function.

4.2 Determinism contract

A conforming deterministic execution profile MUST define:

1. Input ordering.
2. Entity iteration ordering.
3. System scheduling.
4. Random-number generation.
5. Event ordering.
6. Numeric semantics.
7. Serialization.
8. State hashing.
9. Error and trap behavior.

Identical initial state, configuration, inputs, and compatible execution semantics MUST produce identical authoritative state hashes.

This guarantee applies only within the declared deterministic execution profile.

Floating-point visual operations and nondeterministic host operations MUST NOT silently enter authoritative state transitions.

4.3 Numeric execution profiles

The architecture defines two initial profiles.

Profile A — Deterministic authoritative simulation

• Integer or explicitly quantized arithmetic.
• Fixed timestep.
• Seeded random streams.
• Canonical operation ordering.
• Versioned physics behavior where physics affects authoritative state.

Profile B — Presentation and local interaction

• f32/f64 arithmetic.
• Interpolated transforms.
• GPU calculations.
• Visual effects.
• Non-authoritative prediction.
• Camera and presentation calculations.

The two profiles MAY interact through explicitly defined conversion boundaries.

4.4 Fixed timestep

The initial target is 60 simulation ticks per second.

The simulation MUST be independent of the host rendering frame rate.

The host maintains a monotonic clock and provides elapsed time.

The kernel consumes accumulated time in discrete steps.

Conceptual algorithm:

accumulator += min(frame_time, max_frame_time)

while accumulator >= fixed_step:
    simulate(fixed_step)
    accumulator -= fixed_step

alpha = accumulator / fixed_step

render(interpolate(previous_state, current_state, alpha))

Initial recommended parameters:

|Parameter             |Value                  |
|----------------------|----------------------:|
|Simulation frequency  |60 Hz                  |
|Fixed step            |Approximately 16.667 ms|
|Maximum frame time    |250 ms                 |
|Interpolation         |Enabled                |
|Maximum catch-up steps|Configurable           |
|Authoritative tick    |Monotonic u64          |

The runtime MUST define behavior when the maximum catch-up budget is exceeded.

────────

5. Memory and Data Model

5.1 Memory lifetime classes

The architecture defines three primary memory regions.

|Region          |Contents                                 |Lifetime           |
|----------------|-----------------------------------------|-------------------|
|Persistent arena|World state, components, manifests       |World lifetime     |
|Simulation arena|Temporary calculations, collision results|Simulation boundary|
|Frame arena     |Render packets, interpolated data        |Frame lifetime     |

A conforming implementation MUST prevent frame-arena reset from invalidating persistent world state.

5.2 Frame memory

A dedicated frame arena SHOULD be implemented independently of the general-purpose bump allocator.

The host MUST synchronously consume or copy any guest-memory packet before the guest is permitted to reuse that memory.

GPU execution MAY continue asynchronously after the host has copied the packet into host-owned memory.

5.3 Memory layout

DOL internal gene layouts MUST NOT automatically be assumed to constitute a stable external ABI.

Host-shared records MUST use explicitly documented layouts.

A stable layout specification MUST define:

• Field order.
• Field width.
• Alignment.
• Padding.
• Endianness.
• Version.
• Serialization rules.

5.4 Value types

The language SHOULD support:

• Inline nested genes.
• Fixed-size arrays.
• Explicit memory alignment.
• Stable value-type semantics.
• Region-based allocation.

Example target:

Vec3 = 12 bytes
Quat = 16 bytes
Transform = 40 bytes
RenderItem = 48 bytes

These are proposed binary layout targets, not assumptions about current DOL compiler behavior.

────────

6. Host Capability Architecture

6.1 Principle

The World Kernel MUST NOT depend directly on GPU APIs, browser APIs, operating-system APIs, or a specific physics implementation.

All external capabilities MUST be accessed through a defined host interface.

6.2 Interface families

The initial host interface families are:

|Interface       |Responsibilities                  |
|----------------|----------------------------------|
|`world.time`    |Monotonic clock and timing        |
|`world.input`   |Keyboard, pointer and controller  |
|`world.render`  |GPU resources and render packets  |
|`world.physics` |Collision, movement and raycasting|
|`world.asset`   |Asset retrieval and loading       |
|`world.storage` |Persistent storage                |
|`world.identity`|Cryptographic verification        |
|`world.network` |Messaging and world discovery     |

6.3 Versioning

Interfaces MUST be versioned independently.

Conceptual identifiers:

vudo.world.time.v1
vudo.world.input.v1
vudo.world.render.v1
vudo.world.physics.v1
vudo.world.identity.v1
vudo.world.network.v1

The current VUDO host ABI MAY remain the underlying implementation mechanism.

Migration to WIT or the WebAssembly Component Model MAY be evaluated separately.

6.4 Capability negotiation

The runtime MUST distinguish:

• Capability registered.
• Capability implemented.
• Capability granted.
• Capability denied.
• Capability unavailable.

A Spirit MUST be able to determine whether a required capability is available before attempting an operation.

Denied operations MUST fail safely.

6.5 Initial host ABI

The following is the proposed logical function set.

|Function                     |Purpose                 |
|-----------------------------|------------------------|
|`host_time_monotonic_us`     |Monotonic clock         |
|`host_frame_reset`           |Frame arena management  |
|`host_input_poll`            |Input snapshot          |
|`host_pointer_lock`          |Pointer-lock control    |
|`host_surface_size`          |Surface dimensions      |
|`host_gpu_create_mesh`       |Mesh upload             |
|`host_gpu_create_texture`    |Texture upload          |
|`host_gpu_create_material`   |Material creation       |
|`host_gpu_destroy`           |Resource destruction    |
|`host_gpu_submit`            |Render packet submission|
|`host_asset_load`            |Asset retrieval         |
|`host_physics_move_character`|Character movement      |
|`host_physics_raycast`       |Ray queries             |
|`host_crypto_verify`         |Signature verification  |
|`host_world_fetch`           |World manifest retrieval|

Existing time, logging, randomness, storage, networking and credit operations MUST be preserved and reconciled with the actual canonical ABI before implementation.

The final signatures MUST be documented in a machine-readable interface specification.

6.6 Error semantics

Host operations MUST return defined status codes.

Initial logical statuses:

0   SUCCESS
-1  CAPABILITY_DENIED
-2  INVALID_ARGUMENT
-3  RESOURCE_UNAVAILABLE
-4  RESOURCE_LIMIT
-5  VERSION_MISMATCH
-6  INTERNAL_ERROR

The exact binary representation MUST be standardized.

────────

7. Rendering Architecture

7.1 Separation

The Spirit defines what should be rendered.

The host determines how it is rendered.

The Spirit MUST NOT issue direct GPU commands.

7.2 RenderPacket

A RenderPacket is a versioned binary structure describing a frame.

It contains:

• Packet version.
• Frame identifier.
• Camera state.
• View and projection parameters.
• Render item count.
• Light count.
• Resource handles.
• Camera-relative transforms.
• Interpolation information.

The host MUST validate packet size, layout, handles and version before processing.

7.3 Resource ownership

GPU resources belong to the rendering host.

DOL Spirits reference resources through opaque handles.

The host MUST define handle lifetime and invalidation semantics.

7.4 Graphics implementation

Initial browser target:

• wgpu.
• WebGPU preferred.
• WebGL2 fallback.
• glTF 2.0 asset conventions.

Initial native target:

• Rust host.
• wgpu.
• Compatible VUDO VM integration.

7.5 Transform conventions

Adopt glTF-compatible conventions:

• Right-handed coordinate system.
• +Y up.
• Metres as linear units.
• xyzw quaternion representation.
• Translation, rotation, scale composition.
• Parent global transform multiplied by local transform.

Local and global transforms MUST remain distinct.

────────

8. Spatial Architecture

8.1 Large-world coordinates

The system MUST NOT represent arbitrarily large world positions exclusively with f32.

Use:

WorldPos =
    IntegerSector
    +
    LocalOffset

Initial configuration:

• Sector edge: 1024 metres.
• Sector coordinates: signed i64.
• Local offsets: f32 where supported.
• Rendering: camera-relative coordinates.

8.2 Normalization

The spatial subsystem MUST define:

• Positive and negative coordinate normalization.
• Sector carry and borrow.
• Overflow behavior.
• Camera-relative conversion.
• World boundary semantics.

Sector subtraction MUST occur in integer arithmetic before conversion to floating point.

8.3 Hierarchy

The architecture adopts:

• Local Transform.
• Derived GlobalTransform.
• Parent-child relationships.
• Bounded hierarchy traversal.
• Cycle detection.

Global transforms are derived state and MUST be recomputable.

8.4 Physics

The initial implementation MAY use Rapier through a host adapter.

DOL defines the stable conceptual physics interface.

The adapter translates those semantics into the selected physics engine.

The physics adapter MUST declare its version and determinism guarantees.

────────

9. World Identity and Cryptographic Trust

9.1 World identity

Every immutable world definition MUST have a content-derived identity.

The initial hash algorithm is SHA-256.

The internal digest SHOULD use 32 bytes.

Hexadecimal is a presentation format.

9.2 Canonical serialization

World definitions MUST have a canonical serialization format.

Canonical serialization MUST define:

• Field ordering.
• Integer encoding.
• Floating-point encoding.
• String encoding.
• Unicode normalization.
• Optional-field semantics.
• Version information.

9.3 Identity construction

World identity and signatures MUST be derived from a canonical payload that excludes the derived identity and signature fields.

Canonical World Payload
        |
        +---- SHA-256 ----> WorldId
        |
        +---- Ed25519 ----> Signature

Cryptographic signatures MUST use domain separation.

A signature for one object type MUST NOT be reusable as authorization for another object type.

9.4 Ownership

Ownership and authorization MUST be separate concepts.

A world MAY define:

• Creator.
• Current owner.
• Delegated administrators.
• Editors.
• Participants.
• Read-only observers.
• Revoked identities.

Authorization policies MUST be explicit and versioned.

9.5 Key representation

Internally:

• Ed25519 public key: 32 bytes.
• Ed25519 signature: 64 bytes.
• World hash: 32 bytes.

Hexadecimal strings MAY be used for human-readable representations.

────────

10. World Evolution and Migration

10.1 Evolution

DOL evo declarations describe changes to world definitions.

The architecture SHOULD extend this model to executable state migration.

A world evolution MUST identify:

• Source version.
• Destination version.
• Migration rules.
• Required capabilities.
• Compatibility guarantees.
• Failure behavior.

10.2 Migration

A migration MUST be deterministic when it modifies authoritative state.

The runtime SHOULD support:

1. Snapshot creation.
2. Migration execution.
3. Validation.
4. New-state hashing.
5. Commit or rollback.

10.3 Compatibility

World compatibility MUST distinguish:

• Source compatibility.
• Binary compatibility.
• State compatibility.
• Behavioral compatibility.
• Network compatibility.

A version number alone MUST NOT imply behavioral compatibility.

────────

11. Multiverse and World Graph

11.1 WorldGraph

The multiverse is modeled as a graph.

World A ---- Portal 1 ----> World B
   |
   +-------- Portal 2 ----> World C
                              |
                              +---- Portal 3 ----> World D

Each node is an independently identifiable world.

Each edge is an explicitly defined relationship between worlds.

11.2 Portals

A portal MUST define:

• Source world.
• Destination world.
• Source aperture.
• Destination frame.
• Authorization policy.
• Traversal conditions.
• Destination availability.

Portal transformations MUST use rigid transforms in the initial architecture.

Scaling and non-rigid mappings require separate, explicitly defined extensions.

11.3 World activation

Worlds MAY exist in different execution states:

|State    |Meaning                           |
|---------|----------------------------------|
|Defined  |Manifest exists                   |
|Available|World can be retrieved            |
|Verified |Identity and integrity checked    |
|Loaded   |Runtime state instantiated        |
|Active   |Full simulation enabled           |
|Suspended|State retained, simulation stopped|
|Archived |Persisted without active execution|

The kernel MUST distinguish world existence from world activation.

11.4 World composition

Worlds MAY reference, discover or interact with other worlds.

Cross-world operations MUST respect:

• Identity.
• Ownership.
• Permissions.
• Version compatibility.
• Capability grants.
• Resource constraints.

A world MUST NOT implicitly inherit the permissions of another world.

────────

12. Distributed Execution and Mycelium

12.1 Principle

A world MUST be capable of independent local execution.

Networking is an optional capability for discovery, synchronization and collaboration.

The initial system MUST NOT require a centralized authority for every world operation.

12.2 Presence

Presence messages SHOULD include:

• WorldId.
• Participant identity.
• Simulation tick.
• Spatial position.
• Orientation.
• State version.

Presence is presentation and coordination data unless explicitly incorporated into authoritative simulation.

12.3 State synchronization

The architecture distinguishes:

1. Input replication.
2. State replication.
3. Event replication.
4. World-definition distribution.
5. Collaborative editing.

These are separate protocols.

12.4 CRDT requirements

World editing MAY use CRDT-based operations.

However, an implementation MUST define:

• Unique operation identifiers.
• Idempotency.
• Causal ordering where required.
• Conflict-resolution rules.
• Tombstone handling.
• Signature verification.
• Replay protection.

Lamport ordering alone MUST NOT be treated as proof that arbitrary operations commute.

12.5 Reconciliation

Peers SHOULD periodically compare canonical state hashes.

Divergence MUST trigger a defined reconciliation policy.

The policy MAY involve:

• Snapshot exchange.
• Deterministic replay.
• Authoritative state recovery.
• Conflict resolution.
• Explicit rejection of incompatible peers.

────────

13. Security and Resource Accounting

13.1 Capability security

Every external operation MUST be mediated by the runtime.

A Spirit MUST NOT obtain unrestricted access to host resources.

13.2 Fuel accounting

VUDO fuel MUST apply to authoritative execution.

The runtime SHOULD separately account for:

• Simulation execution.
• Memory allocation.
• Network operations.
• Asset loading.
• Physics queries.
• Rendering packet size.

13.3 Resource budgets

World manifests SHOULD define resource limits.

Examples:

• Maximum entities.
• Maximum components.
• Maximum memory.
• Maximum simulation fuel.
• Maximum network throughput.
• Maximum asset size.
• Maximum render items.

13.4 Isolation

One world’s execution MUST NOT be able to corrupt another world’s memory or bypass its capability boundary.

World activation and suspension MUST preserve state integrity.

────────

14. DOL Language Requirements

The following additions are recommended for future DOL releases.

|Priority|Feature                          |Architectural purpose   |
|--------|---------------------------------|------------------------|
|P0      |f32/f64 semantics across backends|Spatial calculations    |
|P0      |Explicit gene memory layout      |Stable data contracts   |
|P0      |Region/frame arenas              |Memory reclamation      |
|P0      |Inline nested value types        |Efficient components    |
|P0      |Fixed-size arrays                |Matrices and packed data|
|P0      |Exported entry-point semantics   |Host-driven execution   |
|P1      |Canonical serialization          |World identity          |
|P1      |Deterministic execution profile  |Reproducibility         |
|P1      |Element assignment in HIR        |Efficient storage       |
|P1      |Gene methods in HIR              |Compiler completeness   |
|P1      |World reflection                 |Runtime introspection   |
|P1      |Executable evolution/migration   |Persistent worlds       |
|P2      |Law evaluation profiles          |Runtime contracts       |
|P2      |SIMD                             |Optimization            |
|P2      |Automatic law-to-test generation |Verification            |

These are requirements and recommendations, not assertions that the current compiler already implements them.

────────

15. Compiler and Runtime Conformance

15.1 Dual execution tracks

The architecture initially supports two implementation paths.

Track A — Rust code generation

DOL
 |
 v
HIR
 |
 v
Rust
 |
 v
WASM / Native

Purpose:

• Rapid prototyping.
• Mature memory semantics.
• Numerical validation.
• Existing Rust ecosystem integration.

Track B — Direct VUDO execution

DOL
 |
 v
AST / HIR
 |
 v
WASM
 |
 v
VUDO VM

Purpose:

• Capability-controlled execution.
• Fuel accounting.
• Portable Spirits.
• Long-term runtime sovereignty.

15.2 Semantic equivalence

Both tracks MUST share a conformance suite.

Initial test corpus:

worlds/conformance/
    arithmetic.dol
    value_layout.dol
    entity_identity.dol
    transform_math.dol
    deterministic_tick.dol
    world_snapshot.dol
    canonical_serialization.dol
    world_hash.dol
    law_evaluation.dol
    portal_math.dol
    capability_denial.dol
    memory_lifetime.dol

Where a feature is not supported by a backend, the limitation MUST be explicit.

15.3 Compiler verification

Before implementing the complete architecture, the engineering team MUST verify:

• Actual DOL v0.8.x grammar.
• f32/f64 gene layouts.
• Float arithmetic in both emitters.
• Nested gene layout.
• Host import signatures.
• Guest export conventions.
• Allocator behavior.
• Fuel consumption.
• Memory growth.
• HIR/AST semantic equivalence.

The exact Git commit and runtime version MUST be recorded in the implementation baseline.

────────

16. Reference Repository Structure

Proposed source tree:

worlds/
│
├── RFC/
│   ├── 0001-world-kernel.md
│   ├── 0002-world-identity.md
│   ├── 0003-host-abi.md
│   ├── 0004-deterministic-execution.md
│   ├── 0005-world-graph.md
│   └── 0006-world-migration.md
│
├── manifest.toml
├── Spirit.dol
│
├── src/
│   ├── main.dol
│   ├── kernel.dol
│   ├── entity.dol
│   ├── component.dol
│   ├── system.dol
│   ├── event.dol
│   ├── math.dol
│   ├── ecs.dol
│   ├── time.dol
│   ├── input.dol
│   ├── render.dol
│   ├── physics.dol
│   ├── player.dol
│   ├── terrain.dol
│   ├── identity.dol
│   ├── realm.dol
│   ├── net.dol
│   └── host.dol
│
├── host/
│   ├── web/
│   └── native/
│
├── conformance/
│
├── examples/
│   ├── empty-world/
│   ├── cube-world/
│   ├── terrain-world/
│   └── portal-world/
│
└── tests/

This is a logical target structure. Actual module and manifest syntax MUST be reconciled with the DOL and VUDO versions selected for implementation.

────────

17. Implementation Roadmap

Phase 0 — Compiler and Runtime Verification

Estimated duration: 1 week

Deliverables:

• Verified compiler baseline.
• Verified host ABI table.
• Float support tests.
• Gene layout tests.
• Export tests.
• Allocator measurements.
• Fuel benchmarks.

Acceptance criterion:

A minimal DOL program compiles and executes through both backends with documented semantics.

Phase 1 — World Kernel

Estimated duration: 2–3 weeks

Deliverables:

• WorldState.
• EntityId.
• Component model.
• System scheduler.
• Event model.
• Fixed timestep.
• Snapshot mechanism.
• Canonical state hash.

Acceptance criterion:

A DOL-defined world executes 10,000 ticks and reproduces the same authoritative state hash from the same initial conditions and inputs.

Phase 2 — Rendering Host

Estimated duration: 2–3 weeks

Deliverables:

• Versioned rendering interface.
• RenderPacket.
• Frame arena.
• Input snapshot.
• Transform propagation.
• wgpu browser host.
• WebGL2 fallback.

Acceptance criterion:

A DOL-defined world renders a lit cube and ground plane with working first-person controls.

Phase 3 — Spatial Simulation

Estimated duration: 3–4 weeks

Deliverables:

• SectorCoord.
• WorldPos.
• Coordinate normalization.
• Rapier adapter.
• Character movement.
• Raycasting.
• Terrain generation.
• Chunk streaming.

Acceptance criterion:

A player can move through a 4 km test environment with collision and acceptable spatial precision.

Phase 4 — World Identity and Evolution

Estimated duration: 2–3 weeks

Deliverables:

• Canonical manifest.
• WorldId.
• Ed25519 signing.
• Ownership.
• Permission policies.
• Snapshot migration.

Acceptance criterion:

A world can be exported, verified, imported and reproduced on another compatible host.

Phase 5 — Multiverse

Estimated duration: 3–4 weeks

Deliverables:

• WorldGraph.
• Portal.
• RigidTransform.
• Destination resolution.
• World activation and suspension.
• Cross-world authorization.

Acceptance criterion:

An explorer can move between two independently authored worlds while preserving identity and respecting destination permissions.

Phase 6 — Mycelial Distribution

Estimated duration: 3–5 weeks

Deliverables:

• Peer discovery.
• Presence.
• State synchronization.
• Deterministic input replication.
• CRDT world edits.
• State reconciliation.
• ENR accounting integration.

Acceptance criterion:

Two independent nodes can summon the same signed world, execute it and exchange permitted state updates.

Total indicative duration: 14–21 weeks.

These estimates assume a small engineering team, reuse of existing VUDO infrastructure, and no major compiler rewrite.

────────

18. Initial Minimum Viable World

The first implementation MUST avoid attempting to build the entire multiverse simultaneously.

The initial demonstrator is deliberately small.

It consists of:

• One DOL Spirit.
• One WorldManifest.
• One WorldState.
• One camera.
• One player entity.
• One cube entity.
• One ground plane.
• One deterministic simulation loop.
• One rendering host.
• Two execution backends.

The cube is rendered by the host, but its existence, identity and transform are defined by DOL.

The host receives a RenderPacket and displays it.

The simulation can run without the host.

The world can be serialized and reconstructed.

The same initial state and input sequence must produce the same authoritative state hash within the deterministic execution profile.

MVP acceptance tests

|Test               |Expected result                 |
|-------------------|--------------------------------|
|Compile Spirit     |Successful on supported backends|
|Instantiate world  |Valid WorldState                |
|Create entity      |Stable EntityId                 |
|Run simulation     |10,000 ticks                    |
|Repeat simulation  |Matching state hash             |
|Export world       |Canonical manifest              |
|Verify world       |Valid identity and signature    |
|Render cube        |Successful host submission      |
|Deny GPU capability|Safe, defined failure           |
|Reinstantiate world|Equivalent authoritative state  |

The first successful milestone is not a beautiful virtual environment.

It is proof that a world can be defined, executed, reproduced and rendered independently of its host.

────────

19. Non-Goals of v0.1.0

This RFC does not attempt to specify:

• A complete game engine.
• A universal physics engine.
• A universal rendering engine.
• A complete multiplayer networking protocol.
• A global identity authority.
• A universal economy.
• A complete agent architecture.
• Full cross-platform deterministic floating-point execution.
• Arbitrary world-to-world physics equivalence.
• A complete governance system.

These may emerge through subsequent RFCs.

The purpose of v0.1.0 is to establish the smallest viable architecture upon which these capabilities can be built.

────────

20. Open Architectural Questions

The following questions remain intentionally open.

|ID |Question                                                                                          |Priority|
|---|--------------------------------------------------------------------------------------------------|--------|
|Q1 |Should the kernel initially use an archetype ECS or column-oriented component storage?            |High    |
|Q2 |Should authoritative physics use deterministic fixed-point calculations or versioned host physics?|High    |
|Q3 |Should WIT become the long-term ABI description format?                                           |High    |
|Q4 |What canonical serialization format should be adopted?                                            |High    |
|Q5 |Should world state hashes use SHA-256 or a separately optimized state-hashing algorithm?          |Medium  |
|Q6 |How should multiple worlds share resources and execution budgets?                                 |High    |
|Q7 |What is the formal relationship between DOL laws and runtime enforcement?                         |High    |
|Q8 |Should world migrations be pure DOL systems or privileged migration operations?                   |Medium  |
|Q9 |How should distributed authority and ownership delegation work?                                   |High    |
|Q10|How should a world declare deterministic versus presentation-only components?                     |High    |

These questions SHOULD be resolved through focused follow-up RFCs rather than delaying the initial kernel implementation.

────────

21. Follow-up RFCs

This RFC establishes the architectural foundation.

The following specifications SHOULD be developed independently.

|RFC     |Title                                     |Scope                                                   |
|--------|------------------------------------------|--------------------------------------------------------|
|RFC-0002|World Identity and Canonical Serialization|Hashing, signatures, manifests, ownership               |
|RFC-0003|VUDO Host ABI and Capability Model        |Interface versioning, memory contracts, host negotiation|
|RFC-0004|Deterministic World Execution             |Tick semantics, replay, state hashing                   |
|RFC-0005|World Graph and Portal Protocol           |Multiverse relationships and traversal                  |
|RFC-0006|World Evolution and Migration             |State migration and compatibility                       |
|RFC-0007|Distributed World Synchronization         |Presence, replication and CRDT semantics                |
|RFC-0008|World Reflection and Law Evaluation       |Runtime introspection and executable contracts          |

────────

22. Conclusion

The objective of this architecture is not merely to create a new way to build 3D environments.

It is to establish a general-purpose framework for describing, executing, evolving and connecting independently authored systems.

DOL defines the ontology and deontology.

VUDO executes the Spirit.

The host provides the capabilities.

Mycelium connects independent instances.

The multiverse emerges from their interoperability.

The architecture deliberately separates the existence of a world from the machinery used to experience it.

A world should remain identifiable, portable and meaningful even when its original host disappears.

This is the foundation for a system in which worlds are not owned by applications, platforms or centralized services, but are independently authored and executed through shared protocols.

The World is the Spirit. The Host is the Substrate. The Network is the Connection.

Many → One → Many.

────────

RFC Decision Record

Proposed decision: Accept the World Kernel architecture as the foundational direction for the DOL multiverse initiative, subject to compiler and runtime verification.

Immediate engineering priorities:

1. Verify the DOL v0.8.x compiler and VUDO runtime baseline.
2. Define the minimal World Kernel.
3. Establish deterministic state-transition semantics.
4. Formalize memory and host interface contracts.
5. Implement the minimal cube-world demonstrator.
6. Develop the identity, migration and multiverse specifications incrementally.

Success condition: A DOL-defined Spirit can be independently instantiated, executed, verified, reproduced and rendered by compatible hosts without depending on a single centralized execution environment.

End of RFC — v0.1.0