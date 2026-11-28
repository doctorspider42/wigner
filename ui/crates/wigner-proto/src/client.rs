//! Klient TCP w osobnym wątku: łączy się, czyta linie, a jak asystent padnie —
//! cierpliwie łączy się od nowa. Zero async, zero tokio — tu nie ma czego zrównoleglać.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::event::{Command, Event, ParseError};

/// Uchwyt do wysyłania komend do asystenta. Tani do klonowania; działa, gdy jest połączenie.
#[derive(Clone, Default)]
pub struct Commander(Arc<Mutex<Option<TcpStream>>>);

impl Commander {
    pub fn send(&self, cmd: &Command) -> Result<(), String> {
        let mut line = serde_json::to_string(cmd).map_err(|e| e.to_string())?;
        line.push('\n');
        let mut guard = self.0.lock().map_err(|_| "zatruty mutex".to_string())?;
        let s = guard.as_mut().ok_or_else(|| "brak połączenia z asystentem".to_string())?;
        s.write_all(line.as_bytes()).map_err(|e| format!("nie wysłałem: {e}"))
    }

    pub fn connected(&self) -> bool {
        self.0.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    fn set(&self, s: Option<TcpStream>) {
        if let Ok(mut g) = self.0.lock() {
            *g = s;
        }
    }
}

#[derive(Debug)]
pub enum ClientMsg {
    Connected { addr: SocketAddr },
    Disconnected { reason: String },
    Event(Event),
    BadLine { line: String, err: String },
}

/// Odpala wątek klienta. `wake` jest wołane po każdej wiadomości (np. `ctx.request_repaint()`).
pub fn spawn(addr: String, wake: impl Fn() + Send + 'static) -> (Receiver<ClientMsg>, Commander) {
    let (tx, rx) = mpsc::channel();
    let cmd = Commander::default();
    let c2 = cmd.clone();
    thread::Builder::new()
        .name("wigner-client".into())
        .spawn(move || run(addr, tx, wake, c2))
        .expect("spawn client thread");
    (rx, cmd)
}

fn run(addr: String, tx: Sender<ClientMsg>, wake: impl Fn(), commander: Commander) {
    let send = |m: ClientMsg| {
        let ok = tx.send(m).is_ok();
        wake();
        ok
    };
    let mut last_reason = String::new();
    loop {
        match connect(&addr) {
            Ok((stream, sa)) => {
                last_reason.clear();
                commander.set(stream.try_clone().ok().inspect(|w| {
                    w.set_write_timeout(Some(Duration::from_millis(500))).ok();
                }));
                if !send(ClientMsg::Connected { addr: sa }) {
                    return;
                }
                let reason = pump(stream, &send);
                commander.set(None);
                if !send(ClientMsg::Disconnected { reason }) {
                    return;
                }
            }
            Err(reason) => {
                // nie spamuj UI tym samym błędem co sekundę
                if reason != last_reason {
                    if !send(ClientMsg::Disconnected { reason: reason.clone() }) {
                        return;
                    }
                    last_reason = reason;
                }
            }
        }
        thread::sleep(Duration::from_millis(700));
    }
}

fn connect(addr: &str) -> Result<(TcpStream, SocketAddr), String> {
    let sa = addr
        .to_socket_addrs()
        .map_err(|e| format!("zły adres {addr}: {e}"))?
        .next()
        .ok_or_else(|| format!("adres {addr} nic nie znaczy"))?;
    let s = TcpStream::connect_timeout(&sa, Duration::from_secs(1)).map_err(|e| format!("{sa}: {e}"))?;
    s.set_nodelay(true).ok();
    Ok((s, sa))
}

fn pump(stream: TcpStream, send: &impl Fn(ClientMsg) -> bool) -> String {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => return "asystent zamknął połączenie".into(),
            Ok(_) => {
                let l = line.trim_end();
                if l.is_empty() {
                    continue;
                }
                let msg = match Event::parse(l) {
                    Ok(e) => ClientMsg::Event(e),
                    Err(e @ (ParseError::Json(_) | ParseError::NotObject)) => {
                        ClientMsg::BadLine { line: l.to_owned(), err: e.to_string() }
                    }
                };
                if !send(msg) {
                    return "UI zamknięte".into();
                }
            }
            Err(e) => return format!("błąd odczytu: {e}"),
        }
    }
}
