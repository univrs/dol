#!/usr/bin/env node
// Writes tests/<name>.script.json for every seed in tests/goldens.json from
// seedScript() (seed-script.mjs). With --check, fails if a committed script
// differs from what seedScript() produces now.
//
//   node tests/gen-scripts.mjs [--check]

import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { seedScript, SPROUT_TICKS, SPROUT_FORMAT_VERSION } from '../seed-script.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const check = process.argv.includes('--check');
const goldens = JSON.parse(readFileSync(join(here, 'goldens.json'), 'utf8'));
if (goldens.ticks !== SPROUT_TICKS || goldens.format_version !== SPROUT_FORMAT_VERSION) {
  throw new Error(`goldens.json is for ticks ${goldens.ticks} / format ${goldens.format_version}`);
}
let bad = 0;
for (const g of goldens.goldens) {
  const path = join(here, g.script);
  const text = JSON.stringify(seedScript(g.seed)) + '\n';
  if (check) {
    const ok = existsSync(path) && readFileSync(path, 'utf8') === text;
    console.log(`${ok ? 'ok  ' : 'DIFF'} ${g.script}`);
    if (!ok) bad++;
  } else {
    writeFileSync(path, text);
    console.log(`wrote ${g.script}`);
  }
}
if (bad) process.exit(1);
