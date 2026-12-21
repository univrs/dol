//! The [`export_spirit!`](crate::export_spirit) macro: the `world.core.v1`
//! exports of a world Spirit, generated for wasm32 targets only.

/// Emit the `world.core.v1` exports for a [`Content`](crate::Content) type
/// (wasm32 only; a no-op elsewhere). Invoke once, at the crate root:
/// `spirit_runtime::export_spirit!(MyWorld);`. The export list and
/// semantics are in `worlds/spirits/runtime/README.md`.
#[macro_export]
macro_rules! export_spirit {
    ($content:ty) => {
        #[cfg(target_arch = "wasm32")]
        mod __spirit_exports {
            #[allow(unused_imports)]
            use super::*;
            use $crate::status::{INTERNAL_ERROR, INVALID_ARGUMENT, SUCCESS};
            use $crate::wasm::{len, ptr, WasmHost};

            type R = $crate::Runtime<$content, WasmHost>;
            struct Global(::core::cell::RefCell<Option<R>>);
            // SAFETY: wasm32-unknown-unknown without threads: one thread.
            unsafe impl Sync for Global {}
            static SPIRIT: Global = Global(::core::cell::RefCell::new(None));

            fn with<T>(missing: T, f: impl FnOnce(&mut R) -> T) -> T {
                match SPIRIT.0.try_borrow_mut() {
                    Ok(mut g) => g.as_mut().map_or(missing, f),
                    Err(_) => missing,
                }
            }

            /// Called once after instantiation; INVALID_ARGUMENT if repeated.
            #[no_mangle]
            pub extern "C" fn init() -> i32 {
                let Ok(mut g) = SPIRIT.0.try_borrow_mut() else {
                    return INTERNAL_ERROR;
                };
                if g.is_some() {
                    return INVALID_ARGUMENT;
                }
                match R::init(WasmHost) {
                    Ok(s) => {
                        *g = Some(s);
                        SUCCESS
                    }
                    Err(st) => st,
                }
            }
            /// Poll input and run exactly one authoritative tick.
            #[no_mangle]
            pub extern "C" fn tick() -> i32 {
                with(INTERNAL_ERROR, |s| s.tick())
            }
            /// The guest-owned §3.5 loop plus one presentation frame.
            #[no_mangle]
            pub extern "C" fn frame() -> i32 {
                with(INTERNAL_ERROR, |s| s.frame())
            }
            /// Pointer to the 32-byte committed state hash, 0 before init.
            #[no_mangle]
            pub extern "C" fn state_hash_ptr() -> i32 {
                with(0, |s| ptr(s.state_hash().as_ptr()))
            }
            /// Pointer to the 32-byte WorldId (RFC 0003 §9.2), 0 before
            /// init. Optional world.core.v1 export (provenance display).
            #[no_mangle]
            pub extern "C" fn world_id_ptr() -> i32 {
                with(0, |s| ptr(s.world_id().as_ptr()))
            }
            /// Committed world tick, -1 before init.
            #[no_mangle]
            pub extern "C" fn world_tick() -> i64 {
                with(-1, |s| s.world_tick() as i64)
            }
            /// Capture the snapshot; returns its length.
            #[no_mangle]
            pub extern "C" fn snapshot() -> i32 {
                with(INTERNAL_ERROR, |s| len(s.take_snapshot().len()))
            }
            /// Pointer to the bytes of the last snapshot().
            #[no_mangle]
            pub extern "C" fn snapshot_ptr() -> i32 {
                with(0, |s| ptr(s.snapshot().as_ptr()))
            }
            /// A guest buffer of at least `len` bytes for the host, or 0.
            #[no_mangle]
            pub extern "C" fn scratch_ptr(n: i32) -> i32 {
                with(0, |s| s.scratch(n).map_or(0, |b| ptr(b.as_ptr())))
            }
            /// Restore the snapshot in scratch[..len] (all-or-nothing).
            #[no_mangle]
            pub extern "C" fn restore(n: i32) -> i32 {
                with(INTERNAL_ERROR, |s| s.restore(n))
            }
            /// Pointer to the VCIL kernel-input log.
            #[no_mangle]
            pub extern "C" fn input_log_ptr() -> i32 {
                with(0, |s| ptr(s.input_log().as_ptr()))
            }
            /// Length of the VCIL log.
            #[no_mangle]
            pub extern "C" fn input_log_len() -> i32 {
                with(0, |s| len(s.input_log().len()))
            }
            /// Optional world.core.v1 export (VCIL v3, roadmap V2): the VM
            /// records a host-side event (rule result, norm refusal) at
            /// the current committed tick. A §10.5 status.
            #[no_mangle]
            pub extern "C" fn vcil_record_event(
                kind: i32,
                aux: i32,
                subject: i32,
                v0: i32,
                v1: i32,
                v2: i32,
            ) -> i32 {
                let (Ok(kind), Ok(aux)) = (u16::try_from(kind), u16::try_from(aux)) else {
                    return INVALID_ARGUMENT;
                };
                with($crate::status::RESOURCE_UNAVAILABLE, |s| {
                    s.record_event(kind, aux, subject as u32, [v0, v1, v2])
                })
            }
            /// Replay the VCIL log in scratch[..len] on the next ticks.
            #[no_mangle]
            pub extern "C" fn set_replay(n: i32) -> i32 {
                with(INTERNAL_ERROR, |s| s.set_replay(n))
            }
            /// Camera follows (index, generation); (0xFFFFFFFF, 0) clears.
            #[no_mangle]
            pub extern "C" fn set_focus(index: i32, generation: i32) -> i32 {
                with(INTERNAL_ERROR, |s| {
                    s.set_focus(index as u32, generation as u32)
                })
            }
            /// Build the InspectorFrame; returns its length.
            #[no_mangle]
            pub extern "C" fn inspect() -> i32 {
                with(INTERNAL_ERROR, |s| len(s.inspect().len()))
            }
            /// Pointer to the last InspectorFrame.
            #[no_mangle]
            pub extern "C" fn inspect_ptr() -> i32 {
                with(0, |s| ptr(s.inspect_bytes().as_ptr()))
            }
            /// Status of the last render-family operation.
            #[no_mangle]
            pub extern "C" fn render_status() -> i32 {
                with(INTERNAL_ERROR, |s| s.render_status())
            }
        }
    };
}
