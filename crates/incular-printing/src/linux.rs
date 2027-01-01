//! The print window of the desktop, through its portal. It works the same in
//! and out of a sandbox, and finds the printers by itself.

use crate::{
    PrintCapabilities, PrintJob, PrintOutcome, PrintRequest,
    outcome::{platform, portal_error, portal_response},
};
use futures_util::StreamExt as _;
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, spawn, spawn_blocking},
};
use std::{
    collections::HashMap,
    fs::File,
    future::Future,
    io::{Seek as _, Write as _},
    os::fd::AsFd as _,
    sync::atomic::{AtomicU64, Ordering},
};
use zbus::{
    Connection,
    zvariant::{Fd, ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

pub(crate) const CAPABILITIES: PrintCapabilities = PrintCapabilities {
    print: Supported,
    reports_outcome: Supported,
};

/// An app without a window id for the portal. The desktop then opens the print
/// window by itself, not over the app's.
const NO_PARENT: &str = "";

type Options<'a> = HashMap<&'a str, Value<'a>>;

#[zbus::proxy(
    interface = "org.freedesktop.portal.Print",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop",
    gen_blocking = false
)]
trait Print {
    fn prepare_print(
        &self,
        parent_window: &str,
        title: &str,
        settings: Options<'_>,
        page_setup: Options<'_>,
        options: Options<'_>,
    ) -> zbus::Result<OwnedObjectPath>;

    fn print(
        &self,
        parent_window: &str,
        title: &str,
        file: Fd<'_>,
        options: Options<'_>,
    ) -> zbus::Result<OwnedObjectPath>;
}

#[zbus::proxy(
    interface = "org.freedesktop.portal.Request",
    default_service = "org.freedesktop.portal.Desktop",
    gen_blocking = false
)]
trait Request {
    #[zbus(signal)]
    fn response(&self, response: u32, results: HashMap<String, OwnedValue>) -> zbus::Result<()>;
}

pub(crate) fn answer(request: PrintRequest) {
    let PrintRequest::Print { job, reply } = request;
    // The future of `spawn` only says when the work ended.
    drop(spawn(async move {
        reply.send(print(job).await);
        Ok(())
    }));
}

async fn print(job: PrintJob) -> Result<PrintOutcome, DeviceError> {
    // There is no session bus, as in some containers.
    let connection = Connection::session()
        .await
        .map_err(|_| DeviceError::Unavailable)?;
    let portal = PrintProxy::new(&connection).await.map_err(bus_error)?;

    // The user chooses here, and the token brings the choice to `Print`.
    let handle = handle_token();
    let options = Options::from([
        ("handle_token", handle.as_str().into()),
        ("modal", true.into()),
    ]);
    let prepared = portal.prepare_print(
        NO_PARENT,
        job.name(),
        Options::new(),
        Options::new(),
        options,
    );
    let (outcome, results) = response(&portal, &handle, prepared).await?;
    if outcome != PrintOutcome::Sent {
        return Ok(outcome);
    }
    let token = results
        .get("token")
        .and_then(|token| u32::try_from(token).ok())
        .ok_or_else(|| platform(0, "the desktop's print window gave no token".into()))?;

    let file = spawn_blocking({
        let job = job.clone();
        move || write(job.pdf())
    })
    .await?;
    let handle = handle_token();
    let options = Options::from([
        ("handle_token", handle.as_str().into()),
        ("token", token.into()),
    ]);
    let sent = portal.print(NO_PARENT, job.name(), Fd::from(file.as_fd()), options);
    response(&portal, &handle, sent)
        .await
        .map(|(outcome, _)| outcome)
}

/// A file without a name, so that nothing is left behind. The portal reads on
/// from where this stopped, hence the rewind.
fn write(pdf: &[u8]) -> Result<File, DeviceError> {
    let write = || {
        let mut file = tempfile::tempfile()?;
        file.write_all(pdf)?;
        file.rewind()?;
        Ok(file)
    };
    write().map_err(|error: std::io::Error| {
        platform(
            error.raw_os_error().unwrap_or_default().into(),
            format!("the document could not be written for the printer: {error}"),
        )
    })
}

/// Names a request, once on each connection.
fn handle_token() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!("incular_print_{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Makes the `call` and waits for the user's answer to it, which comes as a
/// signal of the request named `handle`.
async fn response(
    portal: &PrintProxy<'_>,
    handle: &str,
    call: impl Future<Output = zbus::Result<OwnedObjectPath>>,
) -> Result<(PrintOutcome, HashMap<String, OwnedValue>), DeviceError> {
    let connection = portal.inner().connection();
    // Both listen before the call, since a quick answer comes before the
    // call's own.
    let request = RequestProxy::new(connection, request_path(connection, handle)?)
        .await
        .map_err(bus_error)?;
    let mut responses = request.receive_response().await.map_err(bus_error)?;
    let mut owners = portal
        .inner()
        .receive_owner_changed()
        .await
        .map_err(bus_error)?;
    call.await.map_err(bus_error)?;
    let response = loop {
        tokio::select! {
            biased;
            response = responses.next() => break response,
            // The portal may start for this call. When it ends, so does the
            // window.
            owner = owners.next() => if !matches!(owner, Some(Some(_))) {
                break None;
            },
        }
    };
    let response = response.ok_or(DeviceError::Unavailable)?;
    let response = response.args().map_err(bus_error)?;
    Ok((portal_response(response.response)?, response.results))
}

/// Where the portal puts the request, from the name of the connection.
fn request_path(connection: &Connection, handle: &str) -> Result<ObjectPath<'static>, DeviceError> {
    let sender = connection
        .unique_name()
        .ok_or(DeviceError::Unavailable)?
        .trim_start_matches(':')
        .replace('.', "_");
    ObjectPath::try_from(format!(
        "/org/freedesktop/portal/desktop/request/{sender}/{handle}"
    ))
    .map_err(|error| bus_error(error.into()))
}

fn bus_error(error: zbus::Error) -> DeviceError {
    match error {
        zbus::Error::MethodError(name, message, _) => {
            portal_error(name.as_str(), message.unwrap_or_default())
        }
        // The bus went away.
        zbus::Error::InputOutput(_) => DeviceError::Unavailable,
        error => platform(0, error.to_string()),
    }
}
