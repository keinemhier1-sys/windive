//! API keys in the Windows Credential Manager ("Anmeldeinformationsverwaltung"
//! → Windows-Anmeldeinformationen → `Windive/<VARIABLE>`).
//!
//! Windows encrypts these with the user's logon (DPAPI): another account on
//! the PC, a copied disk or a backup of %APPDATA% cannot read them. Before,
//! the keys sat as plain user environment variables, which every program the
//! user starts inherits and many write into crash reports and logs.

use windows::Win32::Security::Credentials::{
    CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};
use windows::core::{PCWSTR, PWSTR};

fn target(var: &str) -> Vec<u16> {
    format!("Windive/{var}").encode_utf16().chain([0]).collect()
}

/// The stored key for an environment-variable name such as
/// `OPENROUTER_API_KEY`, if there is one.
pub fn read(var: &str) -> Option<String> {
    let t = target(var);
    let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: t is NUL-terminated; on success cred points to a block that
    // CredFree releases, and the blob is CredentialBlobSize bytes long.
    unsafe {
        CredReadW(PCWSTR(t.as_ptr()), CRED_TYPE_GENERIC, None, &mut cred).ok()?;
        let c = &*cred;
        let blob = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
        let value = String::from_utf8(blob.to_vec()).ok();
        CredFree(cred as *const _);
        value.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
    }
}

/// Stores (or replaces) the key; only this Windows user can read it back.
pub fn write(var: &str, value: &str) -> Result<(), String> {
    let mut t = target(var);
    let mut user: Vec<u16> = "Windive".encode_utf16().chain([0]).collect();
    let mut blob = value.trim().as_bytes().to_vec();
    let cred = CREDENTIALW {
        Flags: CRED_FLAGS(0),
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(t.as_mut_ptr()),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: PWSTR(user.as_mut_ptr()),
        ..Default::default()
    };
    // SAFETY: every pointer in cred lives until the call returns.
    let r = unsafe { CredWriteW(&cred, 0) }.map_err(|e| e.message());
    blob.fill(0);
    r
}

/// Forgets the key; no error when there was none.
pub fn delete(var: &str) {
    let t = target(var);
    // SAFETY: t is NUL-terminated.
    let _ = unsafe { CredDeleteW(PCWSTR(t.as_ptr()), CRED_TYPE_GENERIC, None) };
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_key_goes_in_and_out_again() {
        let var = "WINDIVE_SELFTEST_KEY";
        super::write(var, "  wegwerf-1234567890  ").unwrap();
        assert_eq!(super::read(var).as_deref(), Some("wegwerf-1234567890"));
        super::delete(var);
        assert_eq!(super::read(var), None);
    }
}
