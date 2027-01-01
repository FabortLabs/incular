//! Shortcuts as tasks in the jump list of the app's taskbar button. Each starts
//! the app with its link as the argument, as Windows does for links.

use crate::{application_shell::ComUninitializeGuard, store_review::has_package};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, spawn_blocking},
    icon_shortcuts::{Capabilities, Item, install_host},
    links::DeclaredLinks,
};
use std::{
    ffi::OsString,
    sync::{Arc, Mutex, PoisonError},
};
use windows::{
    UI::StartScreen::{JumpList, JumpListItem},
    Win32::{
        Storage::EnhancedStorage::PKEY_Title,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            StructuredStorage::PROPVARIANT,
        },
        UI::Shell::{
            Common::{IObjectArray, IObjectCollection},
            DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
            PropertiesSystem::IPropertyStore,
            ShellLink,
        },
    },
    core::{HSTRING, Interface as _, PCWSTR},
};

pub(super) fn install(links: Option<&DeclaredLinks>, declared: &[Item]) {
    let shared = Arc::new(Shared {
        links: links.cloned(),
        declared: declared.to_vec(),
        writing: Mutex::new(()),
    });
    if !declared.is_empty() {
        let shared = shared.clone();
        drop(spawn_blocking(move || {
            if let Err(error) = shared.show(Vec::new()) {
                incular_core::console_error!("Incular: cannot show the app's shortcuts: {error}");
            }
            Ok(())
        }));
    }
    install_host(
        Capabilities::new(CapabilitySupport::Supported),
        move |items, reply| {
            let shared = shared.clone();
            drop(spawn_blocking(move || {
                reply.send(shared.show(items));
                Ok(())
            }));
        },
    );
}

struct Shared {
    links: Option<DeclaredLinks>,
    declared: Vec<Item>,
    writing: Mutex<()>,
}

impl Shared {
    fn show(&self, items: Vec<Item>) -> Result<(), DeviceError> {
        let items: Vec<_> = self.declared.iter().cloned().chain(items).collect();
        for item in &items {
            self.check(item)?;
        }
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let shown = if has_package() {
            write_for_package(&items)
        } else {
            write(&items)
        };
        shown.map_err(|error| DeviceError::Platform {
            code: i64::from(error.code().0),
            message: error.message(),
        })
    }

    /// The app would ignore an argument that is none of its links.
    fn check(&self, item: &Item) -> Result<(), DeviceError> {
        let argument = OsString::from(item.link.as_str());
        let links = self.links.as_ref();
        if links.is_some_and(|links| links.launch_link(&[argument]).is_some()) {
            return Ok(());
        }
        Err(DeviceError::Platform {
            code: 0,
            message: format!(
                "the app does not get {}: add {:?} to schemes under [links] in Incular.toml",
                item.link,
                item.link.scheme()
            ),
        })
    }
}

/// The link without quotes of its own, which would end those around it.
fn argument(item: &Item) -> String {
    item.link.as_str().replace('"', "%22")
}

fn write_for_package(items: &[Item]) -> windows::core::Result<()> {
    let list = JumpList::LoadCurrentAsync()?.join()?;
    let shown = list.Items()?;
    shown.Clear()?;
    for item in items {
        shown.Append(&JumpListItem::CreateWithArguments(
            &HSTRING::from(argument(item)),
            &HSTRING::from(&item.title),
        )?)?;
    }
    list.SaveAsync()?.join()
}

/// On a thread that is for this alone.
fn write(items: &[Item]) -> windows::core::Result<()> {
    let program = std::env::current_exe().map_err(|error| {
        windows::core::Error::new(windows::core::HRESULT(-1), error.to_string())
    })?;
    let program = HSTRING::from(program.as_path());
    // SAFETY: COM is ready for this thread while `_com` lives, which outlives
    // every object made here, and the strings outlive the calls they go to.
    unsafe {
        let _com = CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .is_ok()
            .then_some(ComUninitializeGuard);
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        if items.is_empty() {
            return list.DeleteList(PCWSTR::null());
        }
        // It returns what the user took out. Tasks can't be.
        let _: IObjectArray = list.BeginList(&mut 0)?;
        let tasks: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for item in items {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&program)?;
            link.SetArguments(&HSTRING::from(format!("\"{}\"", argument(item))))?;
            link.SetIconLocation(&program, 0)?;
            let properties: IPropertyStore = link.cast()?;
            properties.SetValue(&PKEY_Title, &PROPVARIANT::from(item.title.as_str()))?;
            properties.Commit()?;
            tasks.AddObject(&link)?;
        }
        list.AddUserTasks(&tasks.cast::<IObjectArray>()?)?;
        list.CommitList()
    }
}
