//! Small, stable, non-cryptographic hashes for cursors and keys.
//!
//! The values never change between releases, so they can be stored in a
//! cursor. They are not for security.

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// FNV-1a over `bytes`, followed by a mixing step so that similar inputs
/// give unrelated outputs.
pub fn hash64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^ (h >> 33)
}

/// Eight characters (48 bits) from `bytes`, in the URL-safe base64
/// alphabet. Thousands of distinct inputs practically never collide.
pub fn short(bytes: &[u8]) -> String {
    let h = hash64(bytes) >> 16;
    (0..8)
        .map(|i| B64[((h >> (42 - 6 * i)) & 63) as usize] as char)
        .collect()
}

/// Sixteen hexadecimal characters from `bytes`.
pub fn hex(bytes: &[u8]) -> String {
    format!("{:016x}", hash64(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable() {
        assert_eq!(short(b"abc"), short(b"abc"));
        assert_ne!(short(b"abc"), short(b"abd"));
        assert_eq!(short(b"").len(), 8);
        assert_eq!(hex(b"x").len(), 16);
    }
}
