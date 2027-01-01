//! One-shot desktop callback over IPv4 loopback only.
use super::{MAX_ADDRESS, Outcome, Session, TIMEOUT};
use crate::{
    device::{DeviceError, spawn},
    links,
};
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use url::Url;

// Cancellation returns to the caller immediately, while a bounded read may
// still be unwinding. Keep the listener lease until the socket really closes.
static LISTENER_ACTIVE: AtomicBool = AtomicBool::new(false);
struct ListenerLease;
impl ListenerLease {
    fn acquire() -> Result<Self, DeviceError> {
        LISTENER_ACTIVE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self)
            .map_err(|_| DeviceError::Busy)
    }
}
impl Drop for ListenerLease {
    fn drop(&mut self) {
        LISTENER_ACTIVE.store(false, Ordering::Release);
    }
}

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
    let lease = ListenerLease::acquire()?;
    let listener = bind_listener(port).map_err(|_| DeviceError::Unavailable)?;
    let worker = session.clone();
    if thread::Builder::new()
        .name("incular-web-auth".into())
        .spawn(move || serve(listener, worker, lease))
        .is_err()
    {
        return Err(DeviceError::Unavailable);
    }
    Ok(())
}

fn bind_listener(port: u16) -> std::io::Result<TcpListener> {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    // TIME_WAIT from an earlier completed callback must not block a retry
    // on the same registered Linux port. Never set SO_REUSEPORT.
    #[cfg(target_os = "linux")]
    socket.set_reuse_address(true)?;
    // Windows SO_REUSEADDR can permit another process to intercept callbacks.
    #[cfg(target_os = "windows")]
    exclusive_address(&socket)?;
    socket.bind(&SocketAddrV4::new(Ipv4Addr::LOCALHOST, port).into())?;
    socket.listen(16)?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

#[cfg(target_os = "windows")]
fn exclusive_address(socket: &Socket) -> std::io::Result<()> {
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::{
        SO_REUSEADDR, SOL_SOCKET, WSAGetLastError, setsockopt,
    };
    // winsock2.h defines SO_EXCLUSIVEADDRUSE as ~SO_REUSEADDR; the
    // workspace's windows-sys 0.52 bindings expose only SO_REUSEADDR.
    let exclusive_option = !SO_REUSEADDR;
    let enabled = 1_i32;
    // SAFETY: a live WinSock socket and correctly sized option value. Setting
    // exclusive use before bind prevents another listener taking the address.
    let status = unsafe {
        setsockopt(
            socket.as_raw_socket() as usize,
            SOL_SOCKET,
            exclusive_option,
            (&enabled as *const i32).cast(),
            std::mem::size_of::<i32>() as i32,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        // SAFETY: obtains the calling thread's last WinSock error.
        Err(std::io::Error::from_raw_os_error(unsafe {
            WSAGetLastError()
        }))
    }
}

fn serve(listener: TcpListener, session: Session, lease: ListenerLease) {
    let deadline = Instant::now() + TIMEOUT;
    while !session.is_finished() && Instant::now() < deadline {
        match listener.accept() {
            Ok((mut stream, peer)) if peer.ip().is_loopback() => {
                if let Ok(Some(callback)) = handle(&mut stream, &session) {
                    // Release the port before waking the app, which may start
                    // another transaction on this exact registered address.
                    drop(stream);
                    drop(listener);
                    drop(lease);
                    session.finish(Ok(Outcome::Redirect(callback)));
                    return;
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20))
            }
            Err(_) => {
                drop(listener);
                drop(lease);
                session.finish(Err(DeviceError::Unavailable));
                return;
            }
        }
    }
    drop(listener);
    drop(lease);
    session.finish(Ok(Outcome::Cancelled));
}

fn handle(stream: &mut TcpStream, session: &Session) -> std::io::Result<Option<Url>> {
    let timeout = Duration::from_millis(250);
    // Windows accept can inherit nonblocking mode from the listener; use
    // explicitly bounded blocking I/O for the accepted connection.
    stream.set_nonblocking(false)?;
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
        None
    };
    let (status, body) = if accepted.is_some() {
        (
            "200 OK",
            "Authorization callback received. You may close this tab.",
        )
    } else {
        (
            "400 Bad Request",
            "This is not the requested authorization callback.",
        )
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    Ok(accepted)
}

fn callback(request: &[u8], session: &Session) -> Option<Url> {
    if session.is_finished() {
        return None;
    }
    let request = std::str::from_utf8(request).ok()?;
    let (headers, _) = request.split_once("\r\n\r\n")?;
    let mut lines = headers.split("\r\n");
    let line = lines.next()?;
    let mut parts = line.split(' ');
    let (Some("GET"), Some(target), Some("HTTP/1.1" | "HTTP/1.0"), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let redirect = session.request().redirect();
    if !target.starts_with('/')
        || target.starts_with("//")
        || target.contains(['#', '\\'])
        || target.split('?').next() != Some(redirect.path())
    {
        return None;
    }
    let host = format!("127.0.0.1:{}", redirect.port().unwrap_or_default());
    let mut hosts = lines.filter_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case("host").then_some(value.trim())
    });
    if hosts.next() != Some(host.as_str()) || hosts.next().is_some() {
        return None;
    }
    session.request().accepts(&format!("http://{host}{target}"))
}
