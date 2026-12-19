use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};
use wigner_proto::Command;

pub(super) fn request(addr: &str) -> Result<(), String> {
    shutdown(addr).map_err(|e| e.to_string())
}

// Osobne połączenie działa także podczas ponownego łączenia głównego klienta.
// Czytamy powtórkę zdarzeń do końca, żeby serwer mógł przejść do odbioru komendy.
fn shutdown(addr: &str) -> io::Result<()> {
    let addr = addr
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| io::Error::other("brak adresu"))?;
    let connect = || TcpStream::connect_timeout(&addr, Duration::from_secs(4));
    let stream = match connect() {
        Ok(s) => s,
        Err(e) if e.kind() == ErrorKind::ConnectionRefused => {
            // Widget mógł wystartować przed asystentem.
            std::thread::sleep(Duration::from_secs(1));
            match connect() {
                Err(e) if e.kind() == ErrorKind::ConnectionRefused => return Ok(()),
                result => result?,
            }
        }
        Err(e) => return Err(e),
    };
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    stream.set_read_timeout(Some(Duration::from_secs(8)))?;
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let hello: serde_json::Value = serde_json::from_str(&line)?;
    if hello["type"] != "hello" || !hello["pid"].is_u64() {
        return Err(io::Error::other("nieznana odpowiedź serwera"));
    }
    writeln!(&stream, "{}", serde_json::to_string(&Command::Shutdown)?)?;
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut confirmed = false;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::Error::other("asystent nadal działa"));
        }
        stream.set_read_timeout(Some(remaining))?;
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Err(e) if e.kind() == ErrorKind::ConnectionReset => break,
            Err(e) => return Err(e),
            Ok(_) => {
                let event: serde_json::Value = serde_json::from_str(&line)?;
                confirmed |= event["type"] == "status"
                    && event["msg"] == "zamykam"
                    && event["replay"] != true;
            }
        }
    }
    if confirmed || matches!(connect(), Err(e) if e.kind() == ErrorKind::ConnectionRefused) {
        Ok(())
    } else {
        Err(io::Error::other("brak potwierdzenia zamknięcia"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn simulate(reply: &'static str) -> io::Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?.to_string();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            writeln!(socket, r#"{{"type":"hello","pid":42}}"#).unwrap();
            let mut line = String::new();
            BufReader::new(&socket).read_line(&mut line).unwrap();
            assert_eq!(line.trim(), r#"{"cmd":"shutdown"}"#);
            writeln!(socket, "{reply}").unwrap();
            drop(socket);
            listener
        });
        let result = shutdown(&addr);
        drop(server.join().unwrap());
        result
    }

    #[test]
    fn accepts_live_shutdown_status_followed_by_disconnect() {
        simulate(r#"{"type":"status","msg":"zamykam"}"#).unwrap();
    }

    #[test]
    fn dropped_client_with_replayed_status_is_not_shutdown() {
        assert!(simulate(r#"{"type":"status","msg":"zamykam","replay":true}"#).is_err());
    }
}
