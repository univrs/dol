//! The authoritative sprout world: integer-only growth of a mycelial
//! network from a 32-byte seed. The same code runs in `sprout.wasm` and in
//! native tests.
//!
//! The seed picks the parameters ([`Params::from_seed`]): the number of
//! arms (1-7), their rotational symmetry, the palette index, and the growth
//! law (reach, node spacing, curl, wander, branching angle, rhythm and
//! chance, branch speed and life, generations, heartbeat pulse). On the
//! tick that commits the seed, the spore (node 0) germinates and one tip
//! per arm starts on it. Every later tick moves each tip along its curling
//! heading and lays a node each `seg` of distance. Some nodes branch. Speed
//! eases out as `(e^2 + 3e) / 4` with `e = (T - age) / T`, so growth is fast at first, then
//! slower, and every tip has stopped by age `T` (`grow_ticks`).
//!
//! Arms that share a symmetry class share their random streams, so their
//! subtrees are rotated copies. Each arm has its own node and tip budget,
//! so one arm can never starve another and symmetric arms stay symmetric.
//!
//! Every number comes from `world.dol` ([`crate::world_dol`]).

use crate::trig::{cos, sin};
use crate::world_dol::{growth as g, limits};

/// Node capacity (`sprout.limits.max_nodes`).
pub const MAX_NODES: usize = limits::MAX_NODES as usize;
/// Growing-tip capacity (`sprout.limits.max_tips`).
pub const MAX_TIPS: usize = limits::MAX_TIPS as usize;
/// Maximum number of arms.
pub const MAX_ARMS: usize = g::ARM_WEIGHTS.len();
/// 1.0 in the guest's Q8.24 positions.
pub const ONE: i64 = 1 << 24;
/// `Node::parent` of the spore.
pub const NO_PARENT: u16 = 0xFFFF;
/// `Node::flags` bit 0: a growing tip sits on this node.
pub const FLAG_TIP: u8 = 1;
/// Bytes per exported node record.
pub const NODE_BYTES: usize = 16;
/// Bytes per tip in the state record.
pub const TIP_BYTES: usize = 44;
/// Bytes of the meta record.
pub const META_BYTES: usize = 16;

const _: () = assert!(MAX_NODES <= NO_PARENT as usize && MAX_ARMS == 7 && MAX_TIPS >= MAX_ARMS);
const _: () = assert!(core::mem::size_of::<Node>() == NODE_BYTES);

/// One exported node: 16 bytes, little-endian on wasm32 (`world.dol`
/// shape `Node`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Node {
    /// x, Q16.16 world space.
    pub x: i32,
    /// y, Q16.16 world space.
    pub y: i32,
    /// Index of the node it grew from; [`NO_PARENT`] for the spore.
    pub parent: u16,
    /// World tick it appeared on (saturating).
    pub birth_tick: u16,
    /// 0 spore, 1 arm, +1 per branch.
    pub generation: u8,
    /// Bit 0 [`FLAG_TIP`].
    pub flags: u8,
    /// Always 0.
    pub reserved: u16,
}

impl Node {
    /// The 16-byte little-endian record.
    pub fn to_le_bytes(&self) -> [u8; NODE_BYTES] {
        let mut b = [0u8; NODE_BYTES];
        b[0..4].copy_from_slice(&self.x.to_le_bytes());
        b[4..8].copy_from_slice(&self.y.to_le_bytes());
        b[8..10].copy_from_slice(&self.parent.to_le_bytes());
        b[10..12].copy_from_slice(&self.birth_tick.to_le_bytes());
        b[12] = self.generation;
        b[13] = self.flags;
        b[14..16].copy_from_slice(&self.reserved.to_le_bytes());
        b
    }
}

/// A growing tip (authoritative, hashed; not exported as a record).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tip {
    /// Position, Q8.24.
    pub x: i32,
    /// Position, Q8.24.
    pub y: i32,
    /// Heading, binary angle.
    pub heading: u32,
    /// Current turn per tick, binary angle (signed).
    pub curl: i32,
    /// The turn the curl relaxes toward.
    pub bias: i32,
    /// Base speed, Q8.24 per tick (before the ease and the pulse).
    pub v0: i32,
    /// Distance since the last node, Q8.24.
    pub dist: i32,
    /// xorshift32 state (never 0).
    pub rng: u32,
    /// Ticks left to live.
    pub life: u32,
    /// The node the tip grows from (its last node).
    pub head: u16,
    /// Nodes laid by this tip.
    pub steps: u16,
    /// Arm index.
    pub arm: u8,
    /// Generation of the nodes it lays.
    pub generation: u8,
}

impl Tip {
    /// The 44-byte little-endian state record.
    pub fn to_le_bytes(&self) -> [u8; TIP_BYTES] {
        let mut b = [0u8; TIP_BYTES];
        let words = [
            self.x as u32,
            self.y as u32,
            self.heading,
            self.curl as u32,
            self.bias as u32,
            self.v0 as u32,
            self.dist as u32,
            self.rng,
            self.life,
        ];
        for (i, w) in words.iter().enumerate() {
            b[4 * i..4 * i + 4].copy_from_slice(&w.to_le_bytes());
        }
        b[36..38].copy_from_slice(&self.head.to_le_bytes());
        b[38..40].copy_from_slice(&self.steps.to_le_bytes());
        b[40] = self.arm;
        b[41] = self.generation;
        b
    }
}

/// `EASE_INTEGRAL[r]`: the Q16 integral of the ease `(e^2 + 3e) / 4`,
/// `e = r / grow_ticks`, from 0 to `r` ticks before the end of growth.
static EASE_INTEGRAL: [i64; g::GROW_TICKS as usize + 1] = ease_integral();

const fn ease_integral() -> [i64; g::GROW_TICKS as usize + 1] {
    let t = g::GROW_TICKS;
    let mut out = [0i64; g::GROW_TICKS as usize + 1];
    let mut r = 0;
    while r <= t {
        out[r as usize] = (((r * r * r) << 16) / (3 * t * t) + ((3 * r * r) << 16) / (2 * t)) / 4;
        r += 1;
    }
    out
}

/// splitmix64, for deriving the parameters from the seed.
struct Mix(u64);

impl Mix {
    fn from_seed(seed: &[u8; 32]) -> Mix {
        let mut m = Mix(0x5350_524F_5554_3031); // "SPROUT01"
        for w in seed.as_chunks::<8>().0 {
            m.0 ^= u64::from_le_bytes(*w);
            m.next();
        }
        m
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `[lo, hi)` (`lo` if the range is empty).
    fn range(&mut self, (lo, hi): (i64, i64)) -> i64 {
        if hi <= lo {
            return lo;
        }
        lo + (self.next() % (hi - lo) as u64) as i64
    }

    fn below(&mut self, n: u32) -> u32 {
        (self.next() % u64::from(n.max(1))) as u32
    }
}

/// xorshift32 step; returns the new state.
fn xorshift(s: &mut u32) -> u32 {
    let mut x = *s;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *s = x;
    x
}

fn u32_range((lo, hi): (u32, u32)) -> (i64, i64) {
    (i64::from(lo), i64::from(hi))
}

/// The growth parameters a seed picks (derived, so not hashed on their
/// own: the seed is).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Params {
    /// Arms, 1..=7.
    pub arms: u8,
    /// Rotational symmetry order; divides `arms`.
    pub symmetry: u8,
    /// Palette index 0..=7.
    pub palette: u8,
    /// Heading of arm 0.
    pub base: u32,
    /// Arm speed, Q8.24 per tick.
    pub v0: i32,
    /// Distance between nodes, Q8.24.
    pub seg: i32,
    /// Steady turn per tick.
    pub curl: i32,
    /// Random turn per tick (half range).
    pub wander: i32,
    /// Branch angle.
    pub branch_angle: u32,
    /// Every `rhythm`-th node may branch.
    pub rhythm: u16,
    /// Branch chance, Q16.
    pub chance: u32,
    /// Branch speed ratio, Q16.
    pub child_speed: i32,
    /// Branch life ratio, Q16.
    pub child_life: i32,
    /// Deepest generation that may still branch.
    pub max_generation: u8,
    /// Heartbeat amplitude, Q16.
    pub pulse_amp: i32,
    /// Heartbeat phase step per tick, binary angle.
    pub pulse_rate: u32,
    /// Branches turn the other way (S-curves) instead of the same way.
    pub flip_curl: bool,
    /// Nodes per arm.
    pub node_budget: u16,
    /// Tips per arm.
    pub tip_budget: u16,
}

impl Params {
    /// The parameters of `seed`, and per symmetry class its random stream,
    /// curl sign and heading jitter.
    pub fn from_seed(seed: &[u8; 32]) -> (Params, [(u32, i32, u32); MAX_ARMS]) {
        let mut r = Mix::from_seed(seed);
        let total: u32 = g::ARM_WEIGHTS.iter().sum();
        let mut pick = r.below(total);
        let mut arms = MAX_ARMS as u8;
        for (i, &w) in g::ARM_WEIGHTS.iter().enumerate() {
            if pick < w {
                arms = i as u8 + 1;
                break;
            }
            pick -= w;
        }
        let mandala = r.below(1 << 16) < g::MANDALA_CHANCE;
        let partial = match arms {
            4 => 2,
            6 => 2 + r.below(2) as u8,
            _ => 1,
        };
        let symmetry = if arms == 1 || mandala {
            arms
        } else if r.below(2) == 0 {
            partial
        } else {
            1
        };
        let reach = r.range(g::REACH);
        let pulse_period = r.range(g::PULSE_PERIOD);
        let mut p = Params {
            arms,
            symmetry,
            palette: r.below(8) as u8,
            base: r.next() as u32,
            // The ease sums to 11/24 of grow_ticks.
            v0: (reach * 24 / (11 * g::GROW_TICKS)) as i32,
            seg: r.range(g::SEG) as i32,
            curl: r.range(g::CURL) as i32,
            wander: r.range(g::WANDER) as i32,
            branch_angle: r.range(g::BRANCH_ANGLE) as u32,
            rhythm: r.range(u32_range(g::RHYTHM)) as u16,
            chance: r.range(u32_range(g::BRANCH_CHANCE)) as u32,
            child_speed: r.range(g::CHILD_SPEED) as i32,
            child_life: r.range(g::CHILD_LIFE) as i32,
            max_generation: r.range(u32_range(g::MAX_GENERATION)) as u8,
            pulse_amp: r.range(g::PULSE_AMP) as i32,
            pulse_rate: ((1i64 << 32) / pulse_period) as u32,
            flip_curl: r.below(2) == 0,
            node_budget: ((MAX_NODES - 1) / usize::from(arms)) as u16,
            tip_budget: (MAX_TIPS / usize::from(arms)) as u16,
        };
        // Fewer arms: denser, faster, longer-lived branches fill the space.
        let few = i64::from(MAX_ARMS as u8 - arms);
        p.rhythm = (i64::from(p.rhythm) - few / g::FEW_ARM_RHYTHM).max(1) as u16;
        p.child_speed =
            (i64::from(p.child_speed) + few * g::FEW_ARM_SPEED).min(g::CHILD_SPEED.1) as i32;
        p.child_life =
            (i64::from(p.child_life) + few * g::FEW_ARM_LIFE).min(g::CHILD_LIFE.1) as i32;
        let spin = if r.below(2) == 0 { 1 } else { -1 };
        let spacing = (1u64 << 32) / u64::from(arms);
        let mut classes = [(0u32, 0i32, 0u32); MAX_ARMS];
        for c in classes.iter_mut().take(usize::from(arms / symmetry)) {
            let rng = (r.next() as u32) | 1;
            let sign = if mandala || r.below(3) > 0 {
                spin
            } else {
                -spin
            };
            // Up to a sixth of the spacing either way (none for a mandala).
            let jitter = if mandala {
                0
            } else {
                ((r.next() % (spacing / 3 + 1)) as u32).wrapping_sub((spacing / 6) as u32)
            };
            *c = (rng, sign, jitter);
        }
        (p, classes)
    }

    /// The 16-byte meta record.
    pub fn meta(&self, seed: &[u8; 32]) -> [u8; META_BYTES] {
        let mut m = [0u8; META_BYTES];
        m[0] = self.palette;
        m[1] = self.arms;
        m[2] = self.symmetry;
        m[4..8].copy_from_slice(&seed[0..4]);
        m
    }
}

/// Per-arm bookkeeping during one tick.
#[derive(Default)]
struct ArmLoad {
    tips: [u16; MAX_ARMS],
    reserved: [u64; MAX_ARMS],
}

/// The world: tick, seed, the network and its growing tips.
#[derive(Clone, Debug)]
pub struct World {
    tick: u64,
    seed_tick: u64,
    seed: [u8; 32],
    params: Params,
    meta: [u8; META_BYTES],
    nodes: [Node; MAX_NODES],
    node_count: usize,
    tips: [Tip; MAX_TIPS],
    tip_count: usize,
    arm_nodes: [u16; MAX_ARMS],
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl World {
    /// The unseeded world at tick 0.
    pub fn new() -> World {
        World {
            tick: 0,
            seed_tick: 0,
            seed: [0; 32],
            params: Params::default(),
            meta: [0; META_BYTES],
            nodes: [Node::default(); MAX_NODES],
            node_count: 0,
            tips: [Tip::default(); MAX_TIPS],
            tip_count: 0,
            arm_nodes: [0; MAX_ARMS],
        }
    }

    /// Committed tick.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// The tick that committed the seed, `None` while unseeded.
    pub fn seed_tick(&self) -> Option<u64> {
        (self.seed_tick != 0).then_some(self.seed_tick)
    }

    /// The seed (zero while unseeded).
    pub fn seed(&self) -> &[u8; 32] {
        &self.seed
    }

    /// The parameters (all zero while unseeded).
    pub fn params(&self) -> &Params {
        &self.params
    }

    /// The meta record (all zero while unseeded).
    pub fn meta(&self) -> &[u8; META_BYTES] {
        &self.meta
    }

    /// The nodes, in birth order.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes[..self.node_count]
    }

    /// The growing tips.
    pub fn tips(&self) -> &[Tip] {
        &self.tips[..self.tip_count]
    }

    /// Nodes laid per arm.
    pub fn arm_nodes(&self) -> &[u16; MAX_ARMS] {
        &self.arm_nodes
    }

    /// One tick. `seed` is the collected seed input, if complete; it is
    /// committed only by an unseeded world.
    pub fn step(&mut self, seed: Option<[u8; 32]>) {
        self.tick += 1;
        if self.seed_tick == 0 {
            if let Some(s) = seed {
                self.germinate(s);
            }
            return;
        }
        self.grow();
    }

    fn birth_tick(&self) -> u16 {
        self.tick.min(u64::from(u16::MAX)) as u16
    }

    fn germinate(&mut self, seed: [u8; 32]) {
        let (p, classes) = Params::from_seed(&seed);
        self.seed_tick = self.tick;
        self.seed = seed;
        self.params = p;
        self.meta = p.meta(&seed);
        let per = usize::from(p.arms / p.symmetry);
        let spacing = (1u64 << 32) / u64::from(p.arms);
        let heading = |arm: usize| {
            p.base
                .wrapping_add((spacing * arm as u64) as u32)
                .wrapping_add(classes[arm % per].2)
        };
        // A lone arm starts behind the centre, so the network is centred.
        let (sx, sy) = if p.arms == 1 {
            let h = heading(0);
            (
                -((g::LONE_OFFSET * i64::from(cos(h))) >> 16) as i32,
                -((g::LONE_OFFSET * i64::from(sin(h))) >> 16) as i32,
            )
        } else {
            (0, 0)
        };
        self.nodes[0] = Node {
            x: sx >> 8,
            y: sy >> 8,
            parent: NO_PARENT,
            birth_tick: self.birth_tick(),
            flags: FLAG_TIP,
            ..Node::default()
        };
        self.node_count = 1;
        for arm in 0..usize::from(p.arms) {
            let (rng, sign, _) = classes[arm % per];
            self.tips[arm] = Tip {
                x: sx,
                y: sy,
                heading: heading(arm),
                curl: sign * p.curl,
                bias: sign * p.curl,
                v0: p.v0,
                rng,
                life: g::GROW_TICKS as u32,
                head: 0,
                arm: arm as u8,
                generation: 1,
                ..Tip::default()
            };
        }
        self.tip_count = usize::from(p.arms);
    }

    /// Q16 speed factor at `age`: ease-out times the heartbeat.
    fn speed_factor(&self, age: u64) -> i64 {
        let t = g::GROW_TICKS;
        let age = age.min(t as u64) as i64;
        let e = ((t - age) << 16) / t;
        // Mostly linear with a quadratic tail: (e^2 + 3e) / 4.
        let ease = (((e * e) >> 16) + 3 * e) >> 2;
        let phase = (age as u32).wrapping_mul(self.params.pulse_rate);
        let pulse = 65536 + ((i64::from(self.params.pulse_amp) * i64::from(sin(phase))) >> 16);
        (ease * pulse) >> 16
    }

    /// Nodes a tip with base speed `v0` and `life` ticks left is expected
    /// to lay from `age` on: the integral of the ease (the heartbeat
    /// averages out) times `v0`, over `seg`.
    fn projected_nodes(&self, v0: i32, life: u32, age: u64) -> u64 {
        let t = g::GROW_TICKS;
        let a = t - age.min(t as u64) as i64;
        let b = (a - i64::from(life)).max(0);
        let integral = |r: i64| EASE_INTEGRAL[r as usize];
        let dist = (i64::from(v0) * (integral(a) - integral(b))) >> 16;
        (dist / i64::from(self.params.seg.max(1))) as u64
    }

    fn grow(&mut self) {
        if self.tip_count == 0 {
            return;
        }
        let age = self.tick - self.seed_tick;
        let factor = self.speed_factor(age);
        for i in 0..self.tip_count {
            let h = usize::from(self.tips[i].head);
            self.nodes[h].flags &= !FLAG_TIP;
        }
        // Per arm: live tips, and the nodes they are still expected to lay.
        let mut load = ArmLoad::default();
        for t in &self.tips[..self.tip_count] {
            let a = usize::from(t.arm);
            load.tips[a] += 1;
            load.reserved[a] += self.projected_nodes(t.v0, t.life, age) * 9 / 8;
        }
        let mut born = [Tip::default(); MAX_TIPS];
        let mut born_count = 0;
        let mut kept = 0;
        for i in 0..self.tip_count {
            let mut t = self.tips[i];
            if self.advance(&mut t, (age, factor), &mut load, &mut born, &mut born_count) {
                self.tips[kept] = t;
                kept += 1;
            }
        }
        for b in &born[..born_count] {
            if kept < MAX_TIPS {
                self.tips[kept] = *b;
                kept += 1;
            }
        }
        self.tip_count = kept;
        for i in 0..self.tip_count {
            let h = usize::from(self.tips[i].head);
            self.nodes[h].flags |= FLAG_TIP;
        }
    }

    /// Moves one tip; false if it stopped.
    fn advance(
        &mut self,
        t: &mut Tip,
        (age, factor): (u64, i64),
        arm: &mut ArmLoad,
        born: &mut [Tip; MAX_TIPS],
        born_count: &mut usize,
    ) -> bool {
        let p = self.params;
        if t.life == 0 {
            return false;
        }
        t.life -= 1;
        let v = (i64::from(t.v0) * factor) >> 16;
        if v < g::MIN_SPEED {
            return false;
        }
        let w = p.wander as u32;
        let d = (xorshift(&mut t.rng) % (2 * w + 1)) as i32 - p.wander;
        t.curl = t.curl.wrapping_add(d);
        t.curl -= (t.curl - t.bias) / 8;
        t.heading = t.heading.wrapping_add(t.curl as u32);
        let x = i64::from(t.x) + ((v * i64::from(cos(t.heading))) >> 16);
        let y = i64::from(t.y) + ((v * i64::from(sin(t.heading))) >> 16);
        if x * x + y * y > g::RADIUS_MAX * g::RADIUS_MAX {
            return false;
        }
        t.x = x as i32;
        t.y = y as i32;
        t.dist += v as i32;
        if t.dist < p.seg {
            return true;
        }
        t.dist -= p.seg;
        let a = usize::from(t.arm);
        let used = self.arm_nodes[a];
        if used >= p.node_budget || self.node_count >= MAX_NODES {
            return false;
        }
        let idx = self.node_count;
        self.nodes[idx] = Node {
            x: t.x >> 8,
            y: t.y >> 8,
            parent: t.head,
            birth_tick: self.birth_tick(),
            generation: t.generation,
            flags: 0,
            reserved: 0,
        };
        self.node_count += 1;
        self.arm_nodes[a] = used + 1;
        t.head = idx as u16;
        t.steps = t.steps.wrapping_add(1);
        if t.generation > p.max_generation
            || !t.steps.is_multiple_of(p.rhythm)
            || arm.tips[a] >= p.tip_budget
            || *born_count >= MAX_TIPS
        {
            return true;
        }
        // Fewer arms branch more.
        let chance = u64::from(p.chance) * (10 - u64::from(p.arms)) / 6;
        let roll = xorshift(&mut t.rng);
        if u64::from(roll & 0xFFFF) >= chance {
            return true;
        }
        // A branch must fit the arm's node budget next to what its live
        // tips are still expected to lay, so no arm runs out mid-growth.
        let v0 = ((i64::from(t.v0) * i64::from(p.child_speed)) >> 16) as i32;
        let life = ((u64::from(t.life) * p.child_life as u64) >> 16) as u32;
        // An eighth of headroom: the projection ignores the heartbeat.
        let need = self.projected_nodes(v0, life, age) * 9 / 8;
        if u64::from(used) + 1 + arm.reserved[a] + need > u64::from(p.node_budget) {
            return true;
        }
        let spread = p.branch_angle / 4;
        let angle = p.branch_angle - spread / 2 + xorshift(&mut t.rng) % (spread + 1);
        let side = roll & 0x1_0000 != 0;
        let (turn, back) = if side {
            (angle, ((angle as u64 * g::DEFLECT as u64) >> 16) as u32)
        } else {
            (
                angle.wrapping_neg(),
                (((angle as u64 * g::DEFLECT as u64) >> 16) as u32).wrapping_neg(),
            )
        };
        let mut child_rng = xorshift(&mut t.rng) ^ 0x9E37_79B9;
        if child_rng == 0 {
            child_rng = 1;
        }
        let bias = if p.flip_curl { -t.bias } else { t.bias };
        born[*born_count] = Tip {
            x: t.x,
            y: t.y,
            heading: t.heading.wrapping_add(turn),
            curl: bias,
            bias,
            v0,
            dist: 0,
            rng: child_rng,
            life,
            head: t.head,
            steps: 0,
            arm: t.arm,
            generation: t.generation + 1,
        };
        *born_count += 1;
        arm.tips[a] += 1;
        arm.reserved[a] += need;
        t.heading = t.heading.wrapping_sub(back);
        true
    }

    /// Appends the canonical state body (see the README, "State hash").
    pub fn encode_body(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(b"SPRT");
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&self.tick.to_le_bytes());
        out.extend_from_slice(&self.seed_tick.to_le_bytes());
        out.extend_from_slice(&self.seed);
        out.extend_from_slice(&self.meta);
        out.extend_from_slice(&(self.node_count as u32).to_le_bytes());
        out.extend_from_slice(&(self.tip_count as u32).to_le_bytes());
        for n in self.arm_nodes {
            out.extend_from_slice(&n.to_le_bytes());
        }
        out.extend_from_slice(&[0, 0]);
        for n in self.nodes() {
            out.extend_from_slice(&n.to_le_bytes());
        }
        for t in self.tips() {
            out.extend_from_slice(&t.to_le_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A spread of seeds: splitmix of the index.
    fn seeds(n: u64) -> impl Iterator<Item = [u8; 32]> {
        (0..n).map(|i| {
            let mut m = Mix(i);
            let mut s = [0u8; 32];
            for c in s.chunks_mut(8) {
                c.copy_from_slice(&m.next().to_le_bytes());
            }
            s
        })
    }

    fn grown(seed: [u8; 32]) -> World {
        let mut w = World::new();
        w.step(Some(seed));
        for _ in 1..360 {
            w.step(None);
        }
        w
    }

    #[test]
    fn unseeded_world_only_ticks() {
        let mut w = World::new();
        for _ in 0..10 {
            w.step(None);
        }
        assert_eq!(w.tick(), 10);
        assert_eq!(w.seed_tick(), None);
        assert!(w.nodes().is_empty() && w.tips().is_empty());
        assert_eq!(w.meta(), &[0; META_BYTES]);
    }

    #[test]
    fn networks_are_well_formed() {
        for seed in seeds(48) {
            let w = grown(seed);
            let p = w.params();
            let n = w.nodes();
            assert!(n.len() > 50 && n.len() <= MAX_NODES, "{}", n.len());
            assert_eq!(n[0].parent, NO_PARENT);
            assert_eq!((n[0].generation, n[0].birth_tick), (0, 1));
            let r_max = g::RADIUS_MAX >> 8;
            for (i, node) in n.iter().enumerate().skip(1) {
                let parent = &n[usize::from(node.parent)];
                assert!(usize::from(node.parent) < i, "append only, parents first");
                assert!(node.birth_tick >= parent.birth_tick);
                assert!(node.generation >= parent.generation.max(1));
                assert!(node.generation <= parent.generation + 1);
                let (x, y) = (i64::from(node.x), i64::from(node.y));
                assert!(x * x + y * y <= r_max * r_max);
                assert_eq!((node.reserved, node.flags & !FLAG_TIP), (0, 0));
            }
            // Settled: no tip is left, so no node is flagged.
            assert!(w.tips().is_empty());
            assert!(n.iter().all(|x| x.flags == 0));
            assert!(n.iter().all(|x| x.birth_tick <= g::GROW_TICKS as u16 + 1));
            // Per-arm budgets add up to the nodes.
            let used: u32 = w.arm_nodes().iter().map(|&a| u32::from(a)).sum();
            assert_eq!(used as usize + 1, n.len());
            assert!(w.arm_nodes().iter().all(|&a| a <= p.node_budget));
            assert_eq!(p.arms % p.symmetry, 0);
            assert_eq!(&w.meta()[..3], &[p.palette, p.arms, p.symmetry]);
            assert_eq!(&w.meta()[4..8], &seed[..4]);
        }
    }

    #[test]
    fn tips_are_flagged_while_growing() {
        let mut w = World::new();
        w.step(Some([9; 32]));
        for _ in 0..60 {
            w.step(None);
            let heads: Vec<u16> = w.tips().iter().map(|t| t.head).collect();
            for (i, n) in w.nodes().iter().enumerate() {
                assert_eq!(n.flags & FLAG_TIP != 0, heads.contains(&(i as u16)));
            }
        }
    }

    #[test]
    fn seeds_pick_every_arm_count_palette_and_symmetry() {
        let mut arms = [0; 8];
        let mut palettes = [0; 8];
        let (mut mandala, mut organic) = (0, 0);
        for seed in seeds(400) {
            let (p, _) = Params::from_seed(&seed);
            arms[usize::from(p.arms)] += 1;
            palettes[usize::from(p.palette)] += 1;
            if p.arms > 1 && p.symmetry == p.arms {
                mandala += 1;
            }
            if p.arms > 1 && p.symmetry == 1 {
                organic += 1;
            }
        }
        assert_eq!(arms[0], 0);
        assert!(arms[1..].iter().all(|&n| n > 0), "{arms:?}");
        assert!(palettes.iter().all(|&n| n > 0), "{palettes:?}");
        assert!(mandala > 40 && organic > 100, "{mandala} {organic}");
    }

    #[test]
    fn symmetric_arms_grow_rotated_copies() {
        let seed = seeds(400)
            .find(|s| {
                let (p, _) = Params::from_seed(s);
                p.arms == 4 && p.symmetry == 4
            })
            .unwrap();
        let w = grown(seed);
        let a = w.arm_nodes();
        assert!(a[..4].iter().all(|&n| n == a[0]), "{a:?}");
    }

    #[test]
    fn deterministic_and_seed_sensitive() {
        let a = grown([1; 32]);
        let b = grown([1; 32]);
        let mut flipped = [1; 32];
        flipped[31] ^= 1;
        let c = grown(flipped);
        let body = |w: &World| {
            let mut v = Vec::new();
            w.encode_body(&mut v);
            v
        };
        assert_eq!(body(&a), body(&b));
        assert_ne!(body(&a), body(&c));
        assert_ne!(a.nodes(), c.nodes());
    }
}
