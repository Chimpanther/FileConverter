//! Elevation check.

use windows::Win32::Security::{
    CheckTokenMembership, CreateWellKnownSid, PSID, SECURITY_MAX_SID_SIZE,
    WinBuiltinAdministratorsSid,
};
use windows::core::BOOL;

/// `WindowsPrincipal.IsInRole(Administrator)` for the current process: false
/// for a member of the group that is not elevated.
pub fn is_administrator() -> bool {
    // A SID is at most 68 bytes and needs the alignment of `u32`.
    let mut sid = [0u32; SECURITY_MAX_SID_SIZE.div_ceil(4) as usize];
    let mut size = size_of_val(&sid) as u32;
    let sid = PSID(sid.as_mut_ptr().cast());
    let mut member = BOOL(0);
    // SAFETY: `sid` points at `size` writable bytes that outlive both calls,
    // and `member` is a live BOOL. A `None` token means the current one.
    let result = unsafe {
        CreateWellKnownSid(WinBuiltinAdministratorsSid, None, Some(sid), &mut size)
            .and_then(|()| CheckTokenMembership(None, sid, &mut member))
    };
    result.is_ok() && member.as_bool()
}
