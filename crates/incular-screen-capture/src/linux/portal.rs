//! The desktop's dialog for sharing the screen, over D-Bus.

use super::pipewire;
use crate::{CaptureOptions, ScreenCapture, output::Output};
use ashpd::{
    Error, PortalError,
    desktop::{
        ResponseError, Session,
        screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType},
    },
};
use futures_core::Stream;
use incular_platform::device::{DeviceError, spawn};
use std::{
    future::{Future as _, poll_fn},
    pin::pin,
    task::Poll,
};
use tokio::sync::oneshot;

/// What came of asking the desktop.
pub(super) enum Asked {
    /// The desktop has no such dialog.
    NoPortal,
    Answered(Result<Option<ScreenCapture>, DeviceError>),
}

type Portal = (Screencast, Session<Screencast>);

fn platform_error(error: &Error) -> DeviceError {
    DeviceError::Platform {
        code: 0,
        message: error.to_string(),
    }
}

/// Opens the dialog, and captures what the user chooses.
pub(super) async fn start(options: &CaptureOptions) -> Asked {
    let (portal, sources) = match prepare(options).await {
        Ok(Some(prepared)) => prepared,
        Ok(None) => return Asked::Answered(Err(DeviceError::Unsupported)),
        // Nobody has seen a dialog yet, so another way may do.
        Err(error) => {
            tracing::debug!("no screen cast portal: {error}");
            return Asked::NoPortal;
        }
    };
    let answer = capture(&portal, sources, options).await;
    let answer = match answer {
        Ok(Ok((output, stream))) => {
            return Asked::Answered(Ok(Some(watch(portal, output, stream))));
        }
        Ok(Err(error)) => Err(error),
        Err(
            Error::Response(ResponseError::Cancelled) | Error::Portal(PortalError::Cancelled(_)),
        ) => Ok(None),
        Err(error) => Err(platform_error(&error)),
    };
    // Or the desktop would say that the screen is shared. An error says that it
    // has ended already.
    let _ = portal.1.close().await;
    Asked::Answered(answer)
}

/// A session, and what to choose from in it. `None` if the desktop cannot leave
/// the pointer out.
async fn prepare(
    options: &CaptureOptions,
) -> Result<Option<(Portal, SelectSourcesOptions)>, Error> {
    let portal = Screencast::new().await?;
    // Fails if the desktop has no backend for it, and with the first version
    // there is only the pointer that is left out.
    let sources = portal.available_source_types().await?;
    let pointer = match portal.available_cursor_modes().await {
        Ok(modes) if !options.has_pointer && !modes.contains(CursorMode::Hidden) => {
            return Ok(None);
        }
        Ok(_) if !options.has_pointer => Some(CursorMode::Hidden),
        Ok(modes) => modes
            .contains(CursorMode::Embedded)
            .then_some(CursorMode::Embedded),
        Err(_) => None,
    };
    let session = portal.create_session(Default::default()).await?;
    let sources = sources & (SourceType::Monitor | SourceType::Window);
    let wanted = SelectSourcesOptions::default()
        .set_sources(sources)
        .set_multiple(false)
        .set_cursor_mode(pointer);
    Ok(Some(((portal, session), wanted)))
}

async fn capture(
    (portal, session): &Portal,
    sources: SelectSourcesOptions,
    options: &CaptureOptions,
) -> Result<Result<(Output, pipewire::Stream), DeviceError>, Error> {
    // Some desktops open their dialog here, others when the capture starts.
    portal.select_sources(session, sources).await?.response()?;
    let started = portal.start(session, None, Default::default()).await?;
    let streams = started.response()?;
    let Some(source) = streams.streams().first() else {
        return Ok(Err(DeviceError::Unavailable));
    };
    let remote = portal
        .open_pipe_wire_remote(session, Default::default())
        .await?;
    let output = Output::new();
    let stream =
        pipewire::Stream::start(remote, source.pipe_wire_node_id(), options, output.clone());
    Ok(stream.map(|stream| (output, stream)))
}

/// Ends the capture with the session, and the session with the capture.
fn watch((portal, session): Portal, output: Output, stream: pipewire::Stream) -> ScreenCapture {
    let (running, dropped) = oneshot::channel::<()>();
    let ended = output.clone();
    // The future only says when the work ended.
    drop(spawn(async move {
        {
            let mut closed = match session.receive_closed().await {
                Ok(closed) => Some(Box::pin(closed)),
                Err(error) => {
                    tracing::warn!("the end of the screen cast will not be seen: {error}");
                    None
                }
            };
            let mut dropped = pin!(dropped);
            poll_fn(|context| {
                if dropped.as_mut().poll(context).is_ready() {
                    return Poll::Ready(());
                }
                if let Some(closed) = &mut closed
                    && closed.as_mut().poll_next(context).is_ready()
                {
                    // The user stopped it, or the window is gone.
                    ended.close();
                    return Poll::Ready(());
                }
                Poll::Pending
            })
            .await;
        }
        // Does nothing if it was closed already.
        let _ = session.close().await;
        drop(portal);
        Ok(())
    }));
    ScreenCapture::new(output, (stream, running))
}
