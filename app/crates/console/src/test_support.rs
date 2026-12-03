//! Test support: a fake HTTP server on `127.0.0.1:0` that records each request and answers it
//! with a scripted handler, and brain roots in temporary folders.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// One request as the fake server read it.
#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    /// The request line and every header, as sent.
    pub head: String,
    pub body: Vec<u8>,
}

impl Request {
    /// The value of the first header with this name, any case.
    pub fn header(&self, name: &str) -> Option<String> {
        self.head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim()
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().to_string())
        })
    }
}

type Handler = dyn Fn(&Request, &mut TcpStream) + Send + Sync;

/// A server that answers each connection on its own thread.
pub struct FakeServer {
    pub port: u16,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl FakeServer {
    pub fn start(handler: impl Fn(&Request, &mut TcpStream) + Send + Sync + 'static) -> FakeServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
        let port = listener.local_addr().expect("the bound address").port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let handler: Arc<Handler> = Arc::new(handler);
        let recorded = requests.clone();
        thread::spawn(move || {
            for connection in listener.incoming() {
                let Ok(mut stream) = connection else { continue };
                let (recorded, handler) = (recorded.clone(), handler.clone());
                thread::spawn(move || {
                    if let Some(request) = read_request(&mut stream) {
                        recorded
                            .lock()
                            .expect("the request log")
                            .push(request.clone());
                        handler(&request, &mut stream);
                    }
                    let _ = stream.flush();
                });
            }
        });
        FakeServer { port, requests }
    }

    /// A server that answers every request with one JSON body.
    pub fn json(status: u16, body: &str) -> FakeServer {
        let body = body.to_string();
        FakeServer::start(move |_, stream| respond(stream, status, &body))
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().expect("the request log").clone()
    }
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let end = line == "\r\n";
        head.push_str(&line);
        if end {
            break;
        }
    }
    let first = head.lines().next()?.to_string();
    let mut parts = first.split(' ');
    let (method, path) = (parts.next()?.to_string(), parts.next()?.to_string());
    let mut request = Request {
        method,
        path,
        head,
        body: Vec::new(),
    };
    let length: usize = request
        .header("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    request.body = vec![0; length];
    reader.read_exact(&mut request.body).ok()?;
    Some(request)
}

/// One whole JSON answer, then the connection closes (HTTP/1.0).
pub fn respond(stream: &mut TcpStream, status: u16, body: &str) {
    let head = format!(
        "HTTP/1.0 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
}

/// The head of an NDJSON stream, without a length: the body ends when the connection closes.
pub fn stream_head(stream: &mut TcpStream) {
    let _ = stream.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: application/x-ndjson\r\n\r\n");
    let _ = stream.flush();
}

/// A brain root in a new temporary folder.
pub fn temp_root(name: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let path =
        std::env::temp_dir().join(format!("protean-console-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(path.join("state")).expect("a temporary brain root");
    path
}

/// Writes `state/current` and `state/<task>/console.json`.
pub fn write_console(root: &Path, task: &str, host: &str, port: u16, pid: i64, token: &str) {
    std::fs::create_dir_all(root.join("state").join(task)).expect("the session folder");
    std::fs::write(root.join("state/current"), format!("{task}\n")).expect("state/current");
    let file =
        serde_json::json!({ "host": host, "port": port, "token": token, "pid": pid, "task": task });
    std::fs::write(
        root.join("state").join(task).join("console.json"),
        file.to_string(),
    )
    .expect("console.json");
}

/// Writes `state/lobby.json`.
pub fn write_lobby(root: &Path, host: &str, port: u16, pid: i64, token: &str) {
    let file = serde_json::json!({ "host": host, "port": port, "token": token, "pid": pid });
    std::fs::write(root.join("state/lobby.json"), file.to_string()).expect("lobby.json");
}

/// The pid of a process that ran and was reaped: no process has it now.
pub fn dead_pid() -> i64 {
    let mut child = std::process::Command::new("/usr/bin/true")
        .spawn()
        .expect("spawn /usr/bin/true");
    let pid = i64::from(child.id());
    child.wait().expect("reap the child");
    pid
}

/// This test process's pid: alive.
pub fn live_pid() -> i64 {
    i64::from(std::process::id())
}

/// The fixture's text, from `crates/console/fixtures/`.
pub fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("fixture {}: {e}", path.display()))
}
