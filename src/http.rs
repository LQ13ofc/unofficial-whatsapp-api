//! The local HTTP address: the same requests as the socket, for any language and any system, and the page to log in.
//! Only this PC reaches it, and only who has the token is answered.

use crate::{App, LARGEST, lang, media, ops};
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast::error::RecvError;

/// Tried first, so that a program can be set up once.
const PORT: u16 = 8791;
const HEAD: usize = 16 << 10;
const PAGE: &str = include_str!("login.html");

pub struct Door {
    pub port: u16,
    pub token: String,
}

pub fn secret() -> String {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).expect("the system gives random numbers");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}

fn saved(folder: &Path) -> PathBuf {
    folder.join("api.json")
}

impl Door {
    pub fn read(folder: &Path) -> Option<Self> {
        let kept: Value = serde_json::from_slice(&std::fs::read(saved(folder)).ok()?).ok()?;
        Some(Self { port: u16::try_from(kept["port"].as_u64()?).ok()?, token: kept["token"].as_str().filter(|t| t.len() >= 32)?.into() })
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Opens the port asked, the one of the last time, or the first that is free. The address and the token stay the same from then on.
    pub async fn open(folder: &Path, asked: Option<u16>) -> Result<(Self, TcpListener), String> {
        let old = Self::read(folder);
        let fixed = asked.or(old.as_ref().map(|d| d.port));
        let ports = fixed.map_or_else(|| (PORT..PORT + 20).collect(), |p| vec![p]);
        let mut listener = None;
        for port in ports {
            if let Ok(open) = TcpListener::bind(("127.0.0.1", port)).await {
                listener = Some(open);
                break;
            }
        }
        let listener = listener.ok_or_else(|| format!("port {} is in use: choose another with --port", fixed.unwrap_or(PORT)))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let door = Self { port, token: old.map_or_else(secret, |d| d.token) };
        let new = folder.join("api.json.new");
        crate::private(&new, json!({"url": door.url(), "port": port, "token": door.token}).to_string().as_bytes())
            .and_then(|()| std::fs::rename(&new, saved(folder)))
            .map_err(|e| format!("could not write {}: {e}", saved(folder).display()))?;
        Ok((door, listener))
    }

    /// Asks the running program, and gives each line of the answer. `events` goes on until the program ends.
    pub fn ask(&self, ask: &Value, mut line: impl FnMut(&str)) -> std::io::Result<()> {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", self.port))?;
        let (op, body) = (ask["op"].as_str().unwrap_or_default(), ask.to_string());
        let safe = !op.is_empty() && op.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
        let method = if op == "events" { "GET" } else { "POST" };
        write!(stream, "{method} /v1/{} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            if safe { op } else { "unknown" }, self.port, self.token, body.len())?;
        let mut answer = std::io::BufReader::new(stream);
        loop {
            let mut head = String::new();
            if answer.by_ref().take(HEAD as u64).read_line(&mut head)? == 0 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            if head.trim().is_empty() {
                break;
            }
        }
        for one in answer.lines() {
            let one = one?;
            let one = one.strip_prefix("data: ").unwrap_or(&one);
            if !one.is_empty() && !one.starts_with(':') {
                line(one);
            }
        }
        Ok(())
    }

    pub fn answer(&self, ask: &Value) -> std::io::Result<Value> {
        let mut got = Value::Null;
        self.ask(ask, |line| got = serde_json::from_str(line).unwrap_or_default())?;
        if got.is_object() { Ok(got) } else { Err(std::io::ErrorKind::InvalidData.into()) }
    }
}

struct Asked {
    method: String,
    path: String,
    host: String,
    origin: Option<String>,
    token: String,
    body: Vec<u8>,
    /// For what is poured in: whether it comes in chunks, and how much is to come.
    chunked: bool,
    length: Option<u64>,
}

/// None for what is not HTTP, or is too large.
async fn read(stream: &mut TcpStream) -> Option<Asked> {
    let mut bytes = Vec::new();
    let (mut asked, start, length, waits, poured) = loop {
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut request = httparse::Request::new(&mut headers);
        if let httparse::Status::Complete(start) = request.parse(&bytes).ok()? {
            let header = |name: &str| request.headers.iter().find(|h| h.name.eq_ignore_ascii_case(name)).map(|h| String::from_utf8_lossy(h.value).trim().to_string());
            let poured = request.method == Some("POST") && request.path.is_some_and(|p| p.starts_with("/call/"));
            let chunked = header("transfer-encoding").is_some();
            let told = header("content-length").map(|l| l.parse::<u64>()).transpose().ok()?;
            if !poured && (chunked || told.is_some_and(|l| l > LARGEST)) {
                return None;
            }
            // What is poured in may never end: it is read as it comes.
            let length = if poured { 0 } else { told.unwrap_or(0) as usize };
            let asked = Asked {
                method: request.method?.into(),
                path: request.path?.split('?').next()?.into(),
                host: header("host").unwrap_or_default(),
                origin: header("origin"),
                token: header("authorization").and_then(|a| a.strip_prefix("Bearer ").map(|t| t.trim().to_string())).unwrap_or_default(),
                body: Vec::new(),
                chunked,
                length: told,
            };
            break (asked, start, length, header("expect").is_some(), poured);
        }
        if bytes.len() > HEAD || stream.read_buf(&mut bytes).await.ok()? == 0 {
            return None;
        }
    };
    asked.body = bytes.split_off(start);
    if waits && (poured || asked.body.len() < length) {
        stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await.ok()?;
    }
    while asked.body.len() < length {
        if stream.read_buf(&mut asked.body).await.ok()? == 0 {
            return None;
        }
    }
    if !poured {
        asked.body.truncate(length);
    }
    Some(asked)
}

async fn reply(stream: &mut TcpStream, code: u16, kind: &str, body: &[u8]) -> std::io::Result<()> {
    let word = match code {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        503 => "Service Unavailable",
        _ => "Bad Gateway",
    };
    let head = format!(
        "HTTP/1.1 {code} {word}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.shutdown().await
}

async fn refuse(stream: &mut TcpStream, code: u16, error: &str, message: &str, portuguese: bool) -> std::io::Result<()> {
    reply(stream, code, "application/json", json!({"ok": false, "error": error, "message": lang::say(message, portuguese)}).to_string().as_bytes()).await
}

pub async fn serve(app: Arc<App>, mut stream: TcpStream) -> std::io::Result<()> {
    let Ok(Some(asked)) = tokio::time::timeout(Duration::from_secs(30), read(&mut stream)).await else {
        return refuse(&mut stream, 400, "bad_request", "Pedido inválido: não é um objeto JSON", lang::portuguese()).await;
    };
    let Some(door) = &app.door else { return Ok(()) };
    let own = [format!("127.0.0.1:{}", door.port), format!("localhost:{}", door.port)];
    // A site open in the browser may not ask, nor reach here under a name of its own.
    if !own.contains(&asked.host) || asked.origin.as_ref().is_some_and(|o| !own.iter().any(|h| *o == format!("http://{h}"))) {
        return refuse(&mut stream, 403, "forbidden", "Este endereço não existe", lang::portuguese()).await;
    }
    let (method, path) = (asked.method.as_str(), asked.path.as_str());
    match (method, path) {
        ("GET", "/" | "/login") => return reply(&mut stream, 200, "text/html; charset=utf-8", PAGE.as_bytes()).await,
        ("GET", "/openapi.json") => return reply(&mut stream, 200, "application/json", ops::openapi(&door.url()).to_string().as_bytes()).await,
        // The page has a key that serves once: the token is never in an address.
        ("POST", "/session") => {
            let key = String::from_utf8_lossy(&asked.body).into_owned();
            return if app.use_ticket(&key) {
                reply(&mut stream, 200, "application/json", json!({"ok": true, "token": door.token}).to_string().as_bytes()).await
            } else {
                refuse(&mut stream, 401, "unauthorized", "Esta chave não vale", lang::portuguese()).await
            };
        }
        _ => {}
    }
    if !same(&asked.token, &door.token) {
        return refuse(&mut stream, 401, "unauthorized", "Esta chave não vale", lang::portuguese()).await;
    }
    if let ("GET", Some(name)) = (method, path.strip_prefix("/files/")) {
        let bytes = media::plain(name).and_then(|name| std::fs::read(app.files().join(name)).ok());
        return match bytes {
            Some(bytes) => reply(&mut stream, 200, "application/octet-stream", &bytes).await,
            None => refuse(&mut stream, 404, "not_found", "Este arquivo não existe", lang::portuguese()).await,
        };
    }
    if let Some(sound) = match path { "/call/sound" => Some(true), "/call/video" => Some(false), _ => None } {
        return match method {
            "GET" if app.open_call().is_ok() => flow(&app, stream, sound).await,
            "POST" => match pour(&app, &mut stream, asked, sound).await {
                Ok(()) => reply(&mut stream, 200, "application/json", b"{\"ok\":true}").await,
                Err((error, message)) => refuse(&mut stream, if error == "not_found" { 404 } else { 400 }, error, &message, lang::portuguese()).await,
            },
            _ => refuse(&mut stream, 404, "not_found", "Nenhuma ligação aberta", lang::portuguese()).await,
        };
    }
    let Some(op) = path.strip_prefix("/v1/").filter(|op| ops::known(op)) else {
        return refuse(&mut stream, 404, "not_found", "Pedido desconhecido. {\"op\":\"help\"} lista todos", lang::portuguese()).await;
    };
    if method != "POST" && !(method == "GET" && ops::reads(op)) {
        return refuse(&mut stream, 405, "bad_request", "Este endereço não existe", lang::portuguese()).await;
    }
    if op == "events" {
        return events(&app, stream).await;
    }
    let mut ask: Value = if asked.body.is_empty() { json!({}) } else { serde_json::from_slice(&asked.body).unwrap_or_default() };
    drop(asked.body);
    if !ask.is_object() {
        return refuse(&mut stream, 400, "bad_request", "Pedido inválido: não é um objeto JSON", lang::portuguese()).await;
    }
    ask["op"] = op.into();
    let answer = app.reply(&ask).await;
    let code = match answer["error"].as_str() {
        None => 200,
        Some("bad_request") => 400,
        Some("not_found") => 404,
        Some("busy") => 409,
        Some("offline") => 503,
        Some(_) => 502,
    };
    reply(&mut stream, code, "application/json", answer.to_string().as_bytes()).await
}

/// The sound or the picture of the other side, until the call ends.
async fn flow(app: &App, mut stream: TcpStream, sound: bool) -> std::io::Result<()> {
    let mut from = if sound { &app.heard } else { &app.seen }.subscribe();
    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n").await?;
    loop {
        match tokio::time::timeout(Duration::from_secs(1), from.recv()).await {
            Ok(Ok(piece)) => stream.write_all(&piece).await?,
            // Too slow to follow: it goes on from now.
            Ok(Err(RecvError::Lagged(_))) => {}
            Ok(Err(RecvError::Closed)) => return Ok(()),
            Err(_) if app.open_call().is_err() => return Ok(()),
            Err(_) => {}
        }
    }
}

/// Takes what is whole out of a body in chunks. `left` is what the present chunk still has, its line end included. True at the last one.
fn unchunk(bytes: &mut Vec<u8>, left: &mut u64, out: &mut Vec<u8>) -> Option<bool> {
    loop {
        if *left == 0 {
            match httparse::parse_chunk_size(bytes).ok()? {
                httparse::Status::Complete((_, 0)) => return Some(true),
                httparse::Status::Complete((start, size)) => {
                    bytes.drain(..start);
                    *left = size.checked_add(2)?;
                }
                httparse::Status::Partial => return Some(false),
            }
        }
        let here = (bytes.len() as u64).min(*left);
        out.extend_from_slice(&bytes[..here.min(left.saturating_sub(2)) as usize]);
        bytes.drain(..here as usize);
        *left -= here;
        if *left > 0 {
            return Some(false);
        }
    }
}

/// Gives the call what comes, until it ends.
async fn pour(app: &App, stream: &mut TcpStream, asked: Asked, sound: bool) -> Result<(), crate::Problem> {
    let mut to = crate::raw::Pour::new(&app.state().given, sound).ok_or_else(|| ("not_found", "Nenhuma ligação aberta".to_string()))?;
    let (mut bytes, mut left, mut total) = (asked.body, 0, 0);
    loop {
        let ended = if asked.chunked {
            let mut out = Vec::new();
            let ended = unchunk(&mut bytes, &mut left, &mut out).ok_or_else(|| crate::bad("Pedido inválido"))?;
            to.give(&out).await?;
            ended
        } else {
            total += bytes.len() as u64;
            to.give(&bytes).await?;
            bytes.clear();
            asked.length.is_some_and(|l| total >= l)
        };
        if ended || stream.read_buf(&mut bytes).await.map_err(crate::failed)? == 0 {
            return to.end().await;
        }
    }
}

/// Server-sent events: `data: {…}` for each.
async fn events(app: &App, mut stream: TcpStream) -> std::io::Result<()> {
    let mut events = app.events.subscribe();
    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\ndata: {\"ok\":true}\n\n").await?;
    loop {
        // Now and then something is written, to find out who left.
        match tokio::time::timeout(Duration::from_secs(20), events.recv()).await {
            Err(_) => stream.write_all(b": \n\n").await?,
            Ok(Ok(event)) => stream.write_all(format!("data: {event}\n\n").as_bytes()).await?,
            // Too slow to follow: it asks for the list again.
            Ok(Err(RecvError::Lagged(_))) => stream.write_all(b"data: {\"event\":\"chats\"}\n\n").await?,
            Ok(Err(RecvError::Closed)) => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn joins_chunks_cut_anywhere() {
        let whole = b"4\r\nabcd\r\n2;x=1\r\nef\r\n0\r\n\r\n";
        for size in 1..whole.len() {
            let (mut bytes, mut left, mut out, mut ended) = (Vec::new(), 0, Vec::new(), false);
            for piece in whole.chunks(size) {
                bytes.extend_from_slice(piece);
                ended = super::unchunk(&mut bytes, &mut left, &mut out).unwrap();
                if ended { break }
            }
            assert!(ended && out == b"abcdef", "{size}: {out:?}");
        }
        assert!(super::unchunk(&mut b"zz\r\n".to_vec(), &mut 0, &mut Vec::new()).is_none());
    }
}
