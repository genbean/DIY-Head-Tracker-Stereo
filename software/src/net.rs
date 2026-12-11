//! A small HTTPS GET through WinHTTP (Windows' own TLS and proxy settings), shared by the
//! game list and program update checks.

use anyhow::{bail, ensure, Context, Result};

pub struct Response {
    pub status: u32,
    pub body: Vec<u8>,
}

/// GET `https://{host}{path}` with optional extra request headers ("Name: value" lines),
/// reading at most `max_bytes` of body. Any HTTP status is returned; only transport errors fail.
pub fn https_get(host: &str, path: &str, headers: &[&str], max_bytes: usize) -> Result<Response> {
    use core::ffi::c_void;
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Networking::WinHttp::*;

    struct H(*mut c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }
    let check = |h: *mut c_void, what: &str| -> Result<H> {
        if h.is_null() {
            bail!("{what}: {}", std::io::Error::last_os_error());
        }
        Ok(H(h))
    };
    let extra: Vec<u16> = headers.iter().flat_map(|h| h.encode_utf16().chain("\r\n".encode_utf16())).collect();
    unsafe {
        let agent = HSTRING::from(format!("StereoHeadTracker/{}", env!("CARGO_PKG_VERSION")));
        let s = check(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0), "WinHttpOpen")?;
        WinHttpSetTimeouts(s.0, 10_000, 10_000, 10_000, 20_000)?;
        let c = check(WinHttpConnect(s.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0), "connecting to GitHub")?;
        let flags = WINHTTP_OPEN_REQUEST_FLAGS(WINHTTP_FLAG_SECURE.0 | WINHTTP_FLAG_REFRESH.0);
        let r = check(
            WinHttpOpenRequest(c.0, w!("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags),
            "opening the request",
        )?;
        let extra = (!extra.is_empty()).then_some(extra.as_slice());
        WinHttpSendRequest(r.0, extra, None, 0, 0, 0).context("sending the request (no internet?)")?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).context("waiting for GitHub")?;
        let mut status: u32 = 0;
        let mut len = 4u32;
        WinHttpQueryHeaders(
            r.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut len,
            std::ptr::null_mut(),
        )?;
        let mut body = Vec::new();
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(r.0, &mut avail)?;
            if avail == 0 {
                break;
            }
            ensure!(body.len() + avail as usize <= max_bytes, "answer is larger than {} kB; not using it", max_bytes >> 10);
            let start = body.len();
            body.resize(start + avail as usize, 0);
            let mut got = 0u32;
            WinHttpReadData(r.0, body[start..].as_mut_ptr().cast(), avail, &mut got)?;
            body.truncate(start + got as usize);
        }
        Ok(Response { status, body })
    }
}
