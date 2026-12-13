//! Flutter 3.50.0 services binding loads the configured root notices lazily.

use std::{
    io::Write,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use flate2::{Compression, write::GzEncoder};
use futures_core::Stream;
use incular_assets::{AssetBundle, AssetError, replace_root_asset_bundle};
use incular_core::{LicenseEntry, LicenseRegistry};
use incular_runtime::Application;
use incular_widgets::SizedBox;

struct Bundle {
    notices: Option<Arc<[u8]>>,
    requests: Arc<AtomicUsize>,
}

impl AssetBundle for Bundle {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        assert_eq!(key, "NOTICES.Z");
        self.requests.fetch_add(1, Ordering::SeqCst);
        self.notices
            .clone()
            .ok_or_else(|| AssetError::NotFound(key.into()))
    }
}

struct Restore(Option<Arc<dyn AssetBundle>>);

impl Drop for Restore {
    fn drop(&mut self) {
        replace_root_asset_bundle(self.0.take());
        LicenseRegistry::reset();
    }
}

fn stream() -> Vec<LicenseEntry> {
    let mut notices = LicenseRegistry::licenses();
    pollster::block_on(async move {
        let mut all = Vec::new();
        while let Some(entry) =
            std::future::poll_fn(|cx| Pin::new(&mut notices).poll_next(cx)).await
        {
            all.push(entry);
        }
        all
    })
}

#[test]
fn startup_registers_one_lazy_collector_that_resolves_the_live_root() {
    LicenseRegistry::reset();
    let old_requests = Arc::new(AtomicUsize::new(0));
    let _restore = Restore(replace_root_asset_bundle(Some(Arc::new(Bundle {
        notices: None,
        requests: old_requests.clone(),
    }))));
    let _first = Application::new(|_| SizedBox::new().into()).unwrap();
    let _second = Application::new(|_| SizedBox::new().into()).unwrap();
    let current_requests = Arc::new(AtomicUsize::new(0));
    let document = [
        "L1Package1\nL1Package2\nL1Package3\n\nL1Paragraph1\n\nL1Paragraph2\n\nL1Paragraph3",
        "L2Package1\nL2Package2\nL2Package3\n\nL2Paragraph1\n\nL2Paragraph2\n\nL2Paragraph3",
    ]
    .join(&format!("\n{}\n", "-".repeat(80)));
    let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
    gzip.write_all(document.as_bytes()).unwrap();
    replace_root_asset_bundle(Some(Arc::new(Bundle {
        notices: Some(gzip.finish().unwrap().into()),
        requests: current_requests.clone(),
    })));
    assert_eq!(old_requests.load(Ordering::SeqCst), 0);
    assert_eq!(current_requests.load(Ordering::SeqCst), 0);
    let entries = stream();
    assert_eq!(entries.len(), 2);
    for (index, entry) in entries.iter().enumerate() {
        let n = index + 1;
        assert_eq!(
            entry.packages.as_ref(),
            [1, 2, 3].map(|suffix| format!("L{n}Package{suffix}")),
        );
        assert_eq!(
            entry.paragraphs().map(|p| p.text).collect::<Vec<_>>(),
            [1, 2, 3].map(|suffix| format!("L{n}Paragraph{suffix}")),
        );
    }
    assert_eq!(old_requests.load(Ordering::SeqCst), 0);
    assert_eq!(current_requests.load(Ordering::SeqCst), 1);
}

#[test]
fn a_missing_packaged_notice_does_not_hide_explicit_license_collectors() {
    LicenseRegistry::reset();
    let requests = Arc::new(AtomicUsize::new(0));
    let _restore = Restore(replace_root_asset_bundle(Some(Arc::new(Bundle {
        notices: None,
        requests: requests.clone(),
    }))));
    let _app = Application::new(|_| SizedBox::new().into()).unwrap();
    LicenseRegistry::add_sync(|| [LicenseEntry::with_line_breaks(["app"], "One notice")]);
    let entries = stream();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].packages.as_ref(), ["app"]);
    assert_eq!(requests.load(Ordering::SeqCst), 1);
}

#[test]
fn a_malformed_notice_reports_once_on_the_application_and_keeps_collecting() {
    use incular_core::FlutterError;
    use std::{cell::RefCell, rc::Rc};

    LicenseRegistry::reset();
    let requests = Arc::new(AtomicUsize::new(0));
    let _restore = Restore(replace_root_asset_bundle(Some(Arc::new(Bundle {
        notices: Some(Arc::from(&b"not a gzip file"[..])),
        requests: requests.clone(),
    }))));
    let _app = Application::new(|_| SizedBox::new().into()).unwrap();
    LicenseRegistry::add_sync(|| [LicenseEntry::with_line_breaks(["app"], "One notice")]);
    let reports = Rc::new(RefCell::new(Vec::new()));
    let all = FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                let report = details.to_diagnostics_node();
                let properties = report.properties();
                reports
                    .borrow_mut()
                    .push((properties[0].to_string(), properties[1].to_string()));
            }
        },
        stream,
    );
    assert_eq!(all.len(), 1);
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    let reports = reports.borrow();
    assert_eq!(reports.len(), 1);
    assert!(
        reports[0]
            .0
            .contains("while loading bundled license notices")
    );
    assert!(reports[0].1.contains("NOTICES.Z"));
}
