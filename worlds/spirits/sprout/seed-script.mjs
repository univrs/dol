// sprout seed script: a 32-byte seed -> the vudo-world-script/1 session that
// grows it. Dependency-free ES module (browsers and Node).
//
// The same JSON is accepted by `vudo test` / `vudo run --script`, the browser
// host (demos/_shared/vudo-host.js: per step clock.advance(dt_us), pushInput
// each event, frame()) and a nexus node (POST /api/spirits with
// kind:"world" and script).
//
// Encoding (format version 1, world.dol `sprout.seed`): step 0 carries four
// key_down events (kind 1) with code 0x5EED0000 + p, p = 0..3. Event p
// carries seed bytes 8p..8p+3 as the little-endian i32 x and bytes
// 8p+4..8p+7 as the little-endian i32 y. Then SPROUT_TICKS more steps
// without events. Every step is SPROUT_DT_US (60 Hz). The first frame()
// starts the guest clock and every later frame runs exactly one tick, so
// tick 1 commits the seed and the session ends on tick SPROUT_TICKS.

/** Seed encoding and session format version (world.dol `sprout.seed.format_version`). */
export const SPROUT_FORMAT_VERSION = 1;
/** Ticks in a growth session (6 s at 60 Hz; world.dol `sprout.session.ticks`). */
export const SPROUT_TICKS = 360;
/** Microseconds per step (world.dol `sprout.session.dt_us`). */
export const SPROUT_DT_US = 16667;
/** Code of seed part 0 (world.dol `sprout.seed.code_base`). */
export const SPROUT_SEED_CODE = 0x5eed0000;
/** Script format tag. */
export const SCRIPT_FORMAT = 'vudo-world-script/1';

/**
 * Parses 64 hex digits (optional 0x prefix) into 32 bytes.
 * @param {string} seedHex
 * @returns {Uint8Array}
 */
export function seedBytes(seedHex) {
  const h = String(seedHex).trim().replace(/^0x/i, '');
  if (!/^[0-9a-fA-F]{64}$/.test(h)) throw new Error('sprout seed must be 64 hex digits (32 bytes)');
  const out = new Uint8Array(32);
  for (let i = 0; i < 32; i++) out[i] = parseInt(h.slice(2 * i, 2 * i + 2), 16);
  return out;
}

/**
 * The four seed-part input events for a seed.
 * @param {string} seedHex
 * @returns {{kind:number, modifiers:number, code:number, x:number, y:number}[]}
 */
export function seedEvents(seedHex) {
  const b = seedBytes(seedHex);
  const dv = new DataView(b.buffer);
  return [0, 1, 2, 3].map((p) => ({
    kind: 1,
    modifiers: 0,
    code: SPROUT_SEED_CODE + p,
    x: dv.getInt32(8 * p, true),
    y: dv.getInt32(8 * p + 4, true),
  }));
}

/**
 * The full vudo-world-script/1 growth session for a seed: SPROUT_TICKS + 1
 * steps of SPROUT_DT_US; the first carries the seed. Ends on tick
 * SPROUT_TICKS.
 * @param {string} seedHex
 * @returns {{format:string, source:string, steps:{dt_us:number, events:object[]}[]}}
 */
export function seedScript(seedHex) {
  const events = seedEvents(seedHex);
  const steps = [{ dt_us: SPROUT_DT_US, events }];
  for (let i = 0; i < SPROUT_TICKS; i++) steps.push({ dt_us: SPROUT_DT_US, events: [] });
  return { format: SCRIPT_FORMAT, source: `sprout seed-script v${SPROUT_FORMAT_VERSION}`, steps };
}
