//! Runs an API's native code on the UI thread or in the background, from any
//! thread and without a context.

use super::{DeviceError, DeviceFuture, DeviceHost, DeviceReply};
use std::{
    fmt,
    future::Future,
    pin::Pin,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// What a shell runs on its UI thread.
pub type UiWork = Box<dyn FnOnce() + Send>;

static UI_THREAD: DeviceHost<UiWork> = DeviceHost::new();

/// Installs what runs work on the UI thread, for shells. `post` runs on the
/// thread of each caller and must keep the order.
///
/// Work may open a dialog or call back into the shell, so a native shell must
/// not run it inside `post`, nor while it borrows the application. A browser
/// has one thread and must run it inside `post`, because prompts open only
/// while the page handles the user's click.
pub fn install_ui_thread(post: impl Fn(UiWork) + Send + Sync + 'static) {
    UI_THREAD.install(post);
}

/// Runs `work` on the UI thread soon, or at once in a browser. Work from
/// before the application runs waits for it.
pub fn post_to_ui_thread(work: impl FnOnce() + Send + 'static) {
    UI_THREAD.send(Box::new(work));
}

/// Like [`post_to_ui_thread`], with an answer.
/// [`DeviceError::Stopped`] says that the work never ran, or panicked.
pub fn on_ui_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, DeviceError> + Send + 'static,
) -> DeviceFuture<T> {
    let (reply, answer) = DeviceFuture::channel();
    post_to_ui_thread(move || reply.send(work()));
    answer
}

static QUIT: DeviceHost<()> = DeviceHost::new();

/// Installs what [`request_quit`] does, for shells whose apps can quit.
pub fn install_quit(quit: impl Fn() + Send + Sync + 'static) {
    QUIT.install(move |()| quit());
}

/// Quits the application as the user would: what guards unsaved work is asked
/// first. Phones and browsers end apps themselves, so nothing happens there.
pub fn request_quit() {
    QUIT.send(());
}

type AtQuit = Vec<Box<dyn FnOnce() + Send>>;

static AT_QUIT: Mutex<AtQuit> = Mutex::new(Vec::new());

/// Runs `work` when the application ends as it should: the user quits it, or
/// closes its last window. A crash, a system that ends the process, and an
/// application that ends because it could not open a window skip it.
/// Phones and browsers never run it.
pub fn at_quit(work: impl FnOnce() + Send + 'static) {
    lock(&AT_QUIT).push(Box::new(work));
}

/// Runs what [`at_quit`] got, for shells, on their way out.
pub fn run_at_quit() {
    // The work may add more, which has no turn any more.
    for work in std::mem::take(&mut *lock(&AT_QUIT)) {
        work();
    }
}

/// Nothing panics under the lock.
fn lock(work: &Mutex<AtQuit>) -> MutexGuard<'_, AtQuit> {
    work.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a shell runs beside the UI thread.
pub enum BackgroundWork {
    /// To poll inside the application's Tokio runtime, or as a task of the
    /// page.
    Future(Pin<Box<dyn Future<Output = ()> + Send>>),
    /// To run on a thread that may wait.
    Blocking(Box<dyn FnOnce() + Send>),
    /// To answer once the time has passed.
    Sleep(Duration, DeviceReply<()>),
}

impl fmt::Debug for BackgroundWork {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Future(_) => "BackgroundWork::Future",
            Self::Blocking(_) => "BackgroundWork::Blocking",
            Self::Sleep(..) => "BackgroundWork::Sleep",
        })
    }
}

static BACKGROUND: DeviceHost<BackgroundWork> = DeviceHost::new();

/// Installs what runs background work, for the runtime.
pub fn install_background(run: impl Fn(BackgroundWork) + Send + Sync + 'static) {
    BACKGROUND.install(run);
}

/// Runs `work` in the background, on native systems inside the application's
/// Tokio runtime. It runs to its end, even if nobody waits for the answer.
/// [`DeviceError::Stopped`] says that the application ended first, or that
/// `work` panicked.
pub fn spawn<T: Send + 'static>(
    work: impl Future<Output = Result<T, DeviceError>> + Send + 'static,
) -> DeviceFuture<T> {
    let (reply, answer) = DeviceFuture::channel();
    BACKGROUND.send(BackgroundWork::Future(Box::pin(async move {
        reply.send(work.await);
    })));
    answer
}

/// Runs `work` on a thread that may wait, for calls such as reading a file.
/// Answers like [`spawn`]. A browser has no such thread: there it runs on the
/// page's, after the current code.
pub fn spawn_blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, DeviceError> + Send + 'static,
) -> DeviceFuture<T> {
    let (reply, answer) = DeviceFuture::channel();
    BACKGROUND.send(BackgroundWork::Blocking(Box::new(move || {
        reply.send(work());
    })));
    answer
}

/// Answers when `duration` has passed, on every system. Like [`spawn`], it
/// answers [`DeviceError::Stopped`] when the application ends first.
pub fn sleep(duration: Duration) -> DeviceFuture<()> {
    BACKGROUND.ask(|reply| BackgroundWork::Sleep(duration, reply))
}

/// [`Send`], except in a browser. A page has one thread, and what JavaScript
/// answers cannot leave it.
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSend: Send {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send> MaybeSend for T {}

/// [`Send`], except in a browser. A page has one thread, and what JavaScript
/// answers cannot leave it.
#[cfg(target_arch = "wasm32")]
pub trait MaybeSend {}
#[cfg(target_arch = "wasm32")]
impl<T> MaybeSend for T {}

/// A future of the app that [`spawn`] takes.
pub(crate) type SpawnedFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Boxes a future that need not be [`Send`] in a browser.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn boxed<T>(future: impl Future<Output = T> + MaybeSend + 'static) -> SpawnedFuture<T> {
    Box::pin(future)
}

/// Boxes a future that need not be [`Send`] in a browser.
#[cfg(target_arch = "wasm32")]
pub(crate) fn boxed<T: 'static>(
    future: impl Future<Output = T> + MaybeSend + 'static,
) -> SpawnedFuture<T> {
    #[cfg(target_feature = "atomics")]
    compile_error!("futures that are not `Send` would need to stay on their thread");

    struct OnPage<T>(Pin<Box<dyn Future<Output = T>>>);
    // SAFETY: without atomics, WebAssembly has no second thread to send to.
    unsafe impl<T> Send for OnPage<T> {}
    impl<T> Future for OnPage<T> {
        type Output = T;

        fn poll(
            mut self: Pin<&mut Self>,
            context: &mut std::task::Context<'_>,
        ) -> std::task::Poll<T> {
            self.0.as_mut().poll(context)
        }
    }
    Box::pin(OnPage(Box::pin(future)))
}
