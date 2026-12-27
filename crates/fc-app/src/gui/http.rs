//! HTTPS with the Windows TLS stack and system proxy, as `WebClient` used.

use std::path::Path;

use crate::upgrade::{Http, HttpError, save_body};

pub struct Client;

fn request(url: &str) -> Result<reqwest::blocking::Response, HttpError> {
    let client = reqwest::blocking::Client::builder()
        // A download may take longer than the default limit on the whole
        // request.
        .timeout(None)
        .connect_timeout(std::time::Duration::from_secs(100))
        .build()?;
    Ok(client.get(url).send()?.error_for_status()?)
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
