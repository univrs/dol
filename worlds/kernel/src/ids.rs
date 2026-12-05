//! Identity types (RFC 0.2.2 §9.1–9.2).
//!
//! All 32-byte identities are opaque byte strings. Hash-derived identities are
//! `SHA-256(domain_tag || 0x00 || payload)` with a fixed, versioned tag.

use sha2::{Digest, Sha256};

/// Domain tag for [`WorldId`] derivation from the canonical manifest.
pub const MANIFEST_TAG: &[u8] = b"vudo.world.manifest.v1";
/// Domain tag for the authoritative state hash / [`SnapshotId`].
pub const STATE_TAG: &[u8] = b"vudo.world.state.v1";
/// Domain tag for [`InstanceId::derive`].
pub const INSTANCE_TAG: &[u8] = b"vudo.world.instance.v1";
/// Domain tag for [`BranchId::root`].
pub const BRANCH_TAG: &[u8] = b"vudo.world.branch.v1";

/// `SHA-256(tag || 0x00 || parts[0] || parts[1] || ...)`.
pub fn tagged_hash(tag: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(tag);
    h.update([0u8]);
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

/// Lowercase hex encoding.
pub fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(DIGITS[(b >> 4) as usize] as char);
        s.push(DIGITS[(b & 0xF) as usize] as char);
    }
    s
}

/// Decode hex (either case). Whitespace is ignored. `None` if malformed.
pub fn from_hex(s: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !digits.len().is_multiple_of(2) {
        return None;
    }
    let nib = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    digits
        .chunks(2)
        .map(|p| Some(nib(p[0])? << 4 | nib(p[1])?))
        .collect()
}

macro_rules! id32 {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub [u8; 32]);

        impl $name {
            /// Lowercase hex of the 32 bytes.
            pub fn to_hex(&self) -> String {
                to_hex(&self.0)
            }
        }
    };
}

id32!(
    /// Immutable authored world definition: hash of the canonical manifest.
    WorldId
);
id32!(
    /// One running or persisted instance of a world.
    InstanceId
);
id32!(
    /// One committed state snapshot. Equal to the authoritative state hash.
    SnapshotId
);
id32!(
    /// One divergent evolution history.
    BranchId
);
id32!(
    /// One execution host. Not part of authoritative state.
    HostId
);

impl InstanceId {
    /// `SHA-256("vudo.world.instance.v1" || 0x00 || world || host || nonce_le64)`.
    pub fn derive(world: &WorldId, host: &HostId, nonce: u64) -> InstanceId {
        InstanceId(tagged_hash(
            INSTANCE_TAG,
            &[&world.0, &host.0, &nonce.to_le_bytes()],
        ))
    }
}

impl BranchId {
    /// Root branch of an instance:
    /// `SHA-256("vudo.world.branch.v1" || 0x00 || instance || [0u8; 32] || 0u64_le)`
    /// (parent branch all-zero, fork tick 0).
    pub fn root(instance: &InstanceId) -> BranchId {
        BranchId(tagged_hash(
            BRANCH_TAG,
            &[&instance.0, &[0u8; 32], &0u64.to_le_bytes()],
        ))
    }
}

/// Generational entity handle. A handle is valid only while the slot at
/// `index` is alive with exactly this `generation`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId {
    /// Slot index.
    pub index: u32,
    /// Slot generation at spawn time.
    pub generation: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        assert_eq!(to_hex(&[0x00, 0xAB, 0xFF]), "00abff");
        assert_eq!(from_hex("00AB ff\n"), Some(vec![0x00, 0xAB, 0xFF]));
        assert_eq!(from_hex("0"), None);
        assert_eq!(from_hex("zz"), None);
    }

    #[test]
    fn tagged_hash_is_domain_separated() {
        // SHA-256("abc") is the classic FIPS vector; the tagged form must differ.
        assert_ne!(
            to_hex(&tagged_hash(b"ab", &[b"c"])),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_ne!(tagged_hash(b"a", &[b"b"]), tagged_hash(b"ab", &[]));
    }

    #[test]
    fn entity_ordering_is_index_then_generation() {
        let a = EntityId {
            index: 1,
            generation: 9,
        };
        let b = EntityId {
            index: 2,
            generation: 0,
        };
        assert!(a < b);
    }
}
