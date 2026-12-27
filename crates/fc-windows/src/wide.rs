//! UTF-16 buffers returned by Win32.

/// The text up to the first NUL, or all of it when there is none.
pub(crate) fn until_nul(buffer: &[u16]) -> String {
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}
