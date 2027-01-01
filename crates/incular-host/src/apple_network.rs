//! The network path of iOS and macOS, through the C functions of the Network
//! framework.

use block2::{DynBlock, RcBlock};
use dispatch2::DispatchQueue;
use incular_platform::{
    CapabilitySupport,
    network::{Capabilities, Kind, Status, install_host, report},
};
use objc2::runtime::AnyObject;
use std::ffi::c_int;

/// `nw_path_status_t`. Other values are for paths that are missing, or that
/// only a connection would bring up.
const SATISFIED: c_int = 1;

/// `nw_interface_type_t`, in the order to ask: a VPN has those below it too.
const KINDS: [(c_int, Kind); 3] = [(1, Kind::Wifi), (3, Kind::Wired), (2, Kind::Mobile)];

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_path_monitor_create() -> *mut AnyObject;
    fn nw_path_monitor_set_queue(monitor: *mut AnyObject, queue: &DispatchQueue);
    fn nw_path_monitor_set_update_handler(
        monitor: *mut AnyObject,
        handler: &DynBlock<dyn Fn(*mut AnyObject)>,
    );
    fn nw_path_monitor_start(monitor: *mut AnyObject);
    fn nw_path_get_status(path: *mut AnyObject) -> c_int;
    fn nw_path_uses_interface_type(path: *mut AnyObject, kind: c_int) -> bool;
    fn nw_path_is_expensive(path: *mut AnyObject) -> bool;
}

/// Installs what answers `incular_platform::network`.
pub fn install_network() {
    install_host(Capabilities::new(CapabilitySupport::Supported), || {
        let changed = RcBlock::new(|path: *mut AnyObject| report(status(path)));
        // SAFETY: a new monitor, set up before it starts. It copies the block
        // and keeps itself and the queue. It is never cancelled or released.
        unsafe {
            let monitor = nw_path_monitor_create();
            nw_path_monitor_set_queue(monitor, DispatchQueue::main());
            nw_path_monitor_set_update_handler(monitor, &changed);
            nw_path_monitor_start(monitor);
        }
        Ok(())
    });
}

fn status(path: *mut AnyObject) -> Status {
    // SAFETY: the monitor passes a live path, which these only read.
    unsafe {
        if nw_path_get_status(path) != SATISFIED {
            return Status::offline();
        }
        let kind = KINDS
            .into_iter()
            .find(|(number, _)| nw_path_uses_interface_type(path, *number));
        Status::online(kind.map(|(_, kind)| kind), Some(nw_path_is_expensive(path)))
    }
}
