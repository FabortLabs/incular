//! The number on the app's icon, as Ubuntu's old launcher defined it. KDE and
//! Ubuntu's dock listen for its signal, and nothing tells whether one does.

use futures_util::lock::Mutex;
use incular_platform::{
    CapabilitySupport,
    badge::{Capabilities, install_host, install_unsupported},
    device::{DeviceError, spawn},
};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};
use zbus::{Connection, zvariant::Value};

/// `id` names the app's desktop entry, whose icon gets the number.
pub(super) fn install(id: Option<&str>) {
    let Some(id) = id else {
        return install_unsupported();
    };
    let launcher = Arc::new(Launcher {
        entry: format!("application://{id}.desktop"),
        number: AtomicU32::new(0),
        connection: Mutex::new(None),
    });
    install_host(
        Capabilities::new(CapabilitySupport::Unknown),
        move |number, reply| {
            launcher.number.store(number, Ordering::Relaxed);
            let launcher = launcher.clone();
            drop(spawn(async move {
                reply.send(
                    launcher
                        .show()
                        .await
                        .map_err(|error| DeviceError::Platform {
                            code: 0,
                            message: error.to_string(),
                        }),
                );
                Ok(())
            }));
        },
    );
}

struct Launcher {
    entry: String,
    /// The newest one, which every signal sends: two may change places.
    number: AtomicU32,
    /// Desktops take the number away when this closes.
    connection: Mutex<Option<Connection>>,
}

impl Launcher {
    async fn show(&self) -> zbus::Result<()> {
        let mut connection = self.connection.lock().await;
        let connection = match &mut *connection {
            Some(connection) => connection,
            none => none.insert(Connection::session().await?),
        };
        let number = self.number.load(Ordering::Relaxed);
        let properties = HashMap::from([
            ("count", Value::from(i64::from(number))),
            ("count-visible", Value::from(number > 0)),
        ]);
        connection
            .emit_signal(
                None::<&str>,
                "/dev/incular/launcherentry",
                "com.canonical.Unity.LauncherEntry",
                "Update",
                &(self.entry.as_str(), properties),
            )
            .await
    }
}
