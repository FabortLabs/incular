//! Answers `incular_platform::files` with Android's pickers and the documents
//! of other apps, through Kotlin's `Files`.

use crate::native::{ActivityResult, start_activity_for_result, with_env};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceReply, spawn, spawn_blocking},
    files::{
        FileFilter, FileHandle, FilesCapabilities, FilesRequest, FolderEntry, FolderHandle,
        FolderRequest, PickReply, Turn, answer_storage, install_host,
    },
};
use jni::{
    Env, jni_sig, jni_str,
    objects::{JClass, JObject, JString, JValue},
    signature::MethodSignature,
    strings::JNIStr,
};
use std::{
    fs::File,
    os::fd::{FromRawFd as _, OwnedFd},
    sync::Arc,
};

/// Between the values of a list, as in `Files.kt`.
const SEPARATOR: char = '\0';

/// The app's folder for what it can make again. The one for its data comes with
/// the start of the activity.
pub(super) fn set_cache_root() {
    let root = with_env(|env| {
        let context = application_context(env);
        let folder = env
            .call_method(
                &context,
                jni_str!("getCacheDir"),
                jni_sig!("()Ljava/io/File;"),
                &[],
            )?
            .l()?;
        let path = env
            .call_method(
                &folder,
                jni_str!("getAbsolutePath"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        string(env, path)
    });
    match root {
        Ok(Some(root)) => _ = incular_platform::set_application_cache_root(root.into()),
        _ => eprintln!("Incular: cannot read the app's cache directory"),
    }
}

/// Takes requests from any thread.
pub(super) fn install() {
    install_host(
        FilesCapabilities::all(CapabilitySupport::Supported),
        |request| match request {
            FilesRequest::Open { filter, reply } => pick_files(open_files(filter, &reply), reply),
            FilesRequest::PickPhotos { reply } => pick_files(open_photos(&reply), reply),
            FilesRequest::Save { file, reply } => save(file, reply),
            FilesRequest::PickFolder { reply } => {
                let picked = start_activity_for_result(|env, _| {
                    let signature = jni_sig!("()Landroid/content/Intent;");
                    call(env, jni_str!("folderIntent"), signature, &[])
                });
                answer(reply, async move {
                    let tree = picked_addresses(picked.await?).await?.pop();
                    let Some(tree) = tree else { return Ok(None) };
                    let folder = move || folder(tree).map(Some);
                    spawn_blocking(folder).await
                });
            }
            FilesRequest::Storage {
                storage,
                app_id,
                request,
            } => answer_storage(storage, &app_id, request),
        },
    );
}

fn answer<T: Send + 'static>(
    reply: DeviceReply<T>,
    work: impl Future<Output = Result<T, DeviceError>> + Send + 'static,
) {
    drop(spawn(async move {
        reply.send(work.await);
        Ok(())
    }));
}

fn open_files(filter: FileFilter, reply: &PickReply) -> DeviceFuture<ActivityResult> {
    let many = reply.takes_many();
    let list = |types: &[String]| types.join(&SEPARATOR.to_string());
    let (extensions, mime_types) = (list(filter.extensions()), list(filter.mime_types()));
    start_activity_for_result(move |env, _| {
        let extensions = env.new_string(extensions)?;
        let mime_types = env.new_string(mime_types)?;
        call(
            env,
            jni_str!("openIntent"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;Z)Landroid/content/Intent;"),
            &[
                JValue::Object(&extensions),
                JValue::Object(&mime_types),
                JValue::Bool(many),
            ],
        )
    })
}

fn open_photos(reply: &PickReply) -> DeviceFuture<ActivityResult> {
    let many = reply.takes_many();
    start_activity_for_result(move |env, _| {
        let signature = jni_sig!("(Z)Landroid/content/Intent;");
        call(
            env,
            jni_str!("photosIntent"),
            signature,
            &[JValue::Bool(many)],
        )
    })
}

fn pick_files(picked: DeviceFuture<ActivityResult>, reply: PickReply) {
    drop(spawn(async move {
        let files = async {
            let addresses = picked_addresses(picked.await?).await?;
            // Asks the apps that the files belong to.
            spawn_blocking(move || addresses.into_iter().map(document).collect()).await
        };
        reply.send(files.await);
        Ok(())
    }));
}

/// None if the user closed the picker.
async fn picked_addresses(result: ActivityResult) -> Result<Vec<String>, DeviceError> {
    let is_ok = result.is_ok();
    let Some(data) = result.data.filter(|_| is_ok) else {
        return Ok(Vec::new());
    };
    let addresses = with_env(|env| {
        let addresses = call(
            env,
            jni_str!("picked"),
            jni_sig!("(Landroid/content/Intent;)Ljava/lang/String;"),
            &[JValue::Object(data.as_obj())],
        )?;
        string(env, addresses)
    })?;
    Ok(values(&addresses.unwrap_or_default()))
}

/// The values of a list; none for an empty one.
fn values(list: &str) -> Vec<String> {
    if list.is_empty() {
        return Vec::new();
    }
    list.split(SEPARATOR).map(str::to_owned).collect()
}

fn save(file: FileHandle, reply: DeviceReply<Option<FileHandle>>) {
    let name = file.name().to_owned();
    let picked = start_activity_for_result(|env, _| {
        let name = env.new_string(name)?;
        call(
            env,
            jni_str!("saveIntent"),
            jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"),
            &[JValue::Object(&name)],
        )
    });
    answer(reply, async move {
        let Some(address) = picked_addresses(picked.await?).await?.pop() else {
            return Ok(None);
        };
        spawn_blocking(move || {
            file.copy_to(&mut open_document(&address, "wt")?)?;
            document(address).map(Some)
        })
        .await
    });
}

/// A file of another app.
fn document(address: String) -> Result<FileHandle, DeviceError> {
    let description = ask(
        jni_str!("describe"),
        jni_sig!("(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;"),
        &[&address],
    )?
    .unwrap_or_default();
    let (name, size) = description
        .split_once(SEPARATOR)
        .unwrap_or((&description, ""));
    Ok(FileHandle::from_opener(
        name,
        size.parse().ok(),
        move || open_document(&address, "r"),
    ))
}

fn open_document(address: &str, mode: &str) -> Result<File, DeviceError> {
    let descriptor = with_env(|env| {
        let arguments = Arguments::new(env, &[address, mode])?;
        let class = files_class(env)?;
        env.call_static_method(
            class,
            jni_str!("openDescriptor"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)I"),
            &arguments.values(),
        )?
        .i()
    })?;
    // SAFETY: Kotlin detached the open descriptor for its caller to close.
    Ok(unsafe { OwnedFd::from_raw_fd(descriptor) }.into())
}

fn folder(tree: String) -> Result<FolderHandle, DeviceError> {
    let name = ask(
        jni_str!("treeName"),
        jni_sig!("(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;"),
        &[&tree],
    )?;
    let tree = Arc::<str>::from(tree);
    Ok(FolderHandle::new(
        name.unwrap_or_default(),
        move |request| {
            answer_in_tree(tree.clone(), request);
        },
    ))
}

fn answer_in_tree(tree: Arc<str>, request: FolderRequest) {
    match request {
        FolderRequest::Open { path, reply } => in_turn(tree, path, reply, |tree, path| {
            find(tree, path)?.map(document).transpose()
        }),
        FolderRequest::Read { path, reply } => in_turn(tree, path, reply, |tree, path| {
            let Some(address) = find(tree, path)? else {
                return Ok(None);
            };
            let file = FileHandle::from_opener(path, None, move || open_document(&address, "r"));
            let mut bytes = Vec::new();
            file.copy_to(&mut bytes)?;
            Ok(Some(bytes))
        }),
        // Android cannot put one document in the place of another, so this one
        // write is not safe from a crash.
        FolderRequest::Write { path, file, reply } => {
            in_turn(tree, path, reply, move |tree, path| {
                let address = ask(
                jni_str!("createInTree"),
                jni_sig!(
                    "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"
                ),
                &[tree, path],
            )?
            .ok_or(DeviceError::Unavailable)?;
                file.copy_to(&mut open_document(&address, "wt")?)
            })
        }
        FolderRequest::List { path, reply } => in_turn(tree, path, reply, |tree, path| {
            let list = ask(
                jni_str!("listTree"),
                jni_sig!(
                    "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"
                ),
                &[tree, path],
            )?;
            let values = values(&list.unwrap_or_default());
            let mut entries: Vec<_> = values
                .as_chunks()
                .0
                .iter()
                .map(|[name, kind, size]| match &**kind {
                    "d" => FolderEntry::folder(name),
                    _ => FolderEntry::file(name, size.parse().ok()),
                })
                .collect();
            entries.sort();
            Ok(entries)
        }),
        FolderRequest::Remove { path, reply } => in_turn(tree, path, reply, |tree, path| {
            with_env(|env| {
                let arguments = Arguments::new(env, &[tree, path])?;
                let class = files_class(env)?;
                env.call_static_method(
                    class,
                    jni_str!("removeFromTree"),
                    jni_sig!("(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V"),
                    &arguments.values(),
                )?
                .v()
            })
        }),
    }
}

/// Runs `work` on a thread that may wait, after the earlier work for `path`.
fn in_turn<T: Send + 'static>(
    tree: Arc<str>,
    path: String,
    reply: DeviceReply<T>,
    work: impl FnOnce(&str, &str) -> Result<T, DeviceError> + Send + 'static,
) {
    let mut turn = Turn::take(format!("{tree}\n{path}"));
    answer(reply, async move {
        turn.ready().await;
        let result = spawn_blocking(move || work(&tree, &path)).await;
        drop(turn);
        result
    });
}

fn find(tree: &str, path: &str) -> Result<Option<String>, DeviceError> {
    ask(
        jni_str!("findInTree"),
        jni_sig!(
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"
        ),
        &[tree, path],
    )
}

/// Calls a method of `Files` that takes the context and strings, and returns a
/// string or null.
fn ask(
    method: &JNIStr,
    signature: MethodSignature<'_, '_>,
    strings: &[&str],
) -> Result<Option<String>, DeviceError> {
    with_env(|env| {
        let arguments = Arguments::new(env, strings)?;
        let answer = call(env, method, signature, &arguments.values())?;
        string(env, answer)
    })
}

/// The application context and strings.
struct Arguments<'local> {
    context: JObject<'local>,
    strings: Vec<JString<'local>>,
}

impl<'local> Arguments<'local> {
    fn new(env: &mut Env<'local>, strings: &[&str]) -> jni::errors::Result<Self> {
        Ok(Self {
            context: application_context(env),
            strings: strings
                .iter()
                .map(|string| env.new_string(string))
                .collect::<Result<_, _>>()?,
        })
    }

    fn values(&self) -> Vec<JValue<'_>> {
        let context = JValue::Object(&self.context);
        let strings = self.strings.iter().map(|string| JValue::Object(string));
        std::iter::once(context).chain(strings).collect()
    }
}

fn application_context<'local>(env: &Env<'local>) -> JObject<'local> {
    let context = ndk_context::android_context().context();
    // SAFETY: the shell published a global reference there, which it never
    // deletes. `JObject` does not either.
    unsafe { JObject::from_raw(env, context.cast()) }
}

fn files_class<'local>(env: &mut Env<'local>) -> jni::errors::Result<JClass<'local>> {
    env.load_class(jni_str!("dev.incular.Files"))
}

/// Calls a method of `Files` that returns an object.
fn call<'local>(
    env: &mut Env<'local>,
    method: &JNIStr,
    signature: MethodSignature<'_, '_>,
    arguments: &[JValue<'_>],
) -> jni::errors::Result<JObject<'local>> {
    let class = files_class(env)?;
    env.call_static_method(class, method, signature, arguments)?
        .l()
}

/// `None` for null.
fn string(env: &Env<'_>, object: JObject<'_>) -> jni::errors::Result<Option<String>> {
    if object.is_null() {
        return Ok(None);
    }
    env.cast_local::<JString>(object)?
        .try_to_string(env)
        .map(Some)
}
