#!/usr/bin/env node
// Preview sprout networks: runs sprout.wasm on a minimal vudo_world_v1 host
// shim (clock + input only) through seedScript(seed), then writes the final
// network to /tmp/sprout-preview-<first 8 hex digits>.svg (and .png with
// --png). Node, no dependencies.
//
//   node preview.mjs [--png] [--wasm sprout.wasm] <seedHex>...
//   node preview.mjs --random 6

import { readFileSync, writeFileSync } from 'node:fs';
import { deflateSync } from 'node:zlib';
import { randomBytes } from 'node:crypto';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { seedScript, SPROUT_TICKS } from './seed-script.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);
const flag = (f) => { const i = args.indexOf(f); if (i < 0) return null; const v = args[i + 1]; args.splice(i, 2); return v; };
const png = args.includes('--png');
if (png) args.splice(args.indexOf('--png'), 1);
const wasmPath = flag('--wasm') ?? join(here, 'sprout.wasm');
const random = flag('--random');
const seeds = random ? Array.from({ length: Number(random) }, () => randomBytes(32).toString('hex')) : args;

/** Runs one session; returns the guest's exports and memory at the end. */
export async function runSprout(bytes, script) {
  let now = 0n;
  let queue = [];
  let seq = 0;
  let mem;
  const imports = {
    vudo_world_v1: {
      host_time_monotonic_us: () => now,
      host_input_poll: (bp, bc, rp, rl) => {
        const dv = new DataView(mem.buffer);
        const required = 16 + 32 * queue.length;
        const res = (status, len) => {
          dv.setUint16(rp, 1, true); dv.setUint16(rp + 2, 0, true); dv.setUint32(rp + 4, 24, true);
          dv.setInt32(rp + 8, status, true); dv.setUint32(rp + 12, len, true);
          dv.setUint32(rp + 16, required, true); dv.setUint32(rp + 20, 0, true);
          return status;
        };
        if (rl < 24) return -2;
        if (bc < required) return res(-8, 0);
        dv.setUint16(bp, 1, true); dv.setUint16(bp + 2, 0, true); dv.setUint32(bp + 4, required, true);
        dv.setUint32(bp + 8, queue.length, true); dv.setUint32(bp + 12, 0, true);
        queue.forEach((e, i) => {
          const o = bp + 16 + 32 * i;
          dv.setUint16(o, e.kind, true); dv.setUint16(o + 2, e.modifiers ?? 0, true);
          dv.setUint32(o + 4, e.code >>> 0, true); dv.setUint32(o + 8, seq++, true);
          dv.setUint32(o + 12, 0, true); dv.setBigInt64(o + 16, now, true);
          dv.setInt32(o + 24, e.x ?? 0, true); dv.setInt32(o + 28, e.y ?? 0, true);
        });
        queue = [];
        return res(0, required);
      },
    },
  };
  const { instance } = await WebAssembly.instantiate(bytes, imports);
  const x = instance.exports;
  mem = x.memory;
  if (x.init() !== 0) throw new Error('init failed');
  for (const st of script.steps) {
    now += BigInt(st.dt_us);
    queue.push(...(st.events ?? []));
    if (x.frame() !== 0) throw new Error('frame failed');
  }
  return x;
}

/** Decodes the node and meta records. */
export function readNetwork(x) {
  const dv = new DataView(x.memory.buffer);
  const p = x.sprout_nodes_ptr(), n = x.sprout_nodes_count();
  const nodes = [];
  for (let i = 0; i < n; i++) {
    const o = p + 16 * i;
    nodes.push({
      x: dv.getInt32(o, true) / 65536, y: dv.getInt32(o + 4, true) / 65536,
      parent: dv.getUint16(o + 8, true), birth: dv.getUint16(o + 10, true),
      gen: dv.getUint8(o + 12), flags: dv.getUint8(o + 13),
    });
  }
  const m = x.sprout_meta_ptr();
  const meta = { palette: dv.getUint8(m), arms: dv.getUint8(m + 1), symmetry: dv.getUint8(m + 2), seedTag: dv.getUint32(m + 4, true) };
  const hp = x.state_hash_ptr();
  const hash = Buffer.from(new Uint8Array(x.memory.buffer, hp, 32)).toString('hex');
  return { nodes, meta, hash, tick: Number(x.world_tick()) };
}

const PALETTES = [[232, 194, 90], [244, 215, 124], [185, 160, 108], [243, 236, 216], [226, 170, 72], [214, 190, 140], [240, 205, 110], [198, 172, 96]];
const SIZE = 800;
const px = (v) => (v + 1) * SIZE / 2;
const py = (v) => (1 - v) * SIZE / 2;
const width = (gen) => Math.max(0.7, 3.2 - 0.55 * gen);

function svg({ nodes, meta, hash, tick }, seed) {
  const [r, g, b] = PALETTES[meta.palette];
  const col = `rgb(${r},${g},${b})`;
  const lines = nodes.filter((n) => n.parent !== 0xffff).map((n) => {
    const q = nodes[n.parent];
    return `<line x1="${px(q.x).toFixed(1)}" y1="${py(q.y).toFixed(1)}" x2="${px(n.x).toFixed(1)}" y2="${py(n.y).toFixed(1)}" stroke-width="${width(n.gen).toFixed(2)}" stroke-opacity="${(1 - 0.08 * n.gen).toFixed(2)}"/>`;
  }).join('\n');
  const dots = nodes.map((n) => `<circle cx="${px(n.x).toFixed(1)}" cy="${py(n.y).toFixed(1)}" r="${(n.parent === 0xffff ? 7 : n.flags & 1 ? 3 : width(n.gen) * 0.8).toFixed(2)}"/>`).join('\n');
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${SIZE}" height="${SIZE}" viewBox="0 0 ${SIZE} ${SIZE}">
<rect width="100%" height="100%" fill="#080808"/>
<g stroke="${col}" stroke-linecap="round" fill="none">
${lines}
</g>
<g fill="${col}">
${dots}
</g>
<text x="12" y="${SIZE - 14}" fill="#b9a06c" font-family="monospace" font-size="12">seed ${seed.slice(0, 16)}… arms ${meta.arms} sym ${meta.symmetry} palette ${meta.palette} nodes ${nodes.length} tick ${tick} hash ${hash.slice(0, 16)}</text>
</svg>
`;
}

/** Tiny additive rasterizer (soft round brush) for a PNG preview. */
function raster({ nodes, meta }) {
  const S = SIZE, img = new Float32Array(S * S);
  const stamp = (cx, cy, rad, a) => {
    const R = Math.ceil(rad + 1.5);
    for (let y = Math.max(0, Math.floor(cy - R)); y <= Math.min(S - 1, Math.ceil(cy + R)); y++) {
      for (let x = Math.max(0, Math.floor(cx - R)); x <= Math.min(S - 1, Math.ceil(cx + R)); x++) {
        const d = Math.hypot(x - cx, y - cy);
        const c = Math.min(1, Math.max(0, rad + 0.5 - d));
        if (c > 0) img[y * S + x] = Math.max(img[y * S + x], a * c);
      }
    }
  };
  for (const n of nodes) {
    if (n.parent === 0xffff) { stamp(px(n.x), py(n.y), 6, 1); continue; }
    const q = nodes[n.parent];
    const x0 = px(q.x), y0 = py(q.y), x1 = px(n.x), y1 = py(n.y);
    const steps = Math.max(1, Math.ceil(Math.hypot(x1 - x0, y1 - y0) * 2));
    for (let i = 0; i <= steps; i++) stamp(x0 + (x1 - x0) * i / steps, y0 + (y1 - y0) * i / steps, width(n.gen) / 2, 1 - 0.08 * n.gen);
    stamp(x1, y1, n.flags & 1 ? 2.5 : width(n.gen) * 0.7, 1);
  }
  const [r, g, b] = PALETTES[meta.palette];
  const raw = Buffer.alloc(S * (S * 3 + 1));
  for (let y = 0; y < S; y++) {
    raw[y * (S * 3 + 1)] = 0;
    for (let x = 0; x < S; x++) {
      const a = img[y * S + x], o = y * (S * 3 + 1) + 1 + x * 3;
      raw[o] = 8 + (r - 8) * a; raw[o + 1] = 8 + (g - 8) * a; raw[o + 2] = 8 + (b - 8) * a;
    }
  }
  const crcT = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
  const crc = (buf) => { let c = 0xffffffff; for (const v of buf) c = crcT[(c ^ v) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
  const chunk = (type, data) => {
    const t = Buffer.concat([Buffer.from(type), data]);
    const len = Buffer.alloc(4); len.writeUInt32BE(data.length);
    const c = Buffer.alloc(4); c.writeUInt32BE(crc(t));
    return Buffer.concat([len, t, c]);
  };
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(S, 0); ihdr.writeUInt32BE(S, 4); ihdr[8] = 8; ihdr[9] = 2;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const bytes = readFileSync(wasmPath);
  for (const seed of seeds) {
    const net = readNetwork(await runSprout(bytes, seedScript(seed)));
    const base = `/tmp/sprout-preview-${seed.replace(/^0x/, '').slice(0, 8)}`;
    writeFileSync(`${base}.svg`, svg(net, seed));
    if (png) writeFileSync(`${base}.png`, raster(net));
    const gens = Math.max(...net.nodes.map((n) => n.gen));
    const last = Math.max(...net.nodes.map((n) => n.birth));
    console.log(`${base}.svg  seed ${seed} arms ${net.meta.arms} sym ${net.meta.symmetry} palette ${net.meta.palette} nodes ${net.nodes.length} gens ${gens} last birth ${last}/${SPROUT_TICKS} tick ${net.tick} hash ${net.hash}`);
  }
}
