//! Minimal local HTTP server for the map page.
//!
//! Tile servers (e.g. tile.openstreetmap.org) reject requests without a
//! Referer, which is what a page opened from `file://` sends. Serving the page
//! from `http://127.0.0.1` gives it a proper origin.

use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

/// The server stops after this long without requests.
const IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const POLL_INTERVAL: Duration = Duration::from_millis(100);
const MAX_REQUEST_HEAD: usize = 16 * 1024;

/// Serves `html` on a random local port in a background thread and returns
/// its URL. The path is random so other local programs cannot guess it.
pub(super) fn serve(html: String) -> io::Result<String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let path = format!("/map-{:016x}{:016x}", random_u64(), random_u64());
    let url = format!("http://{}{path}", listener.local_addr()?);

    thread::Builder::new()
        .name("corrosint-map-server".into())
        .spawn(move || run(listener, &path, html.as_bytes(), IDLE_TIMEOUT))?;
    Ok(url)
}

fn run(listener: TcpListener, path: &str, body: &[u8], idle_timeout: Duration) {
    let mut last_request = Instant::now();
    while last_request.elapsed() < idle_timeout {
        match listener.accept() {
            Ok((stream, _)) => {
                last_request = Instant::now();
                // A failing client must not stop the server.
                let _ = respond(stream, path, body);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(POLL_INTERVAL)
            }
            Err(_) => thread::sleep(POLL_INTERVAL),
        }
    }
}

fn respond(mut stream: TcpStream, path: &str, body: &[u8]) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;

    let head = read_head(&mut stream)?;
    let mut request_line = head.lines().next().unwrap_or_default().split_whitespace();
    let (method, target) = (request_line.next(), request_line.next());

    let (status, content_type, body) = match (method, target) {
        (Some("GET"), Some(target)) if target == path => {
            ("200 OK", "text/html; charset=utf-8", body)
        }
        _ => ("404 Not Found", "text/plain", &b"not found"[..]),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    stream.flush()
}

/// Request line and headers (the body of a GET is empty).
fn read_head(stream: &mut TcpStream) -> io::Result<String> {
    let mut head = Vec::new();
    let mut buffer = [0; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < MAX_REQUEST_HEAD {
        let read = stream.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        head.extend_from_slice(&buffer[..read]);
    }
    Ok(String::from_utf8_lossy(&head).into_owned())
}

fn random_u64() -> u64 {
    // RandomState is seeded from the OS random source.
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(url_or_addr: &str, path: &str) -> String {
        let addr = url_or_addr
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap();
        let mut stream = TcpStream::connect(addr).unwrap();
        write!(stream, "GET {path} HTTP/1.1\r\nHost: {addr}\r\n\r\n").unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }

    #[test]
    fn serves_the_page_only_on_its_random_path() {
        let url = serve("<h1>map</h1>".into()).unwrap();
        assert!(url.starts_with("http://127.0.0.1:"));
        let path = &url[url.find("/map-").unwrap()..];

        let page = get(&url, path);
        assert!(page.starts_with("HTTP/1.1 200 OK"));
        assert!(page.contains("Content-Type: text/html; charset=utf-8"));
        assert!(page.ends_with("\r\n\r\n<h1>map</h1>"));

        // Served again, e.g. when the page is reloaded.
        assert!(get(&url, path).starts_with("HTTP/1.1 200 OK"));
        assert!(get(&url, "/").starts_with("HTTP/1.1 404"));
        assert!(get(&url, "/favicon.ico").starts_with("HTTP/1.1 404"));
    }

    #[test]
    fn paths_are_not_predictable() {
        let a = serve(String::new()).unwrap();
        let b = serve(String::new()).unwrap();
        let path = |url: &str| url[url.find("/map-").unwrap()..].to_owned();
        assert_ne!(path(&a), path(&b));
        assert_eq!(path(&a).len(), "/map-".len() + 32);
    }

    #[test]
    fn stops_after_the_idle_timeout() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let started = Instant::now();
        run(listener, "/x", b"", Duration::from_millis(250));
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
