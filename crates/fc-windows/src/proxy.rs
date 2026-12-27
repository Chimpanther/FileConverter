//! The part of the system proxy settings that has to be evaluated: automatic
//! detection (WPAD) and configuration scripts (PAC). The original's
//! `WebClient` used them through .NET's default proxy. A fixed proxy server is
//! left to the HTTP library.

use std::ffi::c_void;

use windows::Win32::Foundation::{GlobalFree, HGLOBAL, WIN32_ERROR};
use windows::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_LOGIN_FAILURE, WINHTTP_ACCESS_TYPE_NAMED_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY,
    WINHTTP_AUTO_DETECT_TYPE_DHCP, WINHTTP_AUTO_DETECT_TYPE_DNS_A, WINHTTP_AUTOPROXY_AUTO_DETECT,
    WINHTTP_AUTOPROXY_CONFIG_URL, WINHTTP_AUTOPROXY_OPTIONS, WINHTTP_CURRENT_USER_IE_PROXY_CONFIG,
    WINHTTP_PROXY_INFO, WinHttpCloseHandle, WinHttpGetIEProxyConfigForCurrentUser,
    WinHttpGetProxyForUrl, WinHttpOpen,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

/// Where a request is to be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Direct,
    /// `host:port` of proxy servers, to be tried in this order. Not empty.
    Proxy(Vec<String>),
}

/// The user's automatic proxy settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoProxy {
    detect: bool,
    script: Option<HSTRING>,
}

/// Takes over a string WinHTTP allocated.
fn take(string: PWSTR) -> Option<HSTRING> {
    if string.is_null() {
        return None;
    }
    // SAFETY: WinHTTP returns NUL terminated strings.
    let copy = HSTRING::from_wide(unsafe { string.as_wide() });
    // SAFETY: WinHTTP allocates them with `GlobalAlloc` for the caller to
    // free, and `string` is not used again. Its result carries no information.
    let _ = unsafe { GlobalFree(Some(HGLOBAL(string.0.cast()))) };
    Some(copy)
}

/// The proxies for `url` in a WinHTTP list such as `a:80;b:80` or
/// `http=a:80 https=b:80`.
fn proxies_for(list: &str, url: &str) -> Vec<String> {
    let scheme = url.split_once(':').map_or("", |(scheme, _)| scheme);
    list.split([';', ' ', '\t', '\r', '\n'])
        .filter(|entry| !entry.is_empty())
        .filter_map(|entry| match entry.split_once('=') {
            Some((of, server)) => of.eq_ignore_ascii_case(scheme).then_some(server),
            None => Some(entry),
        })
        .map(|server| {
            server
                .split_once("://")
                .map_or(server, |(_, rest)| rest)
                .to_owned()
        })
        .collect()
}

struct Session(*mut c_void);

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by us and is closed once.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

impl AutoProxy {
    /// `None` when neither detection nor a script is configured.
    pub fn of_current_user() -> Option<Self> {
        let mut config = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
        // SAFETY: `config` is live for the call.
        unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut config) }.ok()?;
        let script = take(config.lpszAutoConfigUrl).filter(|script| !script.is_empty());
        take(config.lpszProxy);
        take(config.lpszProxyBypass);
        let detect = config.fAutoDetect.as_bool();
        (detect || script.is_some()).then_some(Self { detect, script })
    }

    /// Settings that name the configuration script at `url`.
    pub fn from_script(url: &str) -> Self {
        Self {
            detect: false,
            script: Some(url.into()),
        }
    }

    /// Finds the route to `url`: by detection first, then by the script.
    /// `None` when neither gives an answer, so that the fixed settings apply.
    /// This may take seconds and downloads scripts.
    pub fn route(&self, url: &str) -> Option<Route> {
        // SAFETY: the agent name is static and no proxy is named.
        let session = unsafe {
            WinHttpOpen(
                w!("FileConverter"),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        };
        if session.is_null() {
            return None;
        }
        let session = Session(session);
        let detection = self.detect.then(|| WINHTTP_AUTOPROXY_OPTIONS {
            dwFlags: WINHTTP_AUTOPROXY_AUTO_DETECT,
            dwAutoDetectFlags: WINHTTP_AUTO_DETECT_TYPE_DHCP | WINHTTP_AUTO_DETECT_TYPE_DNS_A,
            ..WINHTTP_AUTOPROXY_OPTIONS::default()
        });
        let script = self
            .script
            .as_ref()
            .map(|script| WINHTTP_AUTOPROXY_OPTIONS {
                dwFlags: WINHTTP_AUTOPROXY_CONFIG_URL,
                lpszAutoConfigUrl: PCWSTR(script.as_ptr()),
                ..WINHTTP_AUTOPROXY_OPTIONS::default()
            });
        let url_w = HSTRING::from(url);
        [detection, script]
            .into_iter()
            .flatten()
            .find_map(|mut options| {
                let mut found = WINHTTP_PROXY_INFO::default();
                let mut ask = |options: &mut WINHTTP_AUTOPROXY_OPTIONS| {
                    // SAFETY: the session is open; `url_w`, the script address
                    // `options` points to, `options` and `found` outlive the
                    // call.
                    unsafe { WinHttpGetProxyForUrl(session.0, &url_w, options, &mut found) }
                };
                // Without credentials first, which lets Windows use its cache;
                // fetching the script may need them.
                if let Err(error) = ask(&mut options) {
                    if error.code() != WIN32_ERROR(ERROR_WINHTTP_LOGIN_FAILURE).to_hresult() {
                        return None;
                    }
                    options.fAutoLogonIfChallenged = true.into();
                    ask(&mut options).ok()?;
                }
                let proxies = take(found.lpszProxy);
                take(found.lpszProxyBypass);
                if found.dwAccessType != WINHTTP_ACCESS_TYPE_NAMED_PROXY {
                    return Some(Route::Direct);
                }
                let servers = proxies_for(&proxies?.to_string_lossy(), url);
                (!servers.is_empty()).then_some(Route::Proxy(servers))
            })
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn the_proxies_of_the_scheme_are_listed_in_order() {
        let url = "https://example.invalid/a";
        for (list, expected) in [
            ("a:80", &["a:80"][..]),
            ("a:80;b:81", &["a:80", "b:81"]),
            ("http=a:80 https=b:81", &["b:81"]),
            ("HTTPS=http://b:81", &["b:81"]),
            ("ftp=a:80", &[]),
            ("", &[]),
        ] {
            assert_eq!(proxies_for(list, url), expected, "{list:?}");
        }
    }

    /// Serves one configuration script, as often as asked, and returns its
    /// address.
    fn serve(script: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
        let address = format!(
            "http://{}/proxy.pac",
            listener.local_addr().expect("address")
        );
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut request = [0; 4096];
                let _ = stream.read(&mut request);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{script}",
                    script.len()
                );
            }
        });
        address
    }

    #[test]
    fn a_configuration_script_chooses_the_route() {
        let script = serve(
            "function FindProxyForURL(url, host) {\n\
             if (host == \"proxied.invalid\") return \"PROXY cache.invalid:3128\";\n\
             return \"DIRECT\";\n}\n",
        );
        let settings = AutoProxy::from_script(&script);
        assert_eq!(
            settings.route("http://proxied.invalid/version.xml"),
            Some(Route::Proxy(vec!["cache.invalid:3128".to_owned()]))
        );
        assert_eq!(
            settings.route("http://other.invalid/version.xml"),
            Some(Route::Direct)
        );
    }

    #[test]
    fn a_script_that_cannot_be_fetched_gives_no_route() {
        // A port that was just free.
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .expect("a local port")
            .port();
        let settings = AutoProxy::from_script(&format!("http://127.0.0.1:{port}/proxy.pac"));
        assert_eq!(settings.route("http://proxied.invalid/"), None);
    }
}
