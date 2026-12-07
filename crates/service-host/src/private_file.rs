//! Secret files made locked down from the first moment (r26-keys). The server's private key, its secret key file and
//! anything else secret it writes are created through `create_new_private`: there is no moment where another user of
//! the computer could read them. `readable_by_others` is the check `sam-server check-settings` uses for files made
//! before this existed (or opened up by hand).
//!
//! Windows: the file is created with a protected access list (nothing inherited from the folder): SYSTEM and
//! `NT AUTHORITY\LOCAL SERVICE` read. Linux and macOS: mode 0600 at creation (owner only).
#[cfg(not(windows))]
use std::{fs::File, io, path::Path};

#[cfg(unix)]
pub fn create_new_private(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
}

#[cfg(not(any(unix, windows)))]
pub fn create_new_private(path: &Path) -> io::Result<File> {
    std::fs::OpenOptions::new().write(true).create_new(true).open(path)
}

#[cfg(unix)]
pub fn readable_by_others(path: &Path) -> io::Result<Vec<String>> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)?.permissions().mode();
    let mut who = Vec::new();
    if mode & 0o070 != 0 { who.push("group members".to_string()); }
    if mode & 0o007 != 0 { who.push("all other users".to_string()); }
    Ok(who)
}

#[cfg(not(any(unix, windows)))]
pub fn readable_by_others(path: &Path) -> io::Result<Vec<String>> { std::fs::metadata(path).map(|_| Vec::new()) }

#[cfg(windows)]
pub use win::{create_new_private, readable_by_others};

#[cfg(windows)]
mod win {
    use std::{fs::File, io, os::windows::{ffi::OsStrExt, io::FromRawHandle}, path::Path, ptr};
    use windows_sys::Win32::{
        Foundation::{ERROR_SUCCESS, INVALID_HANDLE_VALUE, LocalFree},
        Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation, DACL_SECURITY_INFORMATION, GetAce,
            GetAclInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
            Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT},
        },
        Storage::FileSystem::{CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE, FILE_SHARE_READ},
    };

    /// D: = access list, P = protected (nothing inherited from the folder). SY = SYSTEM, BA = Administrators, LS = the
    const LOCKED_DOWN: &str = "D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FR;;;LS)(A;;FA;;;OW)";
    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
    const INHERIT_ONLY_ACE: u8 = 0x08;
    /// Read data, write data, append, write the access list, take ownership, and the generic read/write/all bits.
    const READ_OR_CHANGE: u32 = 0x1 | 0x2 | 0x4 | 0x4_0000 | 0x8_0000 | 0x8000_0000 | 0x4000_0000 | 0x1000_0000;

    fn wide(text: &std::ffi::OsStr) -> Vec<u16> { text.encode_wide().chain(std::iter::once(0)).collect() }

    pub fn create_new_private(path: &Path) -> io::Result<File> {
        let name = wide(path.as_os_str());
        let sddl = wide(std::ffi::OsStr::new(LOCKED_DOWN));
        let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: both strings are NUL-terminated and outlive the calls; the descriptor is freed with LocalFree below.
        if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut descriptor, ptr::null_mut()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let attributes = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor, bInheritHandle: 0 };
        // SAFETY: the name is NUL-terminated, the attributes point at a live descriptor; CREATE_NEW never replaces a file.
        let handle = unsafe { CreateFileW(name.as_ptr(), FILE_GENERIC_WRITE, FILE_SHARE_READ, &attributes, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, ptr::null_mut()) };
        let error = io::Error::last_os_error();
        // SAFETY: the descriptor came from the Convert call above and is not used after this.
        unsafe { LocalFree(descriptor) };
        if handle == INVALID_HANDLE_VALUE { return Err(error); }
        // SAFETY: a valid, owned file handle that nothing else holds.
        Ok(unsafe { File::from_raw_handle(handle) })
    }

    fn sid_text(sid: *mut core::ffi::c_void) -> Option<String> {
        let mut text: *mut u16 = ptr::null_mut();
        // SAFETY: `sid` points inside a live access list entry; the returned string is freed below.
        if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 || text.is_null() { return None; }
        let mut length = 0;
        // SAFETY: the string is NUL-terminated.
        while unsafe { *text.add(length) } != 0 { length += 1; }
        let result = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) });
        // SAFETY: allocated by the Convert call.
        unsafe { LocalFree(text.cast()) };
        Some(result)
    }

    fn broad_group(sid: &str) -> Option<&'static str> {
        match sid {
            "S-1-1-0" => Some("Everyone"),
            "S-1-5-11" => Some("Authenticated Users"),
            "S-1-5-32-545" => Some("Users"),
            "S-1-5-4" => Some("Interactive users"),
            _ if sid.starts_with("S-1-5-21-") && sid.ends_with("-513") => Some("Domain Users"),
            _ => None,
        }
    }

    pub fn readable_by_others(path: &Path) -> io::Result<Vec<String>> {
        let name = wide(path.as_os_str());
        let mut dacl: *mut ACL = ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: the name is NUL-terminated; the outputs are valid pointers; the descriptor is freed below.
        let status = unsafe { GetNamedSecurityInfoW(name.as_ptr(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, ptr::null_mut(), ptr::null_mut(), &mut dacl, ptr::null_mut(), &mut descriptor) };
        if status != ERROR_SUCCESS { return Err(io::Error::from_raw_os_error(status as i32)); }
        let mut who: Vec<String> = Vec::new();
        if dacl.is_null() {
            who.push("Everyone (the file has no access list at all)".to_string());
        } else {
            let mut size = ACL_SIZE_INFORMATION::default();
            // SAFETY: `dacl` is the live list returned above and `size` is the structure the class asks for.
            let ok = unsafe { GetAclInformation(dacl, (&mut size as *mut ACL_SIZE_INFORMATION).cast(), size_of::<ACL_SIZE_INFORMATION>() as u32, AclSizeInformation) };
            if ok != 0 {
                for index in 0..size.AceCount {
                    let mut entry: *mut core::ffi::c_void = ptr::null_mut();
                    // SAFETY: the index is below the entry count.
                    if unsafe { GetAce(dacl, index, &mut entry) } == 0 || entry.is_null() { continue; }
                    // SAFETY: every entry starts with this header.
                    let header = unsafe { *(entry as *const ACE_HEADER) };
                    if header.AceType != ACCESS_ALLOWED_ACE_TYPE || header.AceFlags & INHERIT_ONLY_ACE != 0 { continue; }
                    // SAFETY: an allow entry has this layout; its group identifier starts at `SidStart`.
                    let ace = unsafe { &*(entry as *const ACCESS_ALLOWED_ACE) };
                    if ace.Mask & READ_OR_CHANGE == 0 { continue; }
                    let sid = (&ace.SidStart as *const u32).cast_mut().cast::<core::ffi::c_void>();
                    if let Some(group) = sid_text(sid).as_deref().and_then(broad_group) {
                        if !who.iter().any(|known| known == group) { who.push(group.to_string()); }
                    }
                }
            }
        }
        // SAFETY: allocated by GetNamedSecurityInfoW; the list pointer inside it is not used after this.
        unsafe { LocalFree(descriptor) };
        Ok(who)
    }
}
