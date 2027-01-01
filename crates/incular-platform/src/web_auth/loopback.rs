//! One-shot desktop callback over IPv4 loopback only.
use super::{MAX_ADDRESS, Outcome, Session, TIMEOUT};
use crate::{
    device::{DeviceError, spawn},
    links,
};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

/// Starts listening before opening the user's default browser.
pub fn open(session: Session) {
    if session.is_finished() {
        return;
    }
    if let Err(error) = listen(session.clone()) {
        session.finish(Err(error));
        return;
    }
    let browser = links::open(session.request().url().as_str());
    drop(spawn(async move {
        if let Err(error) = browser.await {
            session.finish(Err(error));
        }
        Ok(())
    }));
}

/// Installs the callback receiver before browser launch. Hosts and transport
/// tests can use this without the link launcher.
#[doc(hidden)]
pub fn listen(session: Session) -> Result<(), DeviceError> {
    let redirect = session.request().redirect();
    if redirect.scheme() != "http" || redirect.host_str() != Some("127.0.0.1") {
        return Err(DeviceError::Unsupported);
    }
    let Some(port) = redirect.port() else {
        return Err(DeviceError::Unsupported);
    };
    let listener = match TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)) {
        Ok(listener) if listener.set_nonblocking(true).is_ok() => listener,
        _ => return Err(DeviceError::Unavailable),
    };
    let worker = session.clone();
    if thread::Builder::new()
        .name("incular-web-auth".into())
        .spawn(move || serve(listener, worker))
        .is_err()
    {
        return Err(DeviceError::Unavailable);
    }
    Ok(())
}

fn serve(listener: TcpListener, session: Session) {
    let deadline = Instant::now() + TIMEOUT;
    while !session.is_finished() && Instant::now() < deadline {
        match listener.accept() {
            Ok((mut stream, peer)) if peer.ip().is_loopback() => {
                let _ = handle(&mut stream, &session);
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20))
            }
            Err(_) => {
                session.finish(Err(DeviceError::Unavailable));
                return;
            }
        }
    }
    session.finish(Ok(Outcome::Cancelled));
}

fn handle(stream: &mut TcpStream, session: &Session) -> std::io::Result<()> {
    let timeout = Duration::from_millis(250);
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    let deadline = Instant::now() + timeout;
    let mut request = Vec::with_capacity(1024);
    let mut buffer = [0_u8; 1024];
    while request.len() < MAX_ADDRESS && !session.is_finished() && Instant::now() < deadline {
        let n = stream.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..n]);
        if request.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let accepted = if request.len() <= MAX_ADDRESS {
        callback(&request, session)
    } else {
        false
    };
    let (status, body) = if accepted {
        ("200 OK", "Authorization complete. You may close this tab.")
    } else {
        (
            "400 Bad Request",
            "This is not the requested authorization callback.",
        )
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn callback(request: &[u8], session: &Session) -> bool {
    let Ok(request) = std::str::from_utf8(request) else {
        return false;
    };
    let Some((headers, _)) = request.split_once("\r\n\r\n") else {
        return false;
    };
    let mut lines = headers.split("\r\n");
    let Some(line) = lines.next() else {
        return false;
    };
    let mut parts = line.split(' ');
    let (Some("GET"), Some(target), Some("HTTP/1.1" | "HTTP/1.0"), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let redirect = session.request().redirect();
    if !target.starts_with('/')
        || target.starts_with("//")
        || target.contains(['#', '\\'])
        || target.split('?').next() != Some(redirect.path())
    {
        return false;
    }
    let host = format!("127.0.0.1:{}", redirect.port().unwrap_or_default());
    let mut hosts = lines.filter_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case("host").then_some(value.trim())
    });
    if hosts.next() != Some(host.as_str()) || hosts.next().is_some() {
        return false;
    }
    session.redirect(&format!("http://{host}{target}"))
}
