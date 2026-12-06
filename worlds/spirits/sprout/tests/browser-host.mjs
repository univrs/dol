#!/usr/bin/env node
// Browser-host oracle for sprout: runs every golden of tests/goldens.json on
// the univrs/vudo browser host (demos/_shared/vudo-host.js + spirit-run.js),
// driven the way demos/cube/run.mjs drives the cube: per step advance the
// manual clock by dt_us, push the step's events, frame(). The session is
// seedScript(seed) from seed-script.mjs, which must also equal the committed
// tests/<name>.script.json. Checks the golden tick and state hash, a
// headless replay of the host-input log, the node and meta exports, and a
// negative oracle (a wrong golden is refused, seeds never collide).
//
//   node tests/browser-host.mjs --vudo /path/to/univrs-vudo-checkout

import { readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { seedScript, SPROUT_TICKS } from '../seed-script.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const at = process.argv.indexOf('--vudo');
if (at < 0) {
  console.error('usage: node tests/browser-host.mjs --vudo /path/to/univrs-vudo');
  process.exit(2);
}
const shared = join(resolve(process.argv[at + 1]), 'demos/_shared');
const { WorldHost, CapabilityPolicy, ManualClock, defaultConfig } = await import(pathToFileURL(join(shared, 'vudo-host.js')).href);
const { SpiritRun, replayHeadless } = await import(pathToFileURL(join(shared, 'spirit-run.js')).href);

const bytes = new Uint8Array(readFileSync(join(here, '../sprout.wasm')));
const goldens = JSON.parse(readFileSync(join(here, 'goldens.json'), 'utf8'));
let failed = 0;
const check = (name, ok, detail = '') => {
  if (!ok) failed++;
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name.padEnd(52)} ${detail}`);
};

/** One session on a fresh browser host; returns the run (not disposed). */
async function session(script) {
  const clock = new ManualClock();
  const host = new WorldHost(new CapabilityPolicy('granted'), defaultConfig({ clock }));
  const run = await SpiritRun.create(bytes, { host });
  const init = run.init();
  let frames = 0;
  for (const st of script.steps) {
    clock.advance(st.dt_us);
    for (const e of st.events ?? []) host.pushInput({ ...e });
    if (run.frame(0) === 0) frames++;
  }
  return { run, init, frames };
}

const seen = new Map();
for (const g of goldens.goldens) {
  const script = seedScript(g.seed);
  const committed = JSON.parse(readFileSync(join(here, g.script), 'utf8'));
  check(`[${g.name}] seedScript == ${g.script}`, JSON.stringify(script) === JSON.stringify(committed), `${script.steps.length} steps`);
  const { run, init, frames } = await session(script);
  const hash = run.stateHash(), tick = run.worldTick();
  check(`[${g.name}] init and ${script.steps.length} frames succeed`, init === 0 && frames === script.steps.length, `init ${init}`);
  check(`[${g.name}] golden tick ${g.tick} and state hash`, tick === g.tick && tick === SPROUT_TICKS && hash === g.state_hash, `${hash} @ ${tick}`);
  const x = run.exports, dv = new DataView(x.memory.buffer);
  const n = x.sprout_nodes_count(), p = x.sprout_nodes_ptr(), m = x.sprout_meta_ptr();
  let ok = n > 1 && n <= 512 && dv.getUint16(p + 8, true) === 0xffff;
  for (let i = 1; i < n && ok; i++) {
    const o = p + 16 * i;
    const xx = dv.getInt32(o, true), yy = dv.getInt32(o + 4, true);
    ok = dv.getUint16(o + 8, true) < i && Math.abs(xx) <= 65536 && Math.abs(yy) <= 65536 && dv.getUint16(o + 14, true) === 0 && (dv.getUint8(o + 13) & 0xfe) === 0;
  }
  const seedTag = parseInt(g.seed.slice(6, 8) + g.seed.slice(4, 6) + g.seed.slice(2, 4) + g.seed.slice(0, 2), 16);
  const meta = { palette: dv.getUint8(m), arms: dv.getUint8(m + 1), symmetry: dv.getUint8(m + 2), tag: dv.getUint32(m + 4, true) };
  ok &&= meta.palette < 8 && meta.arms >= 1 && meta.arms <= 7 && meta.arms % meta.symmetry === 0 && meta.tag === seedTag;
  check(`[${g.name}] node and meta records`, ok, `${n} nodes, arms ${meta.arms}, symmetry ${meta.symmetry}, palette ${meta.palette}`);
  const R = await replayHeadless(bytes, run.log);
  check(`[${g.name}] headless replay of the host-input log`, R.hash === hash && R.ticks === tick && R.complete, R.hash.slice(0, 16));
  run.dispose();
  seen.set(hash, g.name);
}

// Negative oracles.
check('seeds never collide in the golden set', seen.size === goldens.goldens.length, `${seen.size} distinct hashes`);
{
  const g = goldens.goldens[0];
  const wrong = g.state_hash.replace(/^./, (c) => (c === '0' ? '1' : '0'));
  const { run } = await session(seedScript(g.seed));
  check('negative: a wrong golden is refused', run.stateHash() !== wrong && run.stateHash() === g.state_hash, `${wrong.slice(0, 16)} != ${run.stateHash().slice(0, 16)}`);
  run.dispose();
  const noSeed = { ...seedScript(g.seed), steps: seedScript(g.seed).steps.map((s) => ({ ...s, events: [] })) };
  const U = await session(noSeed);
  check('negative: no seed input -> unseeded hash, no nodes', U.run.stateHash() !== g.state_hash && U.run.exports.sprout_nodes_count() === 0 && U.run.worldTick() === SPROUT_TICKS, U.run.stateHash().slice(0, 16));
  U.run.dispose();
}

console.log(failed ? `\n${failed} check(s) FAILED` : '\nall checks passed');
process.exit(failed ? 1 : 0);
