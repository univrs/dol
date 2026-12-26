// MISSION64 G3: plays worlds/apps/checklist.dol in the VUDO browser player and reads the
// world's own queries after each click. Test-only instrumentation: the page's
// WebAssembly.instantiate is wrapped to keep the instance and the log records the
// player drains (RFC 0010 §3.2); the world is not changed.
import { createRequire } from 'node:module';
const { chromium } = createRequire(import.meta.url)('playwright');
const [port, out] = process.argv.slice(2);
const b = await chromium.launch({ args: ['--disable-features=WebGPU', '--enable-unsafe-swiftshader'] });
const p = await b.newPage({ viewport: { width: 1000, height: 900 }, deviceScaleFactor: 1 });
const logs = [];
p.on('console', m => logs.push(m.type() + ': ' + m.text()));
p.on('pageerror', e => logs.push('pageerror: ' + e.message));
await p.addInitScript(() => {
  // The player drains the world's log after every call, so the window alone holds
  // only the latest records: keep each drained batch, and read drained + window.
  window.__drained = [];
  const wrap = i => {
    const e = i.exports;
    if (!e || !e.toggle) return i;
    const x = Object.assign({}, e);
    if (e.input_log_drain) x.input_log_drain = n => {
      window.__drained.push(new Uint8Array(e.memory.buffer, e.input_log_ptr() + 48, 32 * n).slice());
      return e.input_log_drain(n);
    };
    window.__w = { exports: x };
    return window.__w;
  };
  const keep = r => r.instance ? { module: r.module, instance: wrap(r.instance) } : wrap(r);
  const a = WebAssembly.instantiate, s = WebAssembly.instantiateStreaming;
  WebAssembly.instantiate = (...x) => a.apply(WebAssembly, x).then(keep);
  if (s) WebAssembly.instantiateStreaming = (...x) => s.apply(WebAssembly, x).then(keep);
});
await p.goto(`http://127.0.0.1:${port}/`, { waitUntil: 'load' });
await p.waitForTimeout(5000);
const read = () => p.evaluate(() => {
  const e = window.__w.exports, n = v => Number(v);
  const win = new Uint8Array(e.memory.buffer, e.input_log_ptr() + 48, e.input_log_len() - 48);
  const all = [...window.__drained, win.slice()], kinds = {};
  for (const b of all) {
    const d = new DataView(b.buffer, b.byteOffset, b.length);
    for (let i = 0; i < b.length / 32; i++) { const k = d.getUint16(32 * i + 8, true); if (k & 0x8000) kinds['0x' + k.toString(16)] = (kinds['0x' + k.toString(16)] || 0) + 1; }
  }
  const rules = Object.keys(e).filter(k => k.startsWith('dol_rule.')).filter(k => e[k]() !== 1);
  return { tick: n(e.world_tick()), done: [0, 1, 2, 3].map(i => n(e.item_done(BigInt(i)))), done_count: n(e.done_count()),
           published: n(e.published()), publications: n(e.publication_count()), events: kinds, rules_failing: rules };
});
const v = await p.$('#view'); const r = await v.boundingBox();
const dims = await v.evaluate(c => [c.width, c.height]);
const sx = r.width / dims[0], sy = r.height / dims[1];
const click = async (x, y, label) => {
  await p.mouse.click(r.x + x * sx, r.y + y * sy);
  await p.waitForTimeout(600);
  const s = await read(); steps.push({ click: label, ...s }); return s;
};
const steps = [{ click: 'none (loaded)', ...(await read()) }];
// Direct calls, as a host or page script could make them (RFC 0010 §3.5): each
// returns 2 (queued), never a verdict; the player's next tick applies or refuses
// it, and a refusal is one 0x8006 logged at that tick.
const direct = async (label, fn, args) => {
  const ret = await p.evaluate(([f, a]) => window.__w.exports[f](...a.map(BigInt)), [fn, args]);
  await p.waitForTimeout(600);
  steps.push({ click: label + ' -> ' + ret, ...(await read()) });
};
const hidden = await p.evaluate(() => Object.keys(window.__w.exports).filter(k => /^dol_(action_body|when|sanction|ob|discharge|refuse|vcil|snap)/.test(k)));
await direct('direct publish(1), empty', 'publish', [1]);
await direct('direct publish(2), outsider', 'publish', [2]);
await direct('direct toggle(1, 7)', 'toggle', [1, 7]);
await direct('direct toggle(2, 0)', 'toggle', [2, 0]);
await v.screenshot({ path: out + '-0-start.png' });
const row = i => [240, 80 + 60 * i + 24], pub = [140, 368];
await click(...pub, 'Publish while empty');
for (let i = 0; i < 4; i++) await click(...row(i), `row ${i}`);
await click(...row(1), 'row 1 again (uncheck)');
await v.screenshot({ path: out + '-1-three-done.png' });
await click(...pub, 'Publish with 3 of 4');
await click(...row(1), 'row 1 (recheck)');
await v.screenshot({ path: out + '-1b-ready.png' });
await click(...pub, 'Publish with 4 of 4');
await v.screenshot({ path: out + '-2-published.png' });
await click(...row(0), 'row 0 after publication');
await click(...pub, 'Publish again');
await direct('direct publish(1), again', 'publish', [1]);
await direct('direct toggle(1, 0), published', 'toggle', [1, 0]);
await v.screenshot({ path: out + '-3-final.png' });
console.log(JSON.stringify({ canvas: { css: [r.width, r.height], px: dims }, hidden_exports: hidden, steps }, null, 1));
console.log(logs.filter(l => !/favicon/.test(l)).slice(0, 15).join('\n'));
await b.close();
