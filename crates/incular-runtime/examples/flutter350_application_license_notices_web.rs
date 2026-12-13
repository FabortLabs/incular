//! A browser-only check of application startup and the plain NOTICES asset.

#[cfg(target_arch = "wasm32")]
mod browser {
    use std::{
        pin::Pin,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use futures_core::Stream;
    use incular_assets::{AssetBundle, AssetError, replace_root_asset_bundle};
    use incular_core::LicenseRegistry;
    use incular_runtime::Application;
    use incular_widgets::SizedBox;
    use wasm_bindgen::prelude::*;

    struct NoticeBundle {
        reads: Arc<AtomicUsize>,
        bytes: Arc<[u8]>,
    }

    impl AssetBundle for NoticeBundle {
        fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
            if key != "NOTICES" {
                return Err(AssetError::NotFound(key.into()));
            }
            self.reads.fetch_add(1, Ordering::SeqCst);
            Ok(self.bytes.clone())
        }

        fn load_string(&self, _: &str, _: bool) -> Result<Arc<str>, AssetError> {
            panic!("a web notice must load its raw UTF-8 bytes without using the text cache");
        }
    }

    #[wasm_bindgen]
    pub async fn run_notice_checks() -> Result<(), JsValue> {
        LicenseRegistry::reset();
        let reads = Arc::new(AtomicUsize::new(0));
        let source = [
            "L1Package1\nL1Package2\nL1Package3\n\nL1Paragraph1\n\nL1Paragraph2\n\nL1Paragraph3",
            "L2Package1\nL2Package2\nL2Package3\n\nL2Paragraph1\n\nL2Paragraph2\n\nL2Paragraph3",
        ]
        .join(&format!("\n{}\n", "-".repeat(80)));
        let previous = replace_root_asset_bundle(Some(Arc::new(NoticeBundle {
            reads: reads.clone(),
            bytes: source.into_bytes().into(),
        })));

        let outcome = async {
            let _first = Application::new(|_| SizedBox::new().into()).map_err(|e| e.to_string())?;
            let _second =
                Application::new(|_| SizedBox::new().into()).map_err(|e| e.to_string())?;
            if reads.load(Ordering::SeqCst) != 0 {
                return Err(String::from("application startup read NOTICES eagerly"));
            }
            let mut notices = LicenseRegistry::licenses();
            for n in 1..=2 {
                let entry = std::future::poll_fn(|cx| Pin::new(&mut notices).poll_next(cx))
                    .await
                    .ok_or_else(|| format!("missing notice {n}"))?;
                if entry.packages.as_ref() != [1, 2, 3].map(|p| format!("L{n}Package{p}"))
                    || entry.paragraphs().map(|p| p.text).collect::<Vec<_>>()
                        != [1, 2, 3].map(|p| format!("L{n}Paragraph{p}"))
                {
                    return Err(format!("notice {n} changed package or paragraph order"));
                }
            }
            if std::future::poll_fn(|cx| Pin::new(&mut notices).poll_next(cx))
                .await
                .is_some()
                || reads.load(Ordering::SeqCst) != 1
            {
                return Err(String::from(
                    "two applications registered the same notice twice",
                ));
            }
            Ok(())
        }
        .await;

        replace_root_asset_bundle(previous);
        LicenseRegistry::reset();
        outcome.map_err(|error| JsValue::from_str(&error))
    }
}

fn main() {}
