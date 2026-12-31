//! Encrypts secrets at rest with Windows DPAPI, bound to the current Windows user.
//! Values without the prefix are returned as they are, so data saved by older versions
//! keeps working and is encrypted on its next write.

use crate::domain::error::{AppResult, DomainError};

const PREFIX: &str = "dpapi:";

#[cfg(windows)]
pub fn protect(plain: &str) -> AppResult<String> {
    let sealed = dpapi(plain.as_bytes(), true)?;
    let hex: String = sealed.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("{PREFIX}{hex}"))
}

#[cfg(windows)]
pub fn reveal(stored: &str) -> AppResult<String> {
    let Some(hex) = stored.strip_prefix(PREFIX) else {
        return Ok(stored.to_owned());
    };
    let sealed = (0..hex.len())
        .step_by(2)
        .map(|i| {
            hex.get(i..i + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
        })
        .collect::<Option<Vec<u8>>>()
        .ok_or_else(|| DomainError::Storage("damaged encrypted secret".into()))?;
    String::from_utf8(dpapi(&sealed, false)?)
        .map_err(|_| DomainError::Storage("damaged encrypted secret".into()))
}

#[cfg(windows)]
fn dpapi(input: &[u8], seal: bool) -> AppResult<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    let source = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: `source` borrows `input` for the duration of the call and is not written to.
    // On success Windows allocates `output`, which is copied and freed exactly once.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &source,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &source,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(DomainError::Storage(format!(
                "Windows could not {} a secret: {}",
                if seal { "encrypt" } else { "decrypt" },
                std::io::Error::last_os_error()
            )));
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

// The app ships for Windows only; other targets exist to compile and test the rest.
#[cfg(not(windows))]
pub fn protect(plain: &str) -> AppResult<String> {
    Ok(plain.to_owned())
}

#[cfg(not(windows))]
pub fn reveal(stored: &str) -> AppResult<String> {
    Ok(stored.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_roundtrip_and_older_plaintext_still_reads() {
        let sealed = protect("ya29.token").unwrap();
        #[cfg(windows)]
        assert!(sealed.starts_with(PREFIX) && !sealed.contains("ya29"));
        assert_eq!(reveal(&sealed).unwrap(), "ya29.token");
        assert_eq!(reveal("plain-old-token").unwrap(), "plain-old-token");
    }
}
