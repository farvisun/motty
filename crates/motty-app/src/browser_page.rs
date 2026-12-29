//! Rendered pages in the web browser, where Motty has no web view of its
//! own: Markdown previews and agents' History. A server on this computer
//! hands them out rather than files, because Ubuntu's Firefox (a snap) can't
//! read hidden folders or `/tmp`.
//!
//! Each page has an address nobody can guess. Besides the page itself only
//! pictures, sound and video are served, from the document's own folder or
//! repository.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use crate::preview;

/// Pages kept; opening more forgets the oldest.
const KEPT: usize = 32;
/// The longest request line and headers read.
const MAX_REQUEST: u64 = 16 * 1024;

struct Page {
    token: String,
    html: Vec<u8>,
    /// The folder whose pictures the page may show.
    root: Option<PathBuf>,
}

type Pages = Arc<Mutex<VecDeque<Page>>>;

struct Server {
    port: u16,
    pages: Pages,
}

/// Serves `html` and returns its address. Its relative links resolve
/// against `dir`, the document's folder.
pub fn publish(html: String, dir: Option<&Path>) -> std::io::Result<String> {
    static SERVER: OnceLock<Server> = OnceLock::new();
    let server = match SERVER.get() {
        Some(server) => server,
        None => {
            let started = start()?;
            SERVER.get_or_init(|| started)
        }
    };
    let token = token()?;
    let dir = dir.and_then(|d| d.canonicalize().ok());
    let mut url = format!("http://127.0.0.1:{}/{token}/", server.port);
    if let Some(dir) = &dir {
        // The folder's own path, so `../` in the document works too.
        url.push_str(preview::file_url(dir).trim_start_matches("file:///"));
        url.push('/');
    }
    let mut pages = server.pages.lock().unwrap_or_else(PoisonError::into_inner);
    pages.push_back(Page {
        token,
        html: html.into_bytes(),
        root: dir.map(|d| root_of(&d)),
    });
    while pages.len() > KEPT {
        pages.pop_front();
    }
    Ok(url)
}

/// Where mermaid.js is, for a page from [`publish`].
pub const MERMAID_URL: &str = "/mermaid.js";

/// The repository holding `dir`, else `dir` itself.
fn root_of(dir: &Path) -> PathBuf {
    dir.ancestors()
        .find(|d| d.join(".git").exists())
        .unwrap_or(dir)
        .to_path_buf()
}

fn token() -> std::io::Result<String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn start() -> std::io::Result<Server> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let pages = Pages::default();
    let shared = pages.clone();
    std::thread::Builder::new()
        .name("browser-pages".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let pages = shared.clone();
                // A thread each: a browser may hold a connection open.
                let _ = std::thread::Builder::new()
                    .name("browser-page".into())
                    .spawn(move || {
                        if let Err(e) = answer(stream, &pages) {
                            tracing::debug!("browser page: {e}");
                        }
                    });
            }
        })?;
    Ok(Server { port, pages })
}

fn answer(mut stream: TcpStream, pages: &Pages) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut reader = BufReader::new((&stream).take(MAX_REQUEST));
    let mut request = String::new();
    reader.read_line(&mut request)?;
    // The headers go unused, but closing with them unread would reset the
    // connection.
    let mut line = String::new();
    while reader.read_line(&mut line)? > 0 && !line.trim_end().is_empty() {
        line.clear();
    }
    let reply = {
        let pages = pages.lock().unwrap_or_else(PoisonError::into_inner);
        find(&request, &pages)
    };
    let (status, kind, body) = match reply {
        Some(Reply::Bytes(kind, body)) => ("200 OK", kind, body),
        Some(Reply::File(kind, path)) => match std::fs::read(&path) {
            Ok(body) => ("200 OK", kind, body),
            Err(_) => not_found(),
        },
        None => not_found(),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(&body)
}

fn not_found() -> (&'static str, &'static str, Vec<u8>) {
    (
        "404 Not Found",
        "text/plain; charset=utf-8",
        b"Motty no longer has this page. Open it again from Motty.".to_vec(),
    )
}

#[derive(Debug, PartialEq)]
enum Reply {
    Bytes(&'static str, Vec<u8>),
    File(&'static str, PathBuf),
}

/// What a request line asks for, if it may have it.
fn find(request: &str, pages: &VecDeque<Page>) -> Option<Reply> {
    let mut words = request.split_whitespace();
    if words.next()? != "GET" {
        return None;
    }
    let path = words.next()?.split(['?', '#']).next()?;
    if path == MERMAID_URL {
        let js = preview::MERMAID_JS.as_bytes().to_vec();
        return Some(Reply::Bytes("text/javascript; charset=utf-8", js));
    }
    let (token, rest) = path.strip_prefix('/')?.split_once('/')?;
    let page = pages.iter().find(|p| p.token == token)?;
    if rest.is_empty() || rest.ends_with('/') {
        return Some(Reply::Bytes("text/html; charset=utf-8", page.html.clone()));
    }
    let file = Path::new("/").join(decode(rest)?);
    let kind = media_type(&crate::file_kind::extension(&file))?;
    // Links and `..` are followed before looking at where it is.
    let file = file.canonicalize().ok()?;
    let within = file.starts_with(page.root.as_ref()?) && file.is_file();
    within.then_some(Reply::File(kind, file))
}

/// Undoes `%20` and the like.
fn decode(text: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt as _;
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        out.push(if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?
        } else {
            b
        });
    }
    Some(std::ffi::OsString::from_vec(out).into())
}

fn media_type(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(url: &str) -> (String, Vec<u8>) {
        let rest = url.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_once('/').unwrap();
        let mut stream = TcpStream::connect(host).unwrap();
        write!(stream, "GET /{path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).unwrap();
        let end = reply.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&reply[..end]).into_owned();
        (head, reply[end + 4..].to_vec())
    }

    #[test]
    fn serves_a_page_and_only_its_pictures() {
        let dir = std::env::temp_dir().join(format!("motty-pages-{}", std::process::id()));
        let docs = dir.join("repo/my docs");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
        for (file, text) in [
            ("repo/my docs/a.png", "a"),
            ("repo/b.png", "b"),
            ("repo/secret.txt", "s"),
            ("outside.png", "o"),
        ] {
            std::fs::write(dir.join(file), text).unwrap();
        }
        let url = publish("<p>hi</p>".into(), Some(&docs)).unwrap();
        let up = |n: usize| {
            let mut parts: Vec<&str> = url.trim_end_matches('/').split('/').collect();
            parts.truncate(parts.len() - n);
            parts.join("/")
        };

        let (head, body) = get(&url);
        assert!(head.starts_with("HTTP/1.1 200") && head.contains("text/html"));
        assert_eq!(body, b"<p>hi</p>");
        assert_eq!(get(&format!("{url}a.png")).1, b"a");
        assert_eq!(get(&format!("{}/b.png", up(1))).1, b"b");
        for no in [
            format!("{}/secret.txt", up(1)),
            format!("{}/outside.png", up(2)),
            format!("{url}../../outside.png"),
            format!("{url}missing.png"),
        ] {
            assert!(get(&no).0.starts_with("HTTP/1.1 404"), "{no}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_wrong_address_finds_nothing() {
        let pages = VecDeque::from([Page {
            token: "right".into(),
            html: b"x".to_vec(),
            root: None,
        }]);
        assert!(find("GET /right/ HTTP/1.1", &pages).is_some());
        assert_eq!(find("GET /wrong/ HTTP/1.1", &pages), None);
        assert_eq!(find("GET / HTTP/1.1", &pages), None);
        assert_eq!(find("POST /right/ HTTP/1.1", &pages), None);
        assert_eq!(find("GET /right/etc/passwd HTTP/1.1", &pages), None);
        assert_eq!(find("GET /right/%zz.png HTTP/1.1", &pages), None);
    }
}
