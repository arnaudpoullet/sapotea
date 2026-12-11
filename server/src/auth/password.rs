use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use std::sync::LazyLock;

/// Verified against when there is no account, so that timing does not reveal which
/// addresses are registered.
static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| hash_now("no account has this password").expect("hashing a constant"));

#[cfg(not(feature = "fast-password-hash"))]
fn hasher() -> Argon2<'static> {
    Argon2::default()
}

#[cfg(feature = "fast-password-hash")]
fn hasher() -> Argon2<'static> {
    use argon2::{Algorithm, Params, Version};
    let params = Params::new(Params::MIN_M_COST, Params::MIN_T_COST, 1, None).expect("minimum parameters are valid");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

fn hash_now(password: &str) -> Result<String, argon2::password_hash::Error> {
    Ok(hasher().hash_password(password.as_bytes())?.to_string())
}

fn verify_now(password: &str, hash: &str) -> bool {
    // The cost parameters come from the hash itself.
    PasswordHash::new(hash).is_ok_and(|hash| Argon2::default().verify_password(password.as_bytes(), &hash).is_ok())
}

/// Hashing is deliberately slow, so it runs outside the async threads.
pub async fn hash(password: String) -> Result<String, argon2::password_hash::Error> {
    tokio::task::spawn_blocking(move || hash_now(&password)).await.expect("hashing does not panic")
}

/// Takes as long without a hash as with one.
pub async fn verify(password: String, hash: Option<String>) -> bool {
    tokio::task::spawn_blocking(move || match hash {
        Some(hash) => verify_now(&password, &hash),
        None => {
            verify_now(&password, &DUMMY_HASH);
            false
        }
    })
    .await
    .expect("verifying does not panic")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn verifies_only_the_right_password() {
        let hash = hash("right".into()).await.unwrap();
        assert!(verify("right".into(), Some(hash.clone())).await);
        assert!(!verify("wrong".into(), Some(hash)).await);
        assert!(!verify("no account has this password".into(), None).await);
    }

    #[test]
    fn production_hashes_verify() {
        let hash = Argon2::default().hash_password(b"right").unwrap().to_string();
        assert!(hash.starts_with("$argon2id$"), "{hash}");
        assert!(verify_now("right", &hash));
    }
}
