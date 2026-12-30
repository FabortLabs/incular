//! `[background]` in `Incular.toml`: what the app does while the user is not in
//! it, which phones have to know beforehand.

use crate::plist;
use serde::Deserialize;

/// `[background]`.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Background {
    /// Tasks of `incular::background::schedule` start the app after it ended.
    pub tasks: bool,
    /// `incular::background::finish` keeps the app going after the user left.
    pub finish: bool,
}

impl Background {
    /// What is declared, by key.
    #[must_use]
    pub fn names(self) -> Vec<&'static str> {
        [("tasks", self.tasks), ("finish", self.finish)]
            .into_iter()
            .filter_map(|(name, declared)| declared.then_some(name))
            .collect()
    }

    /// The `<uses-permission>`s these need. The user is asked for none.
    pub(crate) fn android_permissions(self) -> impl Iterator<Item = String> {
        let tasks: &[_] = if self.tasks {
            // To keep the tasks when the device restarts, and to wait for a
            // network.
            &["RECEIVE_BOOT_COMPLETED", "ACCESS_NETWORK_STATE"]
        } else {
            &[]
        };
        let finish: &[_] = if self.finish {
            &[
                "FOREGROUND_SERVICE",
                "FOREGROUND_SERVICE_DATA_SYNC",
                // Or the work stands still while the screen is off.
                "WAKE_LOCK",
            ]
        } else {
            &[]
        };
        [tasks, finish]
            .concat()
            .into_iter()
            .map(|name| format!("android.permission.{name}"))
    }

    /// The manifest's `<service>`s.
    pub(crate) fn android_services(self) -> String {
        let mut xml = String::new();
        if self.tasks {
            xml.push_str(
                r#"        <service
            android:name="dev.incular.BackgroundTaskService"
            android:permission="android.permission.BIND_JOB_SERVICE"
            android:exported="false" />
"#,
            );
        }
        if self.finish {
            xml.push_str(
                r#"        <service
            android:name="dev.incular.BackgroundWorkService"
            android:foregroundServiceType="dataSync"
            android:exported="false" />
"#,
            );
        }
        xml
    }

    /// The `Info.plist` entries of iOS. An app that uses an identifier it does
    /// not list there is ended.
    pub(crate) fn ios_entries(self, bundle_id: &str) -> plist::Entries {
        let mut identifiers = Vec::new();
        let mut entries = plist::Entries::new();
        if self.tasks {
            identifiers.extend(["refresh", "process", "charge"]);
            entries.push(("UIBackgroundModes", plist::strings(["fetch", "processing"])));
        }
        if self.finish {
            identifiers.push("finish.*");
        }
        if !identifiers.is_empty() {
            let identifiers = identifiers
                .iter()
                .map(|identifier| format!("{bundle_id}.incular.{identifier}"));
            entries.push((
                "BGTaskSchedulerPermittedIdentifiers",
                plist::strings(identifiers),
            ));
        }
        entries
    }
}
