# G0 evidence: reproducible baseline (runtime half)

**Result: PASS** · run 2026-12-24 19:29–19:33 CST on GamezHub (WSL2, Linux 6.6). Commits as in [mission.lock.md](../mission.lock.md).

## Environment

| | |
| --- | --- |
| vudo | `4abf481d996ebdfffb1701a3d0cee044e840da4f` (clean detached worktree) |
| dol, for vendor drift checks | `6fc15fd4d2` (clean detached worktree) |
| rustc | 1.99.1 (58cf8f9c3 2026-10-13) |
| node | v22.22.0 |

## Commands

```sh
git -C univrs-vudo worktree add --detach g0 4abf481d99
git -C univrs-dol  worktree add --detach dol-lock 6fc15fd4d2
(cd g0/vudo && cargo build --release -p vudo_cli)
g0/vudo/target/release/vudo version --full
(cd g0 && UNIVRS_DOL_DIR=../dol-lock node demos/test-all.mjs)
```

The browser checks need Playwright. GamezHub had none installed for these runners, so this run used Playwright 1.57 from another checkout (`NODE_PATH=…/learn.univrs.io/node_modules`). A clean checkout needs `npm i playwright` and `npx playwright install chromium` once.

## Results

- Build: exit 0, 72 s wall (release, from a warm cargo cache, so not a cold-build time).
- `vudo version --full`: `compiler: dol 0.9.0`, `vm_commit: 4abf481d…`, `abi: vudo_world_v1`. This matches the lock.
- Demo suite: exit 0, 112.24 s wall, `8/8 demos pass`, vendor drift `8/8 ok` against dol `6fc15fd4`.

```text
abi-conformance  PASS      164/164   0.2s  
cube             PASS        77/77   0.3s  
godseye          PASS      160/160  54.5s  
nexus-polis      PASS        39/39  15.0s  
player           PASS        26/26   0.1s  
principle-one    PASS        16/16  38.0s  
principle-zero   PASS        15/15   4.0s  
world-kernel     PASS        21/21   0.1s  
catalog          PASS            -         build-catalog --check
```

Times are observations, not performance promises (MISSION64 §9).
