//! A minimal HTTPS download with WinHTTP, which brings its own TLS, proxy
//! settings and redirects. It never follows a redirect from HTTPS to HTTP.

use crate::error::{Error, Result};
use crate::win::wide;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::PCWSTR;

/// A WinHTTP session, connection or request, closed on drop.
struct Handle(*mut c_void);

impl Handle {
    /// Takes over a handle that was just returned; null means that the call failed.
    fn new(raw: *mut c_void) -> windows::core::Result<Self> {
        if raw.is_null() { Err(windows::core::Error::from_thread()) } else { Ok(Self(raw)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and closed exactly once.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Downloads `url` into memory, at most `limit` bytes. `progress` gets the bytes
/// so far and the total (0 if unknown), and returns false to cancel. The result
/// is `None` after that.
pub fn get(
    url: &str,
    limit: usize,
    mut progress: impl FnMut(u64, u64) -> bool,
) -> Result<Option<Vec<u8>>> {
    let (secure, host, port, path) =
        split_url(url).ok_or_else(|| Error::new(format!("bad address {url}")))?;
    let failed = |e: windows::core::Error| {
        let code = e.code().0;
        Error::new(format!(
            "cannot download from {host}: check the internet connection (code {code:#010x})"
        ))
    };
    let (agent, host_w, verb, path_w) = (wide("folder-color"), wide(host), wide("GET"), wide(path));
    let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };

    // SAFETY: strings are NUL-terminated and alive for the calls, and the optional
    // ones are null. The handles are checked, and drop in reverse order.
    let (_session, _connection, request) = unsafe {
        let session = WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        let session = Handle::new(session).map_err(failed)?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 30_000).map_err(failed)?;
        let connection = WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), port, 0);
        let connection = Handle::new(connection).map_err(failed)?;
        let request = WinHttpOpenRequest(
            connection.0,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            null(),
            flags,
        );
        let request = Handle::new(request).map_err(failed)?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(failed)?;
        WinHttpReceiveResponse(request.0, null_mut()).map_err(failed)?;
        (session, connection, request)
    };

    let status = number_header(&request, WINHTTP_QUERY_STATUS_CODE).unwrap_or(0);
    if status != 200 {
        return Err(Error::new(format!("{host} answered with status {status}; try again later")));
    }
    let total = number_header(&request, WINHTTP_QUERY_CONTENT_LENGTH).unwrap_or(0);

    let mut body = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        if !progress(body.len() as u64, u64::from(total)) {
            return Ok(None);
        }
        let mut read = 0;
        // SAFETY: `chunk` is writable for the length that is passed.
        unsafe {
            WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), chunk.len() as u32, &mut read)
        }
        .map_err(failed)?;
        if read == 0 {
            return Ok(Some(body));
        }
        body.extend_from_slice(&chunk[..read as usize]);
        if body.len() > limit {
            return Err(Error::new(format!("the file from {host} is too large")));
        }
    }
}

fn number_header(request: &Handle, header: u32) -> Option<u32> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: with WINHTTP_QUERY_FLAG_NUMBER the output is one u32, as `size` says.
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            header | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut value).cast()),
            &mut size,
            null_mut(),
        )
    }
    .ok()
    .map(|()| value)
}

/// Splits into HTTPS or not, host, port and path.
fn split_url(url: &str) -> Option<(bool, &str, u16, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let secure = match scheme {
        "https" => true,
        "http" => false,
        _ => return None,
    };
    let (server, path) = rest.split_at(rest.find('/')?);
    let (host, port) = match server.split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (server, if secure { 443 } else { 80 }),
    };
    Some((secure, host, port, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_are_split() {
        assert_eq!(
            split_url("https://github.com/a/b.txt"),
            Some((true, "github.com", 443, "/a/b.txt"))
        );
        assert_eq!(split_url("http://127.0.0.1:8080/x"), Some((false, "127.0.0.1", 8080, "/x")));
        for bad in ["github.com/a", "ftp://x/y", "https://github.com", "http://x:port/y"] {
            assert_eq!(split_url(bad), None, "{bad}");
        }
    }
}
