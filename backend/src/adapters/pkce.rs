//! PKCE (RFC 7636): proves that whoever redeems a sign-in code is whoever started it.

use sha2::{Digest, Sha256};

/// Derived from the flow's `state`, so there is no per-flow record to keep.
pub fn verifier(secret: &str, state: &str) -> String {
    Sha256::digest(format!("{secret}:{state}"))
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The `S256` challenge: unpadded base64url of the verifier's hash.
pub fn challenge(verifier: &str) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let digest = Sha256::digest(verifier.as_bytes());
    let mut out = String::new();
    for chunk in digest.chunks(3) {
        let mut block = [0u8; 4];
        block[1..=chunk.len()].copy_from_slice(chunk);
        let bits = u32::from_be_bytes(block);
        for index in 0..=chunk.len() {
            out.push(ALPHABET[(bits >> (18 - 6 * index) & 63) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn matches_the_rfc_7636_example() {
        assert_eq!(
            super::challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(super::verifier("secret", "state").len(), 64);
    }
}
