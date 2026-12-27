//! HTTPS with the Windows TLS stack and system proxy, as `WebClient` used.

use std::path::Path;

use fc_windows::{AutoProxy, Route};

use crate::upgrade::{Http, HttpError, save_body};

pub struct Client;

fn request(url: &str) -> Result<reqwest::blocking::Response, HttpError> {
    request_with(url, AutoProxy::of_current_user())
}

fn request_with(
    url: &str,
    auto: Option<AutoProxy>,
) -> Result<reqwest::blocking::Response, HttpError> {
    if let Some(auto) = auto {
        let choices = match auto.route(url) {
            Some(Route::Proxy(servers)) => servers.len(),
            Some(Route::Direct) => 1,
            None => 0,
        };
        // Each proxy of the answer in turn, as .NET's default proxy did.
        for choice in 0..choices {
            let auto = auto.clone();
            // Asked for every address, redirections included.
            let proxy = reqwest::Proxy::custom(move |url| match auto.route(url.as_str()) {
                Some(Route::Proxy(servers)) => servers
                    .get(choice)
                    .or(servers.last())
                    .map(|server| format!("http://{server}")),
                Some(Route::Direct) | None => None,
            });
            match builder().proxy(proxy).build()?.get(url).send() {
                Err(error) if error.is_connect() => {}
                answer => return Ok(answer?.error_for_status()?),
            }
        }
    }
    // Without an answer from detection or the script, or with none of its
    // proxies reachable, the library applies the fixed proxy settings.
    Ok(builder().build()?.get(url).send()?.error_for_status()?)
}

fn builder() -> reqwest::blocking::ClientBuilder {
    reqwest::blocking::Client::builder()
        // A download may take longer than the default limit on the whole
        // request.
        .timeout(None)
        .connect_timeout(std::time::Duration::from_secs(100))
}

impl Http for Client {
    fn get(&self, url: &str) -> Result<Vec<u8>, HttpError> {
        Ok(request(url)?.bytes()?.to_vec())
    }

    fn download(
        &self,
        url: &str,
        path: &Path,
        progress: &mut dyn FnMut(i32),
    ) -> Result<(), HttpError> {
        let mut response = request(url)?;
        let total = response.content_length();
        save_body(&mut response, total, path, progress)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    use super::*;

    /// Answers each connection with the next response and returns the base
    /// address.
    fn serve(responses: Vec<(&'static str, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
        let address = format!("http://{}", listener.local_addr().expect("address"));
        std::thread::spawn(move || {
            for (status, body) in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut request = [0; 4096];
                let _ = stream.read(&mut request);
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        address
    }

    #[test]
    fn bodies_are_fetched_and_error_statuses_fail() {
        let base = serve(vec![
            ("200 OK", b"text".to_vec()),
            ("404 Not Found", b"no".to_vec()),
        ]);
        assert_eq!(Client.get(&format!("{base}/a")).expect("body"), b"text");
        assert!(Client.get(&format!("{base}/b")).is_err());
    }

    #[test]
    fn a_configuration_script_is_obeyed_after_redirections_too() {
        // Stands for the proxy: it is asked for the full address.
        let proxy = serve(vec![("200 OK", b"through the proxy".to_vec())]);
        let proxy = proxy.trim_start_matches("http://");
        let script = format!(
            "function FindProxyForURL(url, host) {{\n\
             if (host == \"proxied.invalid\") return \"PROXY {proxy}\";\n\
             return \"DIRECT\";\n}}\n"
        );
        // WinHTTP may or may not keep the script between questions.
        let scripts = serve(vec![("200 OK", script.into_bytes()); 8]);
        // Reached directly, and sends the request on to a proxied host.
        let origin = serve(vec![(
            "302 Found\r\nLocation: http://proxied.invalid/version.xml",
            Vec::new(),
        )]);
        let auto = AutoProxy::from_script(&format!("{scripts}/proxy.pac"));
        let response = request_with(&format!("{origin}/version.xml"), Some(auto))
            .expect("answered by the proxy");
        assert_eq!(response.text().expect("body"), "through the proxy");
    }

    #[test]
    fn an_unreachable_proxy_of_a_script_is_passed_over() {
        // A port that was just free: nothing listens there.
        let dead = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .expect("a local port");
        let origin = serve(vec![("200 OK", b"directly".to_vec())]);
        let url = format!("{origin}/version.xml");
        let script =
            format!("function FindProxyForURL(url, host) {{ return \"PROXY {dead}\"; }}\n");
        let scripts = serve(vec![("200 OK", script.into_bytes()); 8]);
        let auto = AutoProxy::from_script(&format!("{scripts}/proxy.pac"));
        assert_eq!(auto.route(&url), Some(Route::Proxy(vec![dead.to_string()])));
        let response = request_with(&url, Some(auto)).expect("reached without the proxy");
        assert_eq!(response.text().expect("body"), "directly");
    }

    #[test]
    fn downloads_are_saved_with_progress() {
        let body = vec![42; 300_000];
        let base = serve(vec![("200 OK", body.clone())]);
        let path = std::env::temp_dir().join(format!("fc-http-{}.bin", std::process::id()));
        let mut seen = Vec::new();
        Client
            .download(&format!("{base}/setup.msi"), &path, &mut |percent| {
                seen.push(percent);
            })
            .expect("downloaded");
        assert_eq!(seen.last(), Some(&100));
        assert_eq!(std::fs::read(&path).expect("file"), body);
        let _ = std::fs::remove_file(&path);
    }
}
