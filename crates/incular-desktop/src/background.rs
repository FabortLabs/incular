//! Background work on desktops, which start no app for a task: the scheduler
//! runs tasks while the application is open.

use incular_platform::{
    CapabilitySupport, application_data_local_directory,
    background::{
        self, BackgroundHost, Capabilities, Clock, Conditions, FileStore, TaskLock, is_online,
    },
    device::DeviceFuture,
};

/// Installs the host. Tasks are kept in the data directory of the app `id`, or
/// until the application ends without one. `is_charging` says whether the
/// computer runs on mains power, on systems that tell.
pub fn install(id: Option<&str>, is_charging: Option<fn() -> bool>) {
    let supported = CapabilitySupport::Supported;
    background::install_host(
        Capabilities::new(supported)
            .closed(CapabilitySupport::Unsupported)
            .charging(CapabilitySupport::from_supported(is_charging.is_some())),
        Clock::App,
        Desktop {
            store: FileStore::new(id.and_then(application_data_local_directory)),
            is_charging,
        },
    );
}

struct Desktop {
    store: FileStore,
    is_charging: Option<fn() -> bool>,
}

impl BackgroundHost for Desktop {
    fn load(&self) -> DeviceFuture<Vec<String>> {
        self.store.load()
    }

    fn save(&self, name: &str, record: Option<String>) -> DeviceFuture<()> {
        self.store.save(name, record)
    }

    fn lock(&self, name: &str) -> DeviceFuture<Option<TaskLock>> {
        self.store.lock(name)
    }

    fn conditions(&self) -> Conditions {
        Conditions {
            network: is_online(),
            charging: self.is_charging.is_some_and(|is_charging| is_charging()),
        }
    }
}
