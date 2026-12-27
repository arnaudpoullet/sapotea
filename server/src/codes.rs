//! Codes that people read, type or say.

/// Without letters and digits that look alike. 32 of them, so that a random byte picks fairly.
pub const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

pub fn random<const LENGTH: usize>() -> String {
    let random: [u8; LENGTH] = rand::random();
    random.iter().map(|byte| char::from(ALPHABET[usize::from(*byte) % ALPHABET.len()])).collect()
}
