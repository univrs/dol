//! The §10.5 status contract for `vudo_world_v1`.
//!
//! Checked against `[[world_v1.status_codes]]` in the ABI TOML by
//! `tests/abi_conformance.rs::a02_signatures_match_abi_source`.

/// Operation completed.
pub const SUCCESS: i32 = 0;
/// Capability exists but is not granted.
pub const CAPABILITY_DENIED: i32 = -1;
/// Invalid pointer, length, record, or argument.
pub const INVALID_ARGUMENT: i32 = -2;
/// Host cannot currently provide the resource.
pub const RESOURCE_UNAVAILABLE: i32 = -3;
/// Declared resource budget exceeded.
pub const RESOURCE_LIMIT: i32 = -4;
/// Unsupported ABI or record version.
pub const VERSION_MISMATCH: i32 = -5;
/// Host-side failure.
pub const INTERNAL_ERROR: i32 = -6;
/// Invalid or expired resource handle.
pub const STALE_HANDLE: i32 = -7;
/// Output capacity is insufficient.
pub const BUFFER_TOO_SMALL: i32 = -8;
/// Memory range is invalid.
pub const OUT_OF_BOUNDS: i32 = -9;
/// Requested object does not exist.
pub const NOT_FOUND: i32 = -10;
/// Well-formed signature that does not verify.
pub const SIGNATURE_INVALID: i32 = -11;
/// Asynchronous operation has not completed.
pub const PENDING: i32 = 1;

/// Every status code with its §10.5 name, in ABI TOML order.
pub const ALL: [(i32, &str); 13] = [
    (SUCCESS, "SUCCESS"),
    (CAPABILITY_DENIED, "CAPABILITY_DENIED"),
    (INVALID_ARGUMENT, "INVALID_ARGUMENT"),
    (RESOURCE_UNAVAILABLE, "RESOURCE_UNAVAILABLE"),
    (RESOURCE_LIMIT, "RESOURCE_LIMIT"),
    (VERSION_MISMATCH, "VERSION_MISMATCH"),
    (INTERNAL_ERROR, "INTERNAL_ERROR"),
    (STALE_HANDLE, "STALE_HANDLE"),
    (BUFFER_TOO_SMALL, "BUFFER_TOO_SMALL"),
    (OUT_OF_BOUNDS, "OUT_OF_BOUNDS"),
    (NOT_FOUND, "NOT_FOUND"),
    (SIGNATURE_INVALID, "SIGNATURE_INVALID"),
    (PENDING, "PENDING"),
];

/// Looks up a status code by its §10.5 name.
pub fn by_name(name: &str) -> Option<i32> {
    ALL.iter().find(|(_, n)| *n == name).map(|(c, _)| *c)
}

/// Internal result type: `Err` carries the status to return to the guest.
pub type Status<T> = Result<T, i32>;
