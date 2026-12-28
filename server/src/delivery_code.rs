//! The digits that a customer gives against their parcel. Computed when needed and never stored: a hash of
//! four digits hides nothing, and the customer must be able to read theirs again.

use common::dal::shippings::CodeSeed;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

pub fn code(secret: &[u8], seed: CodeSeed) -> String {
    let CodeSeed { shipping_id, version, digits } = seed;
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC takes keys of any length");
    mac.update(format!("delivery-code:{shipping_id}:{version}").as_bytes());
    // Of 256 bits, 64 are far more than 8 digits need, so every code is as likely as the others.
    let number = mac.finalize().into_bytes().iter().take(8).fold(0_u64, |number, byte| number << 8 | u64::from(*byte));
    let width = usize::try_from(digits).unwrap_or_default();
    format!("{:0width$}", number % 10_u64.pow(digits.unsigned_abs()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn codes_change_with_the_version_and_keep_their_length() {
        let shipping_id = Uuid::nil();
        let codes: Vec<String> = (1..=200).map(|version| code(b"secret", CodeSeed { shipping_id, version, digits: 4 })).collect();
        assert!(codes.iter().all(|code| code.len() == 4 && code.chars().all(|digit| digit.is_ascii_digit())));
        assert!(codes.iter().any(|code| code.starts_with('0')));
        assert_ne!(codes[0], codes[1]);
        assert_eq!(codes[0], code(b"secret", CodeSeed { shipping_id, version: 1, digits: 4 }));
        assert_ne!(
            code(b"other", CodeSeed { shipping_id, version: 1, digits: 8 }),
            code(b"secret", CodeSeed { shipping_id, version: 1, digits: 8 })
        );
    }
}
