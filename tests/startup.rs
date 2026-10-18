//! The binary: what it logs at startup, at each verbosity, and how it stops.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use freeports_backend::config::{SourceLocation, Sources};
use freeports_backend::dataset;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

const ORPHANS: &str = "tiny-variants/orphans-additional";

/// A port free a moment ago, and never handed to another test of this run. A port the system
/// picks (`:0`) could be picked again for a parallel test once released, and the node of one test
/// would then answer for the other's; these come from a counter, below the system's ephemeral
/// range.
fn free_port() -> u16 {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    let base = 20_000 + (std::process::id() % 100) as u16 * 100;
    loop {
        let port = base + NEXT.fetch_add(1, Ordering::Relaxed);
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
}

fn answers(port: u16) -> bool {
    std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
}

/// A running node, with the lines it wrote to stderr until it accepted connections and the ones it
/// writes after.
struct Node {
    child: Child,
    lines: Vec<String>,
    port: u16,
    later: mpsc::Receiver<String>,
}

/// Starts the node on `tiny` with the orphans variant and `flags`; returns it once it accepts
/// connections.
fn start(flags: &[&str]) -> Node {
    let tiny = fixtures().join("tiny");
    let port = free_port();
    let mut child = Command::new(env!("CARGO_BIN_EXE_freeports-backend"))
        .arg("--output")
        .arg(tiny.join("output"))
        .arg("--input-db")
        .arg(tiny.join("input-db"))
        .arg("--additional")
        .arg(fixtures().join(ORPHANS))
        .args(["--host", "127.0.0.1", "--port", &port.to_string()])
        .args(flags)
        .env_remove("FREEPORTS_BACKEND_CONFIG")
        .env_remove("POLARS_MAX_THREADS")
        .current_dir(std::env::temp_dir())
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            if send.send(line.unwrap()).is_err() {
                break;
            }
        }
    });
    let mut waited = Duration::ZERO;
    while !answers(port) {
        assert!(waited < Duration::from_secs(10), "the node did not start");
        std::thread::sleep(Duration::from_millis(20));
        waited += Duration::from_millis(20);
    }
    // Every startup line is written before the first connection is accepted; some may still be
    // in the pipe.
    let mut lines = Vec::new();
    while let Ok(line) = receive.recv_timeout(Duration::from_millis(150)) {
        lines.push(line);
    }
    Node {
        child,
        lines,
        port,
        later: receive,
    }
}

fn load_warnings() -> Vec<String> {
    let tiny = fixtures().join("tiny");
    let sources = Sources {
        output: SourceLocation::LocalDir(tiny.join("output")),
        input_db: SourceLocation::LocalDir(tiny.join("input-db")),
        additional: Some(SourceLocation::LocalDir(fixtures().join(ORPHANS))),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(dataset::load(&sources)).unwrap().warnings
}

#[test]
fn by_default_the_summary_then_every_warning_then_the_address() {
    let Node {
        mut child, lines, ..
    } = start(&[]);
    child.kill().unwrap();
    let all = lines.join("\n");
    assert!(all.contains("output: "), "{all}");
    assert!(all.contains("(3 funds, 10 holdings)"), "{all}");
    assert!(all.contains("input database: "), "{all}");
    assert!(all.contains("version v1.0.0"), "{all}");
    assert!(all.contains("additional: "), "{all}");
    assert!(all.contains("target lists: L1, L2"), "{all}");
    let warnings = load_warnings();
    assert!(!warnings.is_empty());
    for warning in &warnings {
        assert!(all.contains(warning.as_str()), "missing: {warning}\n{all}");
    }
    let last = lines.last().unwrap();
    assert!(last.contains("listening on http://127.0.0.1:"), "{last}");
    assert!(
        !all.contains("freeports_backend::"),
        "no module path: {all}"
    );
}

#[test]
fn the_address_logged_is_the_one_bound() {
    let Node {
        mut child,
        lines,
        port,
        ..
    } = start(&[]);
    child.kill().unwrap();
    let last = lines.last().unwrap();
    assert!(
        last.ends_with(&format!("listening on http://127.0.0.1:{port}/")),
        "{last}"
    );
}

#[test]
fn at_warn_only_the_warnings() {
    let Node {
        mut child, lines, ..
    } = start(&["-q"]);
    child.kill().unwrap();
    let all = lines.join("\n");
    assert_eq!(lines.len(), load_warnings().len(), "{all}");
    assert!(lines.iter().all(|l| l.contains("WARN")), "{all}");
}

#[test]
fn at_error_nothing_on_a_node_that_loads() {
    let Node {
        mut child, lines, ..
    } = start(&["-qq"]);
    child.kill().unwrap();
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn the_worker_threads_are_logged() {
    let Node {
        mut child, lines, ..
    } = start(&["--threads", "2"]);
    child.kill().unwrap();
    let all = lines.join("\n");
    assert!(all.contains("worker threads: 2"), "{all}");
}

/// The names of the node's threads that start with `prefix`.
#[cfg(target_os = "linux")]
fn threads_named(child: &Child, prefix: &str) -> usize {
    std::fs::read_dir(format!("/proc/{}/task", child.id()))
        .unwrap()
        .filter(|task| {
            let comm = task.as_ref().unwrap().path().join("comm");
            std::fs::read_to_string(comm).is_ok_and(|name| name.starts_with(prefix))
        })
        .count()
}

#[cfg(target_os = "linux")]
#[test]
fn the_setting_sizes_the_query_pool_too() {
    use std::io::{Read, Write};
    let Node {
        mut child, port, ..
    } = start(&["--threads", "2"]);
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .write_all(
            b"GET /data/output/investments?order=Market%20value.desc HTTP/1.1\r\nHost: node\r\n\
              Connection: close\r\n\r\n",
        )
        .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    // The worker threads are counted in `tests/runtime.rs`: here Tokio's blocking pool, which
    // shares their name, would blur the count.
    let pool = threads_named(&child, "polars-");
    child.kill().unwrap();
    assert_eq!(pool, 2);
}

#[cfg(unix)]
mod stopping {
    use super::*;

    /// Sends `signal` to the node, then returns how it exited and what it wrote meanwhile.
    fn stop(node: Node, signal: &str) -> (std::process::ExitStatus, Vec<String>) {
        let Node {
            mut child, later, ..
        } = node;
        let sent = Command::new("kill")
            .args([&format!("-{signal}"), &child.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
        let mut waited = Duration::ZERO;
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if waited > Duration::from_secs(10) {
                child.kill().unwrap();
                panic!("the node did not stop on {signal}");
            }
            std::thread::sleep(Duration::from_millis(20));
            waited += Duration::from_millis(20);
        };
        (status, later.iter().collect())
    }

    #[test]
    fn on_sigterm_it_stops_cleanly() {
        let (status, lines) = stop(start(&[]), "TERM");
        assert!(status.success(), "{status}");
        let all = lines.join("\n");
        assert!(all.contains("SIGTERM received"), "{all}");
        assert!(lines.last().unwrap().ends_with("stopped"), "{all}");
    }

    #[test]
    fn on_sigint_it_stops_cleanly() {
        let (status, lines) = stop(start(&[]), "INT");
        assert!(status.success(), "{status}");
        let all = lines.join("\n");
        assert!(all.contains("SIGINT received"), "{all}");
    }

    #[test]
    fn stopping_is_silent_at_warn() {
        let (status, lines) = stop(start(&["-q"]), "TERM");
        assert!(status.success(), "{status}");
        assert!(lines.is_empty(), "{lines:?}");
    }

    #[test]
    fn the_port_is_released() {
        let node = start(&[]);
        let port = node.port;
        let (status, _) = stop(node, "TERM");
        assert!(status.success(), "{status}");
        assert!(!answers(port));
    }
}
