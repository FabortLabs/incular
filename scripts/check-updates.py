#!/usr/bin/env python3
"""Updates a packaged app for real on this system: it installs a new version,
goes back when the user wants to, and goes back by itself when a version fails.

The certificates and the warning of check-package.py hold here too: run this
only on a CI runner or a virtual machine. On Linux it changes nothing outside
its own directory.

    python scripts/check-updates.py
"""

from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import sys
import threading
import time

ROOT = Path(__file__).resolve().parent.parent
SPEC = importlib.util.spec_from_file_location("check_package", ROOT / "scripts/check-package.py")
packages = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(packages)

WORK = packages.WORK
WEB = WORK / "web"
# Where the app logs what it does and finds what to do next. Not in Windows'
# directory for temporary files: what a packaged app writes there, only it sees.
TALK = ROOT / "target/check-updates"
WAIT_SECONDS = 30

# Two threads: the window's, and one that does what this script writes.
APP = """
use incular::{prelude::*, updates};
use std::{fs, io::Write, path::Path, time::Duration};

const TALK: &str = r"@TALK@";

fn log(line: &str) {
    let version = updates::current_version().unwrap_or_default();
    let path = Path::new(TALK).join("log");
    let mut file = fs::File::options().create(true).append(true).open(path).unwrap();
    file.write_all(format!("{version} {line}\\n").as_bytes()).unwrap();
}

async fn install() -> Result<(), updates::UpdateError> {
    let update = updates::check().await?.expect("an update");
    update.install().await
}

async fn obey(command: &str) {
    match command {
        "install" => log(&format!("{:?}", install().await)),
        "back" => log(&format!("{:?}", updates::roll_back().await)),
        "restart" => updates::restart(),
        "quit" => incular::device::request_quit(),
        other => panic!("{other}"),
    }
}

fn main() {
    std::panic::set_hook(Box::new(|panic| log(&panic.to_string())));
    log(&format!("{:?}", updates::start()));
    let version = updates::current_version().unwrap_or_default();
    if Path::new(TALK).join(format!("crash-{version}")).exists() {
        std::process::abort();
    }
    if Path::new(TALK).join(format!("blind-{version}")).exists() {
        // No graphics driver, so no window.
        unsafe { std::env::set_var("VK_DRIVER_FILES", "/none") };
        unsafe { std::env::set_var("VK_ICD_FILENAMES", "/none") };
    }
    let app = Application::new(|_| SizedBox::shrink().into()).unwrap();
    app.tokio_handle().spawn(async {
        let order = Path::new(TALK).join("command");
        let mine = Path::new(TALK).join(format!("command-{}", std::process::id()));
        loop {
            // A rename put the whole command there, and only one copy can take
            // it with another.
            if fs::rename(&order, &mine).is_ok() {
                obey(&fs::read_to_string(&mine).unwrap()).await;
            }
            incular::runtime::sleep(Duration::from_millis(100)).await;
        }
    });
    incular::run(app).unwrap();
}
"""


if os.environ["CLAIM"] == "old":
    APP = APP.replace('        let order = Path::new(TALK).join("command");\n        let mine = Path::new(TALK).join(format!("command-{}", std::process::id()));\n        loop {\n            // A rename put the whole command there, and only one copy can take\n            // it with another.\n            if fs::rename(&order, &mine).is_ok() {\n                obey(&fs::read_to_string(&mine).unwrap()).await;\n            }\n', '        let path = Path::new(TALK).join("command");\n        loop {\n            if let Ok(command) = fs::read_to_string(&path) {\n                fs::remove_file(&path).unwrap();\n                obey(&command).await;\n            }\n')


def tell(command):
    """Has one running copy of the app do `command`, and waits until it starts."""
    print(f"> {command}", flush=True)
    draft, order = TALK / "command.new", TALK / "command"
    draft.write_text(command)
    draft.replace(order)
    deadline = time.monotonic() + WAIT_SECONDS
    while order.exists():
        if time.monotonic() > deadline:
            subprocess.run(["tasklist", "/FI", "IMAGENAME eq package_check.exe"], check=False)
            print(Log.lines()[-4:])
            raise SystemExit(f"no copy of the app took {command!r}")
        time.sleep(0.05)


class Log:
    seen = 0

    def expect(self, *lines):
        """Waits for the app to log `lines` next."""
        for line in lines:
            deadline = time.monotonic() + WAIT_SECONDS
            while len(found := self.lines()) <= self.seen:
                if time.monotonic() > deadline:
                    raise SystemExit(f"the app did not log {line!r}; so far: {found}")
                time.sleep(0.1)
            print(f"  {found[self.seen]}", flush=True)
            assert found[self.seen] == line, f"expected {line!r}"
            self.seen += 1

    def rest(self):
        """What the app logged since, once it is quiet."""
        time.sleep(8)
        new = self.lines()[self.seen :]
        self.seen += len(new)
        for line in new:
            print(f"  {line}", flush=True)
        return new

    @staticmethod
    def lines():
        log = TALK / "log"
        return log.read_text().splitlines() if log.exists() else []


def make_app(address):
    app = packages.make_app()
    settings = app / "Incular.toml"
    text = settings.read_text(encoding="utf-8")
    key = WORK / "update.key"
    key.unlink(missing_ok=True)
    printed = packages.cargo_incular("release", "keygen", "-o", key)
    [keys] = [line for line in printed.splitlines() if line.startswith("public-keys")]
    os.environ["INCULAR_UPDATE_KEY"] = str(key)
    lines = [
        f'url = "{address}/updates.json"' if line.startswith("url = ")
        else keys if line.startswith("public-keys")
        else line
        for line in text.splitlines()
    ]  # fmt: skip
    settings.write_text("\n".join(lines) + "\n", encoding="utf-8")
    (app / "src/main.rs").write_text(APP.replace("@TALK@", str(TALK)), encoding="utf-8")
    packages.run("cargo", "add", "incular", "--path", ROOT / "crates/incular",
                 "--features", "updater", cwd=app)  # fmt: skip
    return app


def release(app, version):
    """Packages `version` and offers it in the feed. Returns its files."""
    files = packages.package(app, version)
    feed = WEB / "updates.json"
    offered = [file for file in files if file.suffix != ".dmg"]
    for file in offered:
        shutil.copy(file, WEB)
    earlier = ["--feed", feed] if feed.exists() else []
    packages.cargo_incular("release", "sign", *offered, *earlier, "--notes", f"About {version}",
                           "-o", feed, "--app", app)  # fmt: skip
    return files


def install(files):
    """Installs the first version as a user would. Returns what starts it."""
    if sys.platform == "win32":
        packages.powershell(f"Add-AppxPackage '{files[0]}'")
        name = packages.ID.replace("_", "-")
        family = packages.powershell(f"(Get-AppxPackage {name}).PackageFamilyName")
        return ["explorer.exe", f"shell:AppsFolder\\{family}!App"]
    directory = WORK / "installed"
    shutil.rmtree(directory, ignore_errors=True)
    directory.mkdir()
    if sys.platform == "darwin":
        [archive] = [file for file in files if file.name.endswith(".app.tar.gz")]
        packages.run("tar", "-xzf", archive, "-C", directory)
        [bundle] = directory.glob("*.app")
        return ["open", "-n", bundle]
    file = directory / "Check.AppImage"
    shutil.copy(files[0], file)
    # Without FUSE, which containers and some runners lack.
    os.environ["APPIMAGE_EXTRACT_AND_RUN"] = "1"
    os.environ["XDG_DATA_HOME"] = str(WORK / "data")
    shutil.rmtree(WORK / "data", ignore_errors=True)
    return [file]


def launch(starter):
    print("+", *starter, flush=True)
    process = subprocess.Popen([str(part) for part in starter])
    threading.Thread(target=process.wait, daemon=True).start()


def check_copies(starter, log):
    """Windows installs 1.1.0 once no copy runs, and never closes one for it."""
    launch(starter)
    log.expect("1.0.0 Normally")
    # One restarts while the other stays: nothing is installed yet.
    tell("restart")
    log.expect("1.0.0 Normally")
    assert log.rest() == [], "a copy was closed"
    for _ in range(2):
        tell("quit")
        time.sleep(3)
    launch(starter)
    # The user sees nothing and clicks again while it is being installed.
    time.sleep(1.5)
    launch(starter)
    log.expect('1.1.0 Updated { from: "1.0.0" }')
    # The second click may have come after the installation.
    more = log.rest()
    assert all(line == "1.1.0 Normally" for line in more), more
    for _ in more:
        tell("quit")
        time.sleep(3)


def main():
    for directory in (WEB, TALK):
        shutil.rmtree(directory, ignore_errors=True)
        directory.mkdir(parents=True)
    handler = partial(SimpleHTTPRequestHandler, directory=WEB)
    server = ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()

    app = make_app(f"http://127.0.0.1:{server.server_port}")
    starter = install(release(app, "1.0.0"))
    release(app, "1.1.0")
    log = Log()

    launch(starter)
    log.expect("1.0.0 Normally")
    tell("quit")
    time.sleep(3)
    for i in range(40):
        print("pair", i, flush=True)
        launch(starter)
        launch(starter)
        log.expect("1.0.0 Normally", "1.0.0 Normally")
        time.sleep(1)
        tell("quit")
        time.sleep(1)
        tell("quit")
        time.sleep(1)
    launch(starter)
    log.expect("1.0.0 Normally")
    tell("install")
    log.expect("1.0.0 Ok(())")
    if sys.platform == "win32":
        check_copies(starter, log)
    else:
        tell("restart")
        log.expect('1.1.0 Updated { from: "1.0.0" }')
    # Short looks at the new version are no failures.
    for _ in range(3):
        tell("quit")
        time.sleep(3)
        launch(starter)
        log.expect("1.1.0 Normally")

    tell("back")
    log.expect("1.1.0 Ok(())")
    tell("restart")
    log.expect('1.0.0 RolledBack { from: "1.1.0" }')

    (TALK / "crash-1.2.0").touch()
    release(app, "1.2.0")
    tell("install")
    log.expect("1.0.0 Ok(())")
    tell("restart")
    log.expect('1.2.0 Updated { from: "1.0.0" }')
    # Once its process is gone, the user tries again, twice.
    time.sleep(5)
    launch(starter)
    log.expect("1.2.0 Normally")
    time.sleep(5)
    launch(starter)
    log.expect('1.0.0 RolledBack { from: "1.2.0" }')
    if sys.platform == "linux":
        # Ends as if all were well, but the user never sees a window.
        (TALK / "blind-1.3.0").touch()
        release(app, "1.3.0")
        tell("install")
        log.expect("1.0.0 Ok(())")
        tell("restart")
        log.expect('1.3.0 Updated { from: "1.0.0" }')
        time.sleep(5)
        launch(starter)
        log.expect("1.3.0 Normally")
        time.sleep(5)
        launch(starter)
        log.expect('1.0.0 RolledBack { from: "1.3.0" }')
    tell("quit")
    # An X server that ends first would make it fail.
    time.sleep(5)
    print("the app updated itself and went back")


if __name__ == "__main__":
    main()
