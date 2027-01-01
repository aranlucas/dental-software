//! Seal the per-user authenticator secret using the current login password.
//! Format 1 pins the KDF and AEAD, independent of the login password hash.
use super::*;
use argon2::{Algorithm, Params, Version};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use zeroize::Zeroizing;
const V1: u8 = 1;
fn cipher(password: &str, salt: &[u8]) -> ApiResult<XChaCha20Poly1305> {
    let mut key = Zeroizing::new([0u8; 32]);
    let params = Params::new(19 * 1024, 2, 1, Some(32)).map_err(|_| unavailable())?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|_| unavailable())?;
    XChaCha20Poly1305::new_from_slice(key.as_ref()).map_err(|_| unavailable())
}
fn context(staff: i64) -> String {
    format!("Enamel staff authenticator v1 {staff}")
}
pub(super) fn seal(staff: i64, password: &str, secret: &[u8]) -> ApiResult<Vec<u8>> {
    let salt = random::<16>()?;
    let nonce = XNonce::from(random::<24>()?);
    let cipher = cipher(password, &salt)?;
    let aad = context(staff);
    let payload = Payload {
        msg: secret,
        aad: aad.as_bytes(),
    };
    let data = cipher.encrypt(&nonce, payload).map_err(|_| unavailable())?;
    let mut out = vec![V1];
    out.extend_from_slice(&salt);
    out.extend_from_slice(nonce.as_slice());
    out.extend_from_slice(&data);
    Ok(out)
}
pub(super) fn open(staff: i64, password: &str, blob: &[u8]) -> ApiResult<Zeroizing<Vec<u8>>> {
    if blob.len() != 77 || blob[0] != V1 {
        return Err(unavailable());
    }
    let cipher = cipher(password, &blob[1..17])?;
    let nonce = XNonce::try_from(&blob[17..41]).map_err(|_| unavailable())?;
    let aad = context(staff);
    let payload = Payload {
        msg: &blob[41..],
        aad: aad.as_bytes(),
    };
    let data = cipher.decrypt(&nonce, payload).map_err(|_| unavailable())?;
    Ok(Zeroizing::new(data))
}
