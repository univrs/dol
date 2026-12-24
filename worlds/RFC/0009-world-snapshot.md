# RFC 0009: Snapshot and restore for DOL worlds

Version 0.1.0 · Draft (implemented in dol) · 2026-12-24 · Roadmap: the snapshot export V6 phase 2 (vudo) asked for · Builds on RFC 0003 (0.2.2) §7, RFC 0007 (0.1.1), RFC 0008 (0.1.2)

## 1. Summary

A world compiled from DOL can save its state and restore it, in the same
module or in a **changed** one. That is what V6 phase 2 needs: a fork with
a changed module, parameter or norm set cannot replay the parent's history,
so it starts from the parent's state at tick T.

A world opts in by defining one hook:

```dol
sex fun restored() {
    commit()      // rebuild what the world derives from its state, such as its hash
}
```

The compiler then adds the four exports hand-written worlds (godseye, the
Rust Spirit runtime) already have, so the VM treats both kinds alike:

| Export | Meaning |
|---|---|
| `snapshot() -> i32` | Writes the snapshot; returns its length |
| `snapshot_ptr() -> i32` | Points at the snapshot |
| `scratch_ptr(len: i32) -> i32` | A buffer of at least `len` bytes for the host to write a snapshot into; 0 when `len` is negative or larger than any snapshot this module accepts |
| `restore(len: i32) -> i32` | Restores the snapshot in the buffer; returns `SUCCESS` (0), `INVALID_ARGUMENT` (-2) or `VERSION_MISMATCH` (-5) |

Snapshot and scratch share one buffer, sized when the module is compiled.
A world without `restored()` gets none of this and compiles to the same
bytes as before.

## 2. Contents and layout

The snapshot holds the world's **named state**:

- every `sex var`, by name, type and value;
- the committed tick, when the world has the rule log (RFC 0007);
- the open obligations (RFC 0008 §5), keyed by their norm.

`mem_static` buffers are scratch, such as hash work areas, and are not
saved. A world that keeps state in one must rebuild it in `restored()` or
keep it in `sex var`s. The VCIL log is a record, not state: after a restore
it restarts at the restored tick + 1, as in the Rust Spirit runtime.

Version 1, little-endian, every entry 8-byte aligned:

| Offset | Field |
|---|---|
| 0 | magic `DOLS` |
| 4 | version (u32) = 1 |
| 8 | variable count (u32) |
| 12 | open obligation count (u32) |
| 16 | committed tick (i64); 0 for a world without a log |
| 24 | next obligation creation order (i64); 0 for a world without obligations |
| 32 | the variables, sorted by name |
| … | the open obligations, by creation order |

A variable entry is its name length (u32), type code (u32), value (8 bytes)
and name, zero-padded to 8 bytes. Type codes: `i8` 1, `i16` 2, `i32` 3,
`i64` 4, `u8` 5, `u16` 6, `u32` 7, `u64` 8, `f32` 9, `f64` 10, `bool` 11;
aliases such as `int` take their type's code. Integers are stored as the
64-bit value the world holds, floats as binary64 bits, `bool` as 0 or 1.

An obligation entry is its key length (u32), 0 (u32), due tick, creation
order, its five trigger arguments (i64 each, unused ones 0), and its key,
zero-padded to 8 bytes. The key names the norm and what the obligation
means: `name: trigger(bindings) -> required(bindings)`, for example
`commons.report_grazing: graze(by, plot, head) -> report(by)`.

The same state always gives the same bytes: entries are sorted, padding is
zero, and obligations are ordered by creation, not by table slot. Restoring
a snapshot and taking a new one gives the original bytes.

## 3. What a world may keep

Only scalar `sex var`s: integers, floats and `bool`. A pointer (a `string`,
a record, a collection) means nothing in another instance, so a world with
`restored()` and such a variable is a compile error. Global `Map`s do not
compile to WASM yet (RFC 0008 §13); when they do, they need an entry kind
of their own.

## 4. Restore

Restore is **strict** and **all-or-nothing**. It first checks the whole
snapshot, and refuses it, changing nothing and not running the hook, when:

- the magic is wrong, or the length is under 32 or over the buffer
  (`INVALID_ARGUMENT`), or the version is not 1 (`VERSION_MISMATCH`);
- an entry runs past the end, a pad byte is not zero, or bytes are left over;
- a variable's name is not one of the module's `sex var`s, or is given twice;
- a variable's type code is not the module's type for it, or a `bool` is
  not 0 or 1;
- an obligation's key is not one of the module's obliging norms, an unused
  argument is not 0, its creation order is not increasing and below the
  header's, or it is due before the committed tick;
- there are more obligations than the table holds.

Then it applies the snapshot:

1. Every `sex var` gets its initializer, then those the snapshot names get
   their saved values. A variable the new module adds keeps its
   initializer, whatever the instance did before.
2. The obligation table holds exactly the saved obligations, in creation
   order, with the creation counter from the header.
3. The log restarts: no records, the committed tick from the header.
4. `restored()` runs.

A module with no log has no committed tick to restore, and one with no
obliging norms no creation counter: both are bookkeeping, not state, and
those modules do not check them. Open obligations are state: a module that
cannot hold them refuses a snapshot that has any.

## 5. Done when

- A world restored at tick T and run on reaches the same state hash at
  every later tick as the run that was never interrupted, and its log
  records the same events after T, including an obligation open at T and
  missed after it. Tested on the commons world for T in 0, 1, 3, 4, 10, 14,
  15 and 20.
- A changed module takes a snapshot by name; one that dropped or retyped a
  variable, or a norm with open obligations, refuses it and changes nothing.
- A world without `restored()` compiles to the same bytes as before
  (counter.wasm, counter-ok.wasm).

## 6. For the VM (V6 phase 2)

Restore at T, set the committed tick to T, run the tail. The child records
the parent's snapshot hash and its own module hash. The state hash right
after a restore is the parent's at T, since `restored()` rebuilds it.

## 7. Not in this RFC

- Migrations: renaming a variable or mapping an old norm's obligations to a
  new one. Today such a fork is refused; a later revision can add explicit
  migrations.
- The rest of RFC 0003 §7's `WorldSnapshot` (world identity, module and
  manifest hashes). The VM records those beside the snapshot.
