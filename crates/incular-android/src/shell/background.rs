//! Background tasks through Android's job scheduler, and work that a foreground
//! service keeps the app going for. `BackgroundTasks.kt` and
//! `BackgroundWorkService.kt` talk to both.

use super::java::string_from_java;
use crate::native::{application_context, with_env};
use incular_core::time::UNIX_EPOCH;
use incular_platform::{
    CapabilitySupport, application_data_local_directory,
    background::{
        BackgroundHost, Capabilities, Clock, Conditions, FileStore, TaskLock, Waiting, Work,
        install_host, is_online, run_task, stop_task,
    },
    device::{DeviceError, DeviceFuture, spawn},
};
use jni::{
    Env, jni_sig, jni_str,
    objects::{JClass, JObject},
};
use jni_sys::{JNIEnv, jclass, jlong, jstring};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Work that has not ended, for the button of its notification.
static WORKS: Mutex<Vec<Work>> = Mutex::new(Vec::new());

fn works() -> MutexGuard<'static, Vec<Work>> {
    WORKS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn install() {
    let has_tasks = ask(
        jni_str!("dev.incular.BackgroundTasks"),
        jni_str!("isDeclared"),
    );
    let can_finish = ask(
        jni_str!("dev.incular.BackgroundWorkService"),
        jni_str!("isDeclared"),
    );
    // Without the service, tasks run while the app does.
    let clock = if has_tasks { Clock::System } else { Clock::App };
    install_host(
        Capabilities::new(CapabilitySupport::Supported)
            .closed(CapabilitySupport::from_supported(has_tasks))
            .finish(CapabilitySupport::from_supported(can_finish)),
        clock,
        Host {
            store: FileStore::new(application_data_local_directory("incular")),
            has_tasks,
            can_finish,
        },
    );
}

struct Host {
    store: FileStore,
    has_tasks: bool,
    can_finish: bool,
}

impl BackgroundHost for Host {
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
            charging: ask(
                jni_str!("dev.incular.BackgroundTasks"),
                jni_str!("isCharging"),
            ),
        }
    }

    fn arrange(&self, tasks: &[Waiting]) -> Result<(), DeviceError> {
        if !self.has_tasks {
            return Ok(());
        }
        let tasks: Vec<_> = tasks
            .iter()
            .map(|task| {
                let due = task.due.duration_since(UNIX_EPOCH).unwrap_or_default();
                serde_json::json!({
                    "name": task.schedule.name,
                    "due": i64::try_from(due.as_millis()).unwrap_or(i64::MAX),
                    "network": task.schedule.network,
                    "charging": task.schedule.charging,
                })
            })
            .collect();
        let tasks = serde_json::Value::from(tasks).to_string();
        with_env(|env| {
            let class = env.load_class(jni_str!("dev.incular.BackgroundTasks"))?;
            let context = application_context(env);
            let tasks = env.new_string(tasks)?;
            env.call_static_method(
                class,
                jni_str!("arrange"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
                &[(&context).into(), (&tasks).into()],
            )?
            .v()
        })
    }

    fn finish(&self, work: &Work) -> Result<(), DeviceError> {
        if !self.can_finish {
            // Nor does it on other systems that cannot keep the app going.
            eprintln!(
                "Incular: \"{}\" may not end once the user leaves: add `finish = true` under \
                 [background] in Incular.toml",
                work.title()
            );
            return Ok(());
        }
        with_env(|env| {
            let class = work_service(env)?;
            let context = application_context(env);
            let title = env.new_string(work.title())?;
            env.call_static_method(
                class,
                jni_str!("begin"),
                jni_sig!("(Landroid/content/Context;JLjava/lang/String;)V"),
                &[
                    (&context).into(),
                    work.id().cast_signed().into(),
                    (&title).into(),
                ],
            )?
            .v()
        })?;
        works().push(work.clone());
        work.watch(|work| {
            if work.ended().is_some() {
                works().retain(|other| other.id() != work.id());
            }
            // The work goes on if it cannot be shown.
            let _ = show(work);
        });
        Ok(())
    }
}

fn show(work: &Work) -> Result<(), DeviceError> {
    with_env(|env| {
        let class = work_service(env)?;
        let line = env.new_string(work.line())?;
        env.call_static_method(
            class,
            jni_str!("update"),
            jni_sig!("(JILjava/lang/String;Z)V"),
            &[
                work.id().cast_signed().into(),
                work.percent().map_or(-1, i32::from).into(),
                (&line).into(),
                work.ended().is_some().into(),
            ],
        )?
        .v()
    })
}

fn work_service<'local>(env: &mut Env<'local>) -> jni::errors::Result<JClass<'local>> {
    env.load_class(jni_str!("dev.incular.BackgroundWorkService"))
}

/// What the static method `question` of `class` says of the application.
fn ask(class: &jni::strings::JNIStr, question: &jni::strings::JNIStr) -> bool {
    with_env(|env| {
        let class = env.load_class(class)?;
        let context: JObject<'_> = application_context(env);
        env.call_static_method(
            class,
            question,
            jni_sig!("(Landroid/content/Context;)Z"),
            &[(&context).into()],
        )?
        .z()
    })
    .unwrap_or(false)
}

/// Android's job for a task has started.
pub(super) extern "system" fn native_run_task(env: *mut JNIEnv, _class: jclass, name: jstring) {
    // SAFETY: JNI passes this thread's environment and a valid String.
    let Some(name) = (unsafe { string_from_java(env, name) }) else {
        return;
    };
    let ended = run_task(name.as_str());
    drop(spawn(async move {
        // The scheduler has reported an error already.
        let _ = ended.await;
        with_env(|env| {
            let class = env.load_class(jni_str!("dev.incular.BackgroundTasks"))?;
            let context = application_context(env);
            let name = env.new_string(name)?;
            env.call_static_method(
                class,
                jni_str!("finished"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
                &[(&context).into(), (&name).into()],
            )?
            .v()
        })
    }));
}

pub(super) extern "system" fn native_stop_task(env: *mut JNIEnv, _class: jclass, name: jstring) {
    // SAFETY: JNI passes this thread's environment and a valid String.
    if let Some(name) = unsafe { string_from_java(env, name) } {
        stop_task(name);
    }
}

pub(super) extern "system" fn native_stop_work(_env: *mut JNIEnv, _class: jclass, id: jlong) {
    let work = works()
        .iter()
        .find(|work| work.id() == id.cast_unsigned())
        .cloned();
    // Outside the lock: the end of the work takes it.
    if let Some(work) = work {
        work.stop();
    }
}
