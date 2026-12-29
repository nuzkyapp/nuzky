//! Stable FNV-1a for local cache keys and project endpoint names, not authentication.
pub const FNV_OFFSET: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;

/// The hash of `bytes` alone.
pub fn of(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET;
    hash_bytes(&mut hash, bytes);
    hash
}

pub fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash = (*hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
    }
}
