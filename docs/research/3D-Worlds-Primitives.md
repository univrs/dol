# DOL v0.8.3 → "A World of 3D Worlds": Capability Review, Base Primitives, Host-ABI Extension and Roadmap

DOL v0.8.3 is enough to *specify* every primitive of a first-person multiverse today, and enough to *compile its simulation core* to WASM, but it cannot yet drive a real-time renderer: the VUDO VM's canonical host ABI has 15 functions covering logging, time, randomness, storage, network and credits, and none for GPU, input or windowing. Float support in the direct WASM backend is also unconfirmed, and the bump allocator never frees. The right architecture is therefore "DOL Spirit = world simulation, host = GPU/input/physics". The Spirit writes one packed render list per frame into linear memory and makes a single `host_gpu_submit` call. You build that path by adding about 14 new `host_*` functions in lock-step to `host_abi.rs`, `vudo_vm/src/linker.rs` and the browser `vudo-host.ts`.

## TL;DR

- **What DOL v0.8.3 gives you:** `gen`/`trait`+`law`/`rule`/`system`/`evo`/`docs`, quantifiers (`forall`, `exists`, `implies`), lambdas, lists and tuples on the HIR path, string and u64 gene fields, and a 15-function VUDO host ABI (log, time, random, storage, network, six credit ops) where unknown host functions are compile errors. It has **no** graphics, input or high-resolution frame-timing host calls, and the allocator never frees. That is fine for specs and simulation logic, but it blocks a real-time loop.
- **What to build:** a 12-module Spirit (`worlds.math`, `ecs`, `time`, `input`, `render`, `physics`, `player`, `terrain`, `realm`, `identity`, `net`, `host`). It adopts glTF 2.0 conventions (right-handed, +Y up, metres, xyzw quaternions, T·R·S), Bevy's Transform/GlobalTransform split, Gaffer's fixed-timestep accumulator, Rapier's character-controller parameters, and integer sector coordinates with an f32 local offset (a floating origin per world). Worlds are content-addressed and signed with Ed25519; portals are rigid-transform links between worlds.
- **Order of work:** first spend a week verifying f32 in gene layouts and arithmetic, the export/tick convention, fuel cost and memory growth. Then add host ABI v1 (time, input, gpu_submit, asset) and render a lit cube with a first-person camera in the browser through wgpu (WebGPU with WebGL2 fallback). Then add physics and terrain, then realms and portals, then identity and networking. Ask the language for these additions, in priority order: confirmed floats in layouts and the ABI, frame arenas (reset), inline value-type gens and fixed arrays, an `export` entry-point attribute, element assignment on the HIR path, and gene methods on the HIR path.

---

## Key Findings

### 1. What DOL v0.8.3 actually is (ground truth, not marketing)

**Syntax drift is real.** The GitHub README still shows pre-0.8 syntax (`gene`, `exegesis`, `constraint`, `evolves`, `UInt64`, `Float32`), and it references "Architecture Documentation … for DOL v0.8.0". The learn.univrs.io content was rewritten so that "each block parses as a whole file with the v0.8.2 parser (gen/rule/evo/docs, lowercase types)", and "unsupported syntax is removed or marked 'Planned - not implemented'". Treat learn.univrs.io and `dol-check` as authoritative and the README as stale. Univrs's own ENR repo says its `dol/*.dol` files "use pre-0.8 DOL syntax (gene, exegesis, …) and are not compiled", and points to `dol-migrate 0.7-to-0.8` before v0.9.

**What is parsed versus enforced:**
- Visibility (`pub`, `pub(spirit)`) and generic parameters on `gen` and `trait` are "parsed but not recorded or enforced" (learn PR #6).
- Type enforcement now exists, but only behind `dol-check --typecheck`. The changelog scopes it as "enforced vs deferred (honest — not full soundness)" (PR #49).
- `dol-parse` and `dol-check` now parse whole files, and they report law counts; the JSON output lists law names (PR #42).
- Numeric literals such as `1e9`, `3.0e8`, `1.5e-3`, `1_000`, `0x10`, `0b1010` and `0o17` lex as one token (PR #42). This matters for physics constants.
- `stdlib/*.md` files are "design specs; no standard library is implemented". Only 12 of 53 `examples/spirits/**` files parse as whole files (PR #39). **There is no math library to lean on. You will write `worlds.math` yourself.**
- Self-hosting is not implemented. There is no MLIR stage: "DOL compiles directly from the AST to WASM".

**There are two WASM paths. This is a strategic fork.**
1. **Direct backend** (`vudo build`): DOL → AST/HIR emitters → WASM, run in the VUDO VM with fuel metering. This is where the host ABI, the bump allocator and the HIR/AST split apply.
2. **Rust codegen** (`dol-build`): "DOL → HIR → Rust → WASM + bindings", producing wasm-bindgen JS bindings. This path inherits Rust's allocator and float semantics, but codegen "quality varies".

**The HIR/AST emitter split (v0.8.3):**
- The HIR emitter covers "literals, variables, unary/binary operators, if, blocks, loop/while with break/continue, return, local let/assignment and direct calls between free functions".
- Anything else falls back per function to the AST emitter: "strings, match, for, fields, methods, globals, host imports, struct literals, collections, lambdas". "Gene methods and constructors stay on the AST emitter" (PR #54).
- Lists are "i32 pointer to an 8-byte header {ptr: i32, len: i32}". Indexing is bounds-checked and traps when out of range, and `xs.len()` returns i64.
- Tuples are packed structs with a gene-style layout.
- "Allocation uses the existing bump allocator and traps if it returns 0."
- Deferred features (function falls back to AST): "nested collections, collection params/results, empty and mixed-type list literals, element assignment, range for on the HIR path, GC" (PR #56).

**Gene memory layout (PR #50):**
- A string field is a "4-byte i32 pointer to [len: u32 LE][utf-8 bytes]". It "lowers to the ABI (ptr + 4, len) pair" at host calls.
- A u64 field is an "8-byte, 8-aligned i64 slot … never narrowed to i32".
- **No source I found confirms f32/f64 gene fields or float arithmetic in the direct backend.** The ABI rule that a "float where the host expects an integer" is a compile error shows the compiler at least *knows* about floats. It also implies all 15 host signatures are integer-only.

**The VUDO host ABI (canonical since v0.8.2):**
- "Bodiless `sex fun` now imports from module `vudo` … with the exact WASM signature registered by vudo_vm's linker".
- "Unknown host names, arity mismatches and float/int mismatches are compile errors".
- `dol-abi::vm_host_functions()` lists "15 host_* functions" in Storage, Network and Credit categories, alongside log, time and random. The 22 legacy `vudo_*` names are deprecated.

**Confirmed names and categories:**

| Category | Functions confirmed by source | Notes |
|---|---|---|
| Log | `host_log` | string → (ptr,len); CI prints "hello from DOL" |
| Time | `host_time_now` | u64/i64 result (PR #50) |
| Random | `host_random_bytes` | runs in browser host |
| Network | `host_network_broadcast` (+ `host_network_recv` added in v0.8.3 per CHANGELOG) | string payload (ptr+4,len) |
| Credit | `host_credit_consume` + 5 more `host_credit_*` | "six host_credit_* credit operations" |
| Storage | names not confirmed | capability types `StorageRead/Write/Delete` exist in VUDO |

- I could not retrieve the full 15-name signature table. It lives in `src/wasm/host_abi.rs` and `vudo_vm/src/linker.rs`.
- I also found no public confirmation of v0.8.3 outside the CHANGELOG you quoted. If `host_network_recv` was added rather than substituted, the table is now 16 entries. Confirm this before writing ABI tests.
- In the browser host, "host_time_now, host_random_bytes and host_log run in the browser; storage/network/credit fns return -1 (CAPABILITY_DENIED)".
- The playground's shipped `public/wasm` was still a DOL 0.8.0 build importing from `loa`, so it "must be rebuilt against dol 0.8.2 for playground output to link".

**Packaging.** VUDO Spirits use a TOML manifest. Its confirmed fields are `name`, `version = { major, minor, patch }`, `description` and dependencies (`other-spirit = "^1.0"`). The DOL-side Spirit/System manifest parsers (`src/manifest.rs`, `src/system.rs`) "shipped in v0.8.1". The VUDO runtime signs Spirits with Ed25519. `vudo sign/publish/summon` were still open Wave-3 items as of 2026-11-26.

### 2. What established engines agree on (and what we adopt)

- **Coordinate and transform conventions (glTF 2.0):** "glTF uses a right-handed coordinate system", "+Y up", "the units for all linear distances are meters". Rotation is a "unit quaternion … (x, y, z, w), where w is the scalar". TRS "MUST be converted to matrices and postmultiplied in the T * R * S order". A node's global matrix is its parent's global times its local. Adopting this verbatim makes glTF assets drop in with zero conversion.
- **Local versus world transform (Bevy):** `Transform` is relative to the parent. `GlobalTransform` "is computed by successively applying the Transform of each ancestor", in a propagation system that runs in `PostUpdate`. Mutating `Transform` gives "a 1 frame lag before the GlobalTransform is updated" if done after propagation. We copy this split exactly, so the gameplay layer writes local transforms and the renderer reads world transforms.
- **Fixed timestep (Gaffer on Games):** simulation steps in constant `dt`. Leftover time "is passed on to the next frame via the accumulator", and rendering interpolates with `alpha = accumulator / dt`. Glenn Fiedler's own example in "Fix Your Timestep!" clamps with `if ( frameTime > 0.25 ) frameTime = 0.25;`, commented "max frame time to avoid spiral of death".
- **First-person character (Rapier `KinematicCharacterController`):** the fields are `up`, `offset`, `slide`, `autostep`, `max_slope_climb_angle`, `min_slope_slide_angle`, `snap_to_ground` and `normal_nudge_factor`. The rapier3d docs example sets only `max_slope_climb_angle: 45.0_f32.to_radians()`. The crate's `Default` is π/4 (45°) for both `max_slope_climb_angle` and `min_slope_slide_angle`, and the rapier.rs Bevy-plugin guide pairs the 45° climb with a 30° slide. The rapier3d docs say autostep "is currently a very computationally expensive feature, so it is disabled by default" (`autostep: None`).
- **Large worlds (floating origin):** GitHub issue #2507 in MatthewLacerda2/rusty notes that f32 spacing "is about 1 mm between 8 and 16 km, 2 mm to 32 km, 4 mm to 64 km". It recommends a 4 km shift threshold, "where a float still steps by half a millimetre". The `big_space` crate docs describe "integer grids to extend bevy's Transform component with up to 128 bits of added precision", and add that the crate is "generic up to i128 grids, giving you up to 160 bits of precision of translation". GlobalTransforms are computed "relative to floating origins". Babylon.js keeps "the active camera conceptually at the world origin". For a multiverse, every world gets its own integer sector grid, and rendering is always camera-relative.
- **Browser GPU (wgpu):** "wgpu can run in the browser by compiling to WebAssembly, targeting either WebGPU (where available) or the WebGL2 backend as a fallback". Wikipedia's WebGPU article says "As of August 2026, Firefox support on Linux and Android was limited to pre-release builds". The gpuweb implementation-status wiki lists Firefox Linux as Nightly and Android as behind a flag, and Mozilla expects to ship on Linux in 2026. Firefox shipped WebGPU on Windows in version 141 and on Apple Silicon macOS in 145. So the WebGL2 fallback is still mandatory for public builds.
- **Terrain:** use chunked streaming around the viewer, with octree or "concentric boxes" (clipbox) LOD. Godot Voxel Tools notes clipbox "is a better system for multiplayer streaming". Use 3D simplex/fBm noise for volumetric terrain, or heightfields for the MVP.

---

## Details: The Primitive Set in DOL v0.8.3

**Conventions used below:**
- Keywords: `gen`, `has`, `rule`, `trait`, `law`, `system`, `evo`, `docs`, `fun`, `sex fun`, `val`/`var`, `module … @ version`, `use`.
- Fields that the host ABI reads are kept **flat** (scalars only). The direct backend's handling of gen-typed fields (inline versus pointer) is not documented. Strings are already pointers, so nested gens likely are too, and that would mean pointer-chasing plus allocation on every `Vec3` construction.
- Every block below was written against the documented v0.8.x grammar but **has not been run through `dol-check`**. Run `dol-check --typecheck` on each module before committing; the grammar for in-gen `rule` blocks in particular should be verified against `docs/grammar.ebnf`.
- **Compile status legend:** ✅ compiles to WASM today (integer/bool/string/u64 logic, free functions) · ⚠️ depends on unverified f32 support or AST-fallback features · ⛔ needs new host functions.

### Layer 0 — `worlds.math` (⚠️ f32-dependent; pure, no host calls)

```dol
module worlds.math @ 0.1.0

gen Vec3 {
    has x: f32
    has y: f32
    has z: f32

    docs {
        A 3-component vector in metres. World convention follows glTF 2.0:
        right-handed, +Y up, +Z forward of an asset, units in metres.
    }
}

gen Quat {
    has x: f32
    has y: f32
    has z: f32
    has w: f32

    rule unit_length {
        this.x * this.x + this.y * this.y + this.z * this.z + this.w * this.w > 0.998
            && this.x * this.x + this.y * this.y + this.z * this.z + this.w * this.w < 1.002
    }

    docs {
        Unit quaternion in (x, y, z, w) order with w as the scalar, identical to
        glTF node.rotation. Tolerance band allows for f32 drift; renormalise each tick.
    }
}

gen Mat4 {
    has m: Vec<f32>

    rule sixteen { this.m.len() == 16 }

    docs {
        Column-major 4x4 matrix, identical to glTF node.matrix storage order.
        Used only at the render boundary; simulation uses Transform.
    }
}

gen Transform {
    has tx: f32
    has ty: f32
    has tz: f32
    has rx: f32
    has ry: f32
    has rz: f32
    has rw: f32
    has sx: f32
    has sy: f32
    has sz: f32

    rule positive_scale { this.sx > 0.0 && this.sy > 0.0 && this.sz > 0.0 }

    docs {
        Local TRS transform relative to the parent entity (or the world sector if
        no parent). Composition is T * R * S as mandated by glTF 2.0. Flattened to
        scalars so the layout is a fixed 40-byte record the host can read directly.
    }
}

gen Aabb {
    has min_x: f32
    has min_y: f32
    has min_z: f32
    has max_x: f32
    has max_y: f32
    has max_z: f32

    rule ordered { this.min_x <= this.max_x && this.min_y <= this.max_y && this.min_z <= this.max_z }

    docs { Axis-aligned bounding box in the local space of its owner. }
}

gen Ray {
    has ox: f32
    has oy: f32
    has oz: f32
    has dx: f32
    has dy: f32
    has dz: f32
    has max_t: f32

    rule forward_only { this.max_t > 0.0 }

    docs { Ray with origin o and unit direction d, used for picking, ground probes and portal crossing. }
}

fun dot3(ax: f32, ay: f32, az: f32, bx: f32, by: f32, bz: f32) -> f32 {
    ax * bx + ay * by + az * bz
}

fun clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo { return lo }
    if v > hi { return hi }
    v
}

fun lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

trait worlds.math.VectorSpace {
    fun add(a: Self, b: Self) -> Self
    fun scale(a: Self, s: f32) -> Self
    fun zero() -> Self

    law add_commutative {
        forall a: Self, b: Self. add(a, b) == add(b, a)
    }

    law add_identity {
        forall a: Self. add(a, zero()) == a
    }

    docs {
        Algebraic contract for vector types. Deliberately omits associativity:
        IEEE-754 addition is commutative but not associative, so an associativity
        law would be false for f32 and would mislead property-based tests.
    }
}
```

**Design note: large-world coordinates.** Do not put world positions in f32. Use an integer **sector** plus an f32 **local offset**. This works today even if f32 gene fields turn out to be missing, because the sector is i64.

```dol
gen SectorCoord {
    has sx: i64
    has sy: i64
    has sz: i64

    docs {
        Integer cell index of a 1024 m cube within one world. Combined with a
        local f32 offset (always |offset| < 1024 m, i.e. sub-millimetre f32 precision)
        this gives effectively unbounded worlds. Rendering is camera-relative:
        the host only ever sees (entity_sector - camera_sector) * 1024 + local.
    }
}

gen WorldPos {
    has sector: SectorCoord
    has lx: f32
    has ly: f32
    has lz: f32

    rule local_in_cell {
        this.lx >= 0.0 && this.lx < 1024.0
            && this.ly >= 0.0 && this.ly < 1024.0
            && this.lz >= 0.0 && this.lz < 1024.0
    }

    docs { Absolute position inside one world: integer sector plus in-cell offset. }
}
```

### Layer 1 — `worlds.ecs` (✅ for ids and hierarchy; ⚠️ for storage because element assignment falls back to AST)

```dol
module worlds.ecs @ 0.1.0

gen EntityId {
    has index: u32
    has generation: u32

    docs {
        Generational handle. index addresses component columns; generation is
        bumped on despawn so stale handles are detectable. Packs into one u64
        for host calls and network messages.
    }
}

fun entity_pack(e: EntityId) -> u64 {
    (e.generation as u64) * 4294967296 + (e.index as u64)
}

gen Parent {
    has entity: EntityId
    has parent: EntityId

    rule no_self_parent {
        this.entity.index != this.parent.index || this.entity.generation != this.parent.generation
    }

    docs { Hierarchy edge. Global transforms propagate parent-to-child after simulation, as in Bevy PostUpdate. }
}

gen GlobalTransform {
    has entity: EntityId
    has world: Transform

    docs {
        Derived, read-only world-space transform (relative to the world's sector
        origin). Recomputed every tick by the propagation system; never written
        by gameplay code.
    }
}

rule worlds.ecs.Acyclic {
    forall p: Parent. not exists q: Parent. q.entity == p.parent && q.parent == p.entity
    docs {
        The hierarchy is a forest. This rule states the two-cycle case; the
        propagation system must additionally bound depth (e.g. 64) and trap on overflow.
    }
}

trait worlds.ecs.Component {
    fun kind_id() -> u32
    law stable_kind {
        forall a: Self, b: Self. kind_id() == kind_id()
    }
    docs {
        Every component kind has a stable numeric id used in the render list,
        snapshots and save files. Ids are part of the Spirit's public ABI.
    }
}
```

**Storage recommendation.** Use struct-of-arrays columns (`Vec<f32>` per field) keyed by `EntityId.index`, not `Map<EntityId, T>`. The HIR list layout (contiguous elements behind an `{ptr,len}` header) is already a column. The blocker is that **element assignment is deferred on the HIR path**, so column writes fall back to the AST emitter until that lands.

### Layer 2 — `worlds.time` (✅ compiles today: integer microseconds)

```dol
module worlds.time @ 0.1.0

gen FixedStep {
    has step_us: i64
    has accumulator_us: i64
    has max_frame_us: i64
    has tick: u64

    rule sane_step { this.step_us > 0 && this.step_us <= 100000 }
    rule clamp_above_step { this.max_frame_us >= this.step_us }
    rule accumulator_bounded { this.accumulator_us >= 0 && this.accumulator_us < this.max_frame_us + this.step_us }

    docs {
        Gaffer-style fixed timestep. Integer microseconds avoid float drift and
        match host_time_now's 64-bit result. Default: step 16_666 us (60 Hz),
        clamp 250_000 us to avoid the spiral of death.
    }
}

fun begin_frame(s: FixedStep, frame_us: i64) -> FixedStep {
    var f = frame_us
    if f > s.max_frame_us { f = s.max_frame_us }
    FixedStep { step_us: s.step_us, accumulator_us: s.accumulator_us + f, max_frame_us: s.max_frame_us, tick: s.tick }
}

fun step_due(s: FixedStep) -> bool {
    s.accumulator_us >= s.step_us
}

fun consume_step(s: FixedStep) -> FixedStep {
    FixedStep { step_us: s.step_us, accumulator_us: s.accumulator_us - s.step_us, max_frame_us: s.max_frame_us, tick: s.tick + 1 }
}

fun alpha_permille(s: FixedStep) -> i64 {
    (s.accumulator_us * 1000) / s.step_us
}
```

`alpha_permille` returns the interpolation factor as an integer between 0 and 999. The host's renderer converts it to `alpha = permille / 1000.0`, which keeps the Spirit float-free here.

### Layer 3 — `worlds.input` (⛔ needs `host_input_poll`)

```dol
module worlds.input @ 0.1.0

gen InputSnapshot {
    has keys_lo: u64
    has keys_hi: u64
    has mouse_dx: i32
    has mouse_dy: i32
    has buttons: u32
    has pointer_locked: bool
    has tick: u64

    docs {
        One immutable snapshot per simulation tick, written by the host into
        Spirit memory. keys_* is a 128-bit bitset indexed by a stable KeyCode
        table (W=0, A=1, S=2, D=3, Space=4, Shift=5, C=6, E=7 ...). Mouse deltas are raw
        pointer-lock movement counts accumulated since the previous tick.
    }
}

gen ActionMap {
    has forward: u32
    has back: u32
    has left: u32
    has right: u32
    has jump: u32
    has sprint: u32
    has interact: u32

    rule distinct_bindings { this.forward != this.back && this.left != this.right }

    docs { Rebindable mapping from semantic actions to KeyCode bit indices. }
}

fun pressed(s: InputSnapshot, bit: u32) -> bool {
    if bit < 64 { return (s.keys_lo / pow2(bit)) % 2 == 1 }
    (s.keys_hi / pow2(bit - 64)) % 2 == 1
}
```

(`pow2` stands in for a shift. If `<<` and `&` are available in the operator set, use them instead.)

### Layer 4 — `worlds.render` (spec ✅; submission ⛔ needs `host_gpu_*`)

**Principle:** the Spirit never issues GPU commands. It owns **descriptors** and **handles**, and once per frame it writes a flat `RenderList` that the host consumes in one call. This keeps the WASM↔host boundary to O(1) crossings per frame.

```dol
module worlds.render @ 0.1.0

gen MeshHandle { has id: u32  docs { Opaque host-side GPU mesh id; 0 is invalid. } }
gen MaterialHandle { has id: u32  docs { Opaque host-side material id; 0 is invalid. } }
gen TextureHandle { has id: u32  docs { Opaque host-side texture id; 0 is invalid. } }

gen MeshDesc {
    has positions: Vec<f32>
    has normals: Vec<f32>
    has uvs: Vec<f32>
    has indices: Vec<u32>

    rule triangles { this.indices.len() % 3 == 0 }
    rule matching_streams { this.positions.len() == this.normals.len() && this.positions.len() % 3 == 0 }

    docs {
        CPU-side mesh upload descriptor. Mirrors glTF primitive attributes
        POSITION/NORMAL/TEXCOORD_0 + indices, so glTF meshes and procedural
        terrain chunks share one path.
    }
}

gen PbrMaterial {
    has base_r: f32
    has base_g: f32
    has base_b: f32
    has base_a: f32
    has metallic: f32
    has roughness: f32
    has base_texture: TextureHandle
    has double_sided: bool

    rule unit_ranges {
        this.metallic >= 0.0 && this.metallic <= 1.0 && this.roughness >= 0.0 && this.roughness <= 1.0
    }

    docs { glTF 2.0 metallic-roughness material subset. }
}

gen Light {
    has kind: u32
    has r: f32
    has g: f32
    has b: f32
    has intensity: f32
    has range: f32
    has inner_cone: f32
    has outer_cone: f32

    rule kind_known { this.kind <= 2 }
    rule cone_order { this.inner_cone <= this.outer_cone }

    docs { 0 = directional (lux), 1 = point (candela), 2 = spot; matches KHR_lights_punctual. }
}

gen Camera {
    has fov_y_rad: f32
    has near: f32
    has far: f32
    has aspect: f32

    rule frustum_valid { this.near > 0.0 && this.far > this.near && this.fov_y_rad > 0.1 && this.fov_y_rad < 3.0 }

    docs { Perspective camera. Reverse-Z depth is recommended on the host for large view distances. }
}

gen RenderItem {
    has mesh: u32
    has material: u32
    has tx: f32
    has ty: f32
    has tz: f32
    has rx: f32
    has ry: f32
    has rz: f32
    has rw: f32
    has sx: f32
    has sy: f32
    has sz: f32

    docs {
        One draw: handles plus a CAMERA-RELATIVE world transform (floating origin).
        Fixed 48-byte flat record so the host can read it without parsing.
    }
}

gen RenderList {
    has camera: Camera
    has view: Transform
    has items: Vec<RenderItem>
    has lights: Vec<Light>
    has interp_permille: i64

    docs {
        Everything the host needs to draw one frame. Written into Spirit memory
        and handed to host_gpu_submit as (ptr, len). Because the bump allocator
        never frees, the list must live in a frame arena that is reset each frame
        (see host_frame_reset) or in a preallocated, reused buffer.
    }
}
```

### Layer 5 — `worlds.physics` (spec ✅; solver ⛔ host-side Rapier in phase 3)

```dol
module worlds.physics @ 0.1.0

gen Collider {
    has shape: u32
    has a: f32
    has b: f32
    has c: f32
    has is_sensor: bool

    rule shape_known { this.shape <= 3 }
    rule extents_positive { this.a > 0.0 }

    docs {
        0 = sphere(r=a), 1 = capsule(half_height=a, radius=b), 2 = box(half extents a,b,c),
        3 = heightfield (a = cell size, terrain chunk supplies samples).
        Sensors are used for portal volumes and triggers.
    }
}

gen CharacterController {
    has up_x: f32
    has up_y: f32
    has up_z: f32
    has offset: f32
    has slide: bool
    has autostep_height: f32
    has max_slope_climb_rad: f32
    has min_slope_slide_rad: f32
    has snap_to_ground: f32
    has normal_nudge_factor: f32

    rule slopes_ordered { this.min_slope_slide_rad <= this.max_slope_climb_rad }
    rule offset_nonzero { this.offset > 0.0 }

    docs {
        Field-for-field mirror of Rapier's KinematicCharacterController so the host
        can delegate to rapier3d. Defaults: up (0,1,0), offset 0.01, slide true,
        autostep 0 (disabled; expensive), climb 45 deg (0.785), slide 30 deg (0.524),
        snap 0.2 m.
    }
}

gen RayHit {
    has hit: bool
    has t: f32
    has nx: f32
    has ny: f32
    has nz: f32
    has entity: u64

    docs { Result of a host ray cast; entity is a packed EntityId. }
}
```

### Layer 6 — `worlds.player` (⚠️ pure logic; f32-dependent)

```dol
module worlds.player @ 0.1.0

use worlds.math
use worlds.input
use worlds.physics

gen FirstPersonController {
    has yaw: f32
    has pitch: f32
    has eye_height: f32
    has walk_speed: f32
    has sprint_speed: f32
    has jump_speed: f32
    has gravity: f32
    has sensitivity: f32
    has vertical_velocity: f32
    has grounded: bool

    rule pitch_clamped { this.pitch >= -1.553 && this.pitch <= 1.553 }
    rule speeds_ordered { this.walk_speed > 0.0 && this.sprint_speed >= this.walk_speed }
    rule gravity_downward { this.gravity > 0.0 }

    docs {
        Yaw rotates the body about +Y; pitch rotates only the camera and is clamped
        to +/-89 degrees to avoid gimbal flip. Defaults: eye 1.6 m, walk 4 m/s,
        sprint 7 m/s, jump 5 m/s, gravity from the WorldManifest (9.81 default).
    }
}

fun look(c: FirstPersonController, dx: i32, dy: i32) -> FirstPersonController {
    val yaw = c.yaw - (dx as f32) * c.sensitivity
    val pitch = clamp(c.pitch - (dy as f32) * c.sensitivity, -1.553, 1.553)
    FirstPersonController {
        yaw: yaw, pitch: pitch, eye_height: c.eye_height, walk_speed: c.walk_speed,
        sprint_speed: c.sprint_speed, jump_speed: c.jump_speed, gravity: c.gravity,
        sensitivity: c.sensitivity, vertical_velocity: c.vertical_velocity, grounded: c.grounded
    }
}

fun vertical_step(c: FirstPersonController, jump: bool, dt: f32) -> f32 {
    if c.grounded && jump { return c.jump_speed }
    if c.grounded { return 0.0 }
    c.vertical_velocity - c.gravity * dt
}

trait worlds.player.Locomotion {
    fun desired_motion(c: FirstPersonController, i: InputSnapshot, dt: f32) -> Vec3

    law no_input_no_horizontal_motion {
        forall c: FirstPersonController, i: InputSnapshot.
            (i.keys_lo == 0 && i.keys_hi == 0) implies
                (desired_motion(c, i, 0.016).x == 0.0 && desired_motion(c, i, 0.016).z == 0.0)
    }

    law speed_bounded {
        forall c: FirstPersonController, i: InputSnapshot.
            desired_motion(c, i, 1.0).x * desired_motion(c, i, 1.0).x
              + desired_motion(c, i, 1.0).z * desired_motion(c, i, 1.0).z
              <= c.sprint_speed * c.sprint_speed + 0.001
    }

    docs {
        Produces the desired displacement handed to the character controller
        (Rapier move_shape semantics: the host returns the corrected motion and
        grounded flag). The laws are the anti-speed-hack invariants a server or
        peer can re-check against received inputs.
    }
}
```

### Layer 7 — `worlds.terrain` (✅ chunk addressing; ⚠️ meshing; ⛔ upload)

```dol
module worlds.terrain @ 0.1.0

gen ChunkCoord {
    has cx: i64
    has cy: i64
    has cz: i64
    has lod: u32

    rule lod_bounded { this.lod <= 8 }

    docs {
        32 m chunk at LOD 0; each LOD doubles the edge length (clipbox / octree
        style). 32 LOD-0 chunks tile one 1024 m sector exactly.
    }
}

gen TerrainGenerator {
    has seed: u64
    has octaves: u32
    has base_frequency: f32
    has amplitude_m: f32
    has sea_level_m: f32

    rule octaves_bounded { this.octaves >= 1 && this.octaves <= 12 }

    docs {
        Deterministic fBm simplex heightfield. Same seed => same world on every peer,
        so terrain never needs to be transmitted, only edits.
    }
}

gen ChunkState {
    has coord: ChunkCoord
    has status: u32
    has mesh: u32
    has collider_ready: bool

    rule status_known { this.status <= 3 }

    docs { 0 = requested, 1 = generated, 2 = meshed+uploaded, 3 = evicted. }
}

gen StreamingPolicy {
    has view_radius_chunks: u32
    has lod_rings: u32
    has max_uploads_per_frame: u32

    rule budgeted { this.max_uploads_per_frame >= 1 && this.max_uploads_per_frame <= 8 }

    docs { Concentric-box streaming around the camera; uploads are rate-limited to protect frame time. }
}
```

### Layer 8 — `worlds.realm`: the multiverse and portals (✅ data model; ⛔ `host_world_fetch`)

```dol
module worlds.realm @ 0.1.0

use worlds.identity

gen WorldId {
    has hash: string

    rule hex_digest { this.hash.len() == 64 }

    docs {
        Content address (256-bit hash, hex) of the canonical-encoded WorldManifest.
        Worlds are immutable by id; a new version is a new id linked by evo.
    }
}

gen WorldManifest {
    has id: WorldId
    has name: string
    has version: u64
    has seed: u64
    has gravity: f32
    has sky_preset: u32
    has spawn_sector_x: i64
    has spawn_sector_y: i64
    has spawn_sector_z: i64
    has owner: PublicKey
    has signature: Signature

    rule positive_gravity { this.gravity >= 0.0 && this.gravity <= 100.0 }

    docs {
        The genome of one explorable world: generator seed, physics constants,
        spawn and authorship. Signed by the owner's Ed25519 key, consistent with
        VUDO's Ed25519 Spirit signatures.
    }
}

gen Portal {
    has id: u64
    has from_world: WorldId
    has from_sector_x: i64
    has from_sector_y: i64
    has from_sector_z: i64
    has from_frame: Transform
    has to_world: WorldId
    has to_sector_x: i64
    has to_sector_y: i64
    has to_sector_z: i64
    has to_frame: Transform
    has half_w: f32
    has half_h: f32
    has bidirectional: bool
    has author: PublicKey
    has signature: Signature

    rule has_extent { this.half_w > 0.0 && this.half_h > 0.0 }

    docs {
        A rectangular aperture in one world linked to a frame in another (or the
        same) world. Crossing maps a pose P to to_frame * inverse(from_frame) * P,
        which preserves velocity direction relative to the aperture. Portals are
        signed so a world owner can accept or reject inbound links.
    }
}

rule worlds.realm.PortalsResolve {
    forall p: Portal. exists m: WorldManifest. m.id == p.to_world
    docs {
        Every portal's destination must resolve to a known manifest before it is
        rendered as open. Unresolved portals render as sealed.
    }
}

rule worlds.realm.ReturnPath {
    forall p: Portal. p.bidirectional implies
        (exists q: Portal. q.from_world == p.to_world && q.to_world == p.from_world)
    docs { A portal marked bidirectional must have a reciprocal portal so explorers are never stranded. }
}

system worlds.Multiverse @ 0.1.0 {
    requires worlds.realm.WorldManifest >= 0.1.0
    requires worlds.realm.Portal >= 0.1.0
    requires worlds.player.FirstPersonController >= 0.1.0
    requires worlds.terrain.TerrainGenerator >= 0.1.0

    docs {
        A graph of signed, content-addressed worlds connected by portals. Exactly
        one world is "active" (simulated at full rate); worlds visible through open
        portals are rendered from cached low-LOD chunks; all others are dormant.
    }
}

evo worlds.realm.Portal @ 0.2.0 > 0.1.0 {
    adds has min_clearance_m: f32
    because "Arrival must not place the explorer inside geometry"
    docs { Adds a clearance radius checked against the destination collider set on traversal. }
}
```

### Layer 9 — `worlds.identity` (✅ data; ⛔ verification needs a host crypto call)

```dol
module worlds.identity @ 0.1.0

gen PublicKey {
    has hex: string
    rule ed25519_len { this.hex.len() == 64 }
    docs { Ed25519 public key, 32 bytes hex-encoded. Same key family VUDO uses to sign Spirits. }
}

gen Signature {
    has hex: string
    rule ed25519_sig_len { this.hex.len() == 128 }
    docs { Ed25519 signature, 64 bytes hex-encoded, over the canonical encoding of the signed record. }
}

gen Ownership {
    has subject: string
    has owner: PublicKey
    has granted_at_us: u64

    docs { Who may edit a world, place a portal, or claim a chunk region. }
}
```

### Layer 10 — `worlds.net` (✅ compiles against existing `host_network_broadcast`/`recv`, though both are denied in the browser host today)

```dol
module worlds.net @ 0.1.0

gen PoseSnapshot {
    has player: PublicKey
    has world: WorldId
    has tick: u64
    has sector_x: i64
    has sector_y: i64
    has sector_z: i64
    has lx: f32
    has ly: f32
    has lz: f32
    has yaw: f32
    has pitch: f32

    docs {
        Presence message broadcast at 10-20 Hz; receivers render remote explorers
        interpolated about 100 ms behind. Serialised to a string payload because the
        current network host calls take (ptr, len) strings.
    }
}

gen WorldEdit {
    has world: WorldId
    has chunk: ChunkCoord
    has op: u32
    has lamport: u64
    has author: PublicKey
    has signature: Signature

    docs {
        Signed, commutative edit operation (CRDT-style, ordered by Lamport clock
        then author key) so peers converge without a central server.
    }
}
```

### Layer 11 — `worlds.host`: existing imports and the proposed ABI extension

```dol
module worlds.host @ 0.1.0

// ---- Existing VUDO ABI (links today). Exact signatures must match
// ---- src/wasm/host_abi.rs; any mismatch is a compile error.
sex fun host_log(msg: string) -> i32
sex fun host_time_now() -> u64
sex fun host_network_broadcast(payload: string) -> i32

// ---- Proposed ABI v1 for real-time worlds (none of these exist yet; each must
// ---- be added to host_abi.rs, vudo_vm linker.rs and vudo-host.ts together).
sex fun host_time_monotonic_us() -> u64
sex fun host_frame_reset() -> i32
sex fun host_input_poll(dst: i32, cap: i32) -> i32
sex fun host_pointer_lock(enable: i32) -> i32
sex fun host_surface_size() -> u64
sex fun host_gpu_create_mesh(desc: i32, len: i32) -> i32
sex fun host_gpu_create_texture(desc: i32, len: i32) -> i32
sex fun host_gpu_create_material(desc: i32, len: i32) -> i32
sex fun host_gpu_destroy(handle: i32) -> i32
sex fun host_gpu_submit(list: i32, len: i32) -> i32
sex fun host_asset_load(uri: string) -> i32
sex fun host_physics_move_character(req: i32, len: i32, out: i32) -> i32
sex fun host_physics_raycast(ray: i32, out: i32) -> i32
sex fun host_crypto_verify(msg: string, sig: string, key: string) -> i32
```

**Host-ABI extension proposal (v1):**

| Function | Signature (wasm) | Capability | Purpose |
|---|---|---|---|
| `host_time_monotonic_us` | `() -> i64` | Time | Monotonic µs clock for the fixed-step accumulator (wall-clock `host_time_now` may jump) |
| `host_frame_reset` | `() -> i32` | — | Resets the frame arena bump pointer to the frame mark. This is the minimum fix for "bump allocator never frees" |
| `host_input_poll` | `(dst i32, cap i32) -> i32` | Input | Host writes an `InputSnapshot` (keys bitset, pointer-lock deltas, buttons) into guest memory |
| `host_pointer_lock` | `(i32) -> i32` | Input | Request or release browser Pointer Lock |
| `host_surface_size` | `() -> i64` | Gpu | Packed `(w << 32) \| h` for aspect ratio |
| `host_gpu_create_mesh/texture/material` | `(ptr, len) -> i32` | Gpu | Upload descriptors; returns a handle (0 = error) |
| `host_gpu_destroy` | `(i32) -> i32` | Gpu | Release a handle (chunk eviction) |
| `host_gpu_submit` | `(ptr, len) -> i32` | Gpu | One call per frame with the packed `RenderList` |
| `host_asset_load` | `(ptr, len) -> i32` | Storage | Load a glTF by URI or content hash; returns a mesh/material handle set |
| `host_physics_move_character` | `(req, len, out) -> i32` | Physics | Rapier `move_shape` on the host; writes corrected motion and the grounded flag |
| `host_physics_raycast` | `(ray, out) -> i32` | Physics | Ground probes, picking, portal checks |
| `host_crypto_verify` | `(msg, sig, key) -> i32` | Crypto | Ed25519 verify for manifests, portals and edits |
| `host_world_fetch` | `(id ptr, len, dst, cap) -> i32` | Network | Resolve a `WorldId` to manifest bytes (portal traversal) |
| `host_network_recv` | (v0.8.3) | Network | Already landed; use for presence and edits |

**ABI design rules:**
- Keep every signature integer/pointer-only. That matches the current "float where the host expects an integer is a compile error" regime, and floats travel inside packed records.
- Every function returns `-1` (CAPABILITY_DENIED) when not granted, as the browser host already does for storage and network.
- Add `Gpu`, `Input`, `Physics` and `Crypto` to VUDO's capability set, and declare them in the Spirit manifest.

**Entry-point convention.** The ABI defines imports but no per-frame export. Standardise on this export, called by the host from `requestAnimationFrame`:

```dol
pub fun frame(now_us: i64) -> i32 {
    // 1. host_frame_reset()  2. poll input  3. while step_due: simulate(step)
    // 4. propagate GlobalTransforms  5. build RenderList (camera-relative)
    // 6. host_gpu_submit(list)  7. return 0 or an error code
    0
}
```

### Recommended module and Spirit tree

```
worlds/                       # Spirit "worlds"
├── manifest.toml             # vudo manifest: name, version {major,minor,patch}, description, deps, capabilities
├── Spirit.dol                # DOL-side Spirit manifest (src/manifest.rs format; verify fields with dol-check)
└── src/
    ├── main.dol              # pub fun frame(now_us), pub fun init(seed)
    ├── math.dol              # Vec3, Quat, Mat4, Transform, Aabb, Ray, SectorCoord, WorldPos, VectorSpace
    ├── ecs.dol               # EntityId, Parent, GlobalTransform, Component, Acyclic
    ├── time.dol              # FixedStep
    ├── input.dol             # InputSnapshot, ActionMap
    ├── render.dol            # handles, MeshDesc, PbrMaterial, Light, Camera, RenderItem, RenderList
    ├── physics.dol           # Collider, CharacterController, RayHit
    ├── player.dol            # FirstPersonController, Locomotion
    ├── terrain.dol           # ChunkCoord, TerrainGenerator, ChunkState, StreamingPolicy
    ├── realm.dol             # WorldId, WorldManifest, Portal, rules, system Multiverse, evo
    ├── identity.dol          # PublicKey, Signature, Ownership
    ├── net.dol               # PoseSnapshot, WorldEdit
    └── host.dol              # all sex fun host_* (existing + ABI v1)
host/
├── web/                      # vudo-host.ts extended: wgpu (WebGPU→WebGL2), Pointer Lock, rAF loop, Rapier-wasm
└── native/                   # vudo_vm linker.rs extensions: same ABI over wgpu native + rapier3d
```

Keep `math`, `ecs`, `time` and `player` free of `sex` so they stay pure and testable with `dol-test`. Only `host.dol` and `main.dol` touch effects.

---

## Recommendations: Phased Roadmap

**Phase 0 — Verification spikes (about 1 week).** Before writing 3,000 lines of DOL:
1. Compile `worlds.math` through the direct backend and check whether f32 gene fields lay out (4-byte slots) and whether `+ - * /` on f32 emit `f32.*` ops on both the HIR and AST emitters. If not, this is blocker #1. Fall back to Q16.16 i32 fixed-point for local offsets (deterministic, network-friendly) until floats land.
2. Determine whether gen-typed fields are inline or pointers.
3. Measure VUDO fuel cost of one 60 Hz tick.
4. Measure memory growth per frame under the bump allocator.
5. Confirm the export convention for `frame`.

**Phase 1 — Pure core (2 weeks).** Build math, ecs, time, player and realm as pure DOL. Run them through `dol-check --typecheck`. Generate Rust via `dol-codegen --target rust` and property-test the `law`s there, where floats and allocation are not in question.

**Phase 2 — Host ABI v1 and first light (2–3 weeks).**
- Implement `host_time_monotonic_us`, `host_frame_reset`, `host_input_poll`, `host_pointer_lock`, `host_surface_size`, `host_gpu_create_mesh/material` and `host_gpu_submit` in `host_abi.rs`, `linker.rs` and `vudo-host.ts`.
- Build the web host on wgpu with WebGPU preferred and WebGL2 fallback.
- **Exit test:** a lit, textured cube and a ground plane, with a first-person mouse-look camera, running at 60 Hz in Chrome and in a WebGL2-only browser.

**Phase 3 — Physics and terrain (3 weeks).** Add host-side Rapier (`host_physics_move_character`, `host_physics_raycast`) with the `CharacterController` mirror. Add a heightfield terrain with 32 m chunks, concentric-box streaming and `max_uploads_per_frame`. **Exit test:** walk, jump, climb 45° slopes and slide on steeper ones, across 4 km without jitter (sector plus local coordinates).

**Phase 4 — Realms and portals (2–3 weeks).** Add content-addressed `WorldManifest`, `host_world_fetch` and portal traversal math, rendering destination worlds through portals from cached low-LOD chunks. The `PortalsResolve` and `ReturnPath` rules gate which portals open.

**Phase 5 — Identity and presence (3 weeks).** Add `host_crypto_verify`, signed manifests, portals and edits, `PoseSnapshot` over `host_network_broadcast`/`host_network_recv`, and CRDT `WorldEdit`s. This needs the browser host to stop returning CAPABILITY_DENIED for network calls (a capability-grant UI).

**Phase 6 — Pull hot paths into DOL.** As the compiler gains gene methods on HIR, element assignment and frees, move terrain meshing and transform propagation from host into Spirit code.

**Strategic call on the WASM path.** Run two tracks off the same `.dol` specs:
- **Track A** (`dol-build` → Rust → wasm-bindgen, with a Rust/wgpu shell) gets you a playable prototype in weeks, because Rust supplies floats, frees and wgpu.
- **Track B** (direct backend in the VUDO VM) is the sovereign, capability-sandboxed target, and it hardens as the compiler matures.

Track A de-risks the game design; Track B is the product.

### Language and ABI gaps that block a real-time first-person renderer (priority order)

1. **Floats end-to-end:** confirmed f32/f64 in gene layouts, params, locals and arithmetic on both emitters, plus optional f32 host-ABI params. Without these there is no math layer.
2. **Memory reclamation:** add a `frame`/`region` arena (or `host_frame_reset`) and eventually a free-list allocator. Today "Lists/tuples/closures use a bump allocator that never frees", so any per-frame allocation is a leak that eventually traps.
3. **Value-type gens and fixed arrays:** `[f32; 16]` and inline nested gens (`has position: Vec3` stored inline). These let a `Transform` be 40 contiguous bytes instead of three pointers.
4. **Host-shared layout attribute:** a guaranteed, documented C-like layout for gens passed to `host_*` (field order, alignment, padding), so `RenderItem` is stable across compiler versions.
5. **Entry-point export attribute:** `pub export fun frame(...)`, with a documented host-calls-guest convention, alongside the existing guest-calls-host imports.
6. **HIR coverage:** element assignment, `match`, range `for`, field access and gene methods/constructors. Today these all fall back to the AST emitter per function, which makes performance hard to reason about.
7. **Bit operations and casts** (`<<`, `>>`, `&`, `|`, `as`) on the HIR path, for input bitsets, packing and hashing.
8. **SIMD (`v128`)**, later, for skinning, culling and noise.
9. **Law → test generation:** have `dol-test` turn `law` and `rule` blocks into property tests automatically. The specs above are written so this pays off immediately.

---

## Caveats

- **v0.8.3 verification:** I could not independently confirm the v0.8.3 release or `host_network_recv` from public pages. The newest public sources I found are dated 2026-11-27 to 2026-11-29 (PRs #51, #54, #56). v0.8.3 facts here rest on the CHANGELOG excerpt you supplied. The full 15-name host table was not retrievable; read `src/wasm/host_abi.rs` before writing the `worlds.host` imports, because any signature mismatch is a compile error.
- **f32 support is unverified.** Everything marked ⚠️ depends on it. The ABI's float/int mismatch check proves the compiler models floats, not that the direct backend lays them out in genes.
- **DOL code is unchecked.** The DOL above follows documented v0.8.x keywords and examples but has not been run through `dol-check`. In particular, the exact grammar for in-gen `rule` blocks, the `forall … .` quantifier form inside `rule`/`law`, `as` casts and `return` inside `if` should be verified against `docs/grammar.ebnf`.
- **Trait-generic laws are not checked.** Generic parameters and visibility are parsed but not enforced, so `Self`-generic laws in traits are documentation plus test oracles, not compiler-checked contracts.
- **Browser support:** browser WebGPU coverage changes quickly. Per Wikipedia and the gpuweb implementation-status wiki, Firefox WebGPU on Linux was Nightly-only and on Android behind a flag as of August 2026, hence the mandatory WebGL2 fallback.
- **Effort estimates:** phase durations are planning estimates for a small team, not measured figures.