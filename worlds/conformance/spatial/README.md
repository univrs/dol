# Spatial goldens (P5)

RFC 0003 Phase P5, "Spatial: sectors, transforms, movement". The normative text is `worlds/kernel/SPEC.md` §10. Every file is checked by `worlds/kernel/tests/spatial_conformance.rs`.

Text vectors hold one case per line as decimal integers, so an independent implementation (Track B) can print the same lines and diff them. `.hex` files are lowercase hex with a trailing newline.

| File | Content | Test |
|---|---|---|
| `normalize.txt` | `new <sector×3> <local×3> -> <sector×3> <local×3>`: WorldPosA normalization (§10.2), including the +512 m tie, −512 m staying put, `i32::MIN`/`MAX` locals, multi-sector carries and borrows, sector ±2^40, and the `i64::MAX`/`MIN` sector edges. A `walk` line holds 100,000 carry-crossing steps, and a `delta` line an exact difference. | `sp01` |
| `quaternion.txt` | `qN` inputs (Q2.30 xyzw); `mul qA qB` for all 64 pairs, `normalize`, `matrix` (row-major Q2.30) and `rotate` (Q16.16 raw deltas, including sector-scale ones) (§10.3, §10.4). | `sp02` |
| `sincos.txt` | `sincos <angle u32> <sin> <cos>` for 77 binary angles (cardinals, neighbours of cardinals, octants, pseudo-random), then the maximum error against f64 in units of 2^−30 (§10.5). | `sp03` |
| `yaw_table_sha256.hex` | SHA-256 of `QuatA::from_yaw(h)` for every `h` in `0..=65535`, as 4 × i32 little-endian each. | `sp03` |
| `hierarchy.txt` | Local and global transforms (`sector×3 local×3 rot×4 scale`) of a spinning sun (scale 1.5, sector (2^40, −3, 2^41)) → spinning planet 3·10^8 m out → moon chain on ticks 1–4 (§10.6). | `sp05` |
| `manifest_world_id.hex` | `WorldId` of the spatial fixture manifest (manifest record 1.1). | `sp08` |
| `small_spatial_world_snapshot.hex` | Full snapshot 1.1 bytes of the fixture world after script ticks 1–3 (4 spatial entities; §10.9). | `sp08` |
| `ten_thousand_ticks.hex` | State hash after the 10,000-tick spatial script (§10.12). The test also restores the tick-5000 snapshot and replays to 10,000. | `sp09` |

Not stored as files, but asserted in the same test file:

- `sp04`: `isqrt_u128` bounds (0 to `u128::MAX`), and `move_delta`: forward/right at heading 0, opposite bits cancelling, the 1/√2 diagonal, heading 16384 facing −X.
- `sp06`: cycle rejection leaves the state unchanged. Also covers re-parenting, `TooDeep`, and `HasChildren` on despawn.
- `sp07`, the jitter test. The same 1,200 ticks of movement and hierarchy at sector 0 and at sector ±2^40 give bit-identical camera-relative traces. Presentation error within 4 km of the eye is under 0.5 mm, up to sector `i64::MAX − 8`.
- `sp10`: input validation, the HierarchyPropagation schedule rule, 172-byte arena slot records, and spatial RenderPackets never changing hashes.

The fixture manifest and script are in `SPEC.md` §10.12. To regenerate, run `WORLD_KERNEL_BLESS=1 cargo test --test spatial_conformance` in `worlds/kernel`. Do this only with a kernel or record version bump (§7).
