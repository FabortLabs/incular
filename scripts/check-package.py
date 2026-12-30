#!/usr/bin/env python3
"""Packages a new app on this system, installs it and starts it.

Certificates are made for the run and trusted on this computer, so run this
only on a CI runner or a virtual machine. On Linux it changes nothing but the
user's Flatpaks.

    python scripts/check-package.py
"""

import base64
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
# Outside the repository, whose workspace the new app is not part of.
WORK = Path(tempfile.gettempdir()) / "incular-check-package"
NAME = "package_check"
ID = "dev.incular.package_check"
PUBLISHER = "CN=Incular Package Check"
PASSWORD = "throwaway"
# A file of the app, and where packages have it.
FILE = "assets/check.txt"
PACKAGED_FILE = f"incular_assets/{FILE}"
# How long an app that fails to start may take to do so.
SETTLE_SECONDS = 15


def run(*command, **options):
    print("+", *command, flush=True)
    return subprocess.run([str(part) for part in command], check=True, **options)


def output(*command, **options):
    return run(*command, stdout=subprocess.PIPE, text=True, **options).stdout.strip()


def cargo_incular(*arguments):
    # One target directory, so that the app shares the workspace's builds.
    environment = os.environ | {"CARGO_TARGET_DIR": str(ROOT / "target")}
    return output(
        "cargo", "run", "--quiet", "--locked", "-p", "incular-cli", "--", *arguments,
        cwd=ROOT, env=environment,
    )  # fmt: skip


def make_app():
    """A new app, with settings that sign it for this system."""
    app = WORK / NAME
    if app.exists():
        shutil.rmtree(app)
    WORK.mkdir(parents=True, exist_ok=True)
    cargo_incular("new", app, "--id", ID, "--incular-path", ROOT)
    settings = [
        "[links]",
        'schemes = ["incular-package-check"]',
        "[updates]",
        'url = "https://example.com/updates.json"',
        f'public-keys = ["{base64.b64encode(bytes(32)).decode()}"]',
    ]
    (app / FILE).parent.mkdir(exist_ok=True)
    (app / FILE).write_text("ships with the app", encoding="utf-8")
    if sys.platform == "win32":
        settings += [
            "[package.windows]",
            f'publisher = "{PUBLISHER}"',
            f"signing = {{ certificate = '{windows_certificate()}' }}",
        ]
    elif sys.platform == "darwin":
        settings += ["[package.macos]", f'identity = "{macos_certificate()}"']
    with (app / "Incular.toml").open("a", encoding="utf-8") as file:
        file.write("\n" + "\n".join(settings) + "\n")
    return app


def package(app, version, *formats):
    """Packages `app` as `version` and returns the files made."""
    manifest = app / "Cargo.toml"
    lines = manifest.read_text(encoding="utf-8").splitlines(keepends=True)
    index = next(i for i, line in enumerate(lines) if line.startswith("version = "))
    lines[index] = f'version = "{version}"\n'
    manifest.write_text("".join(lines), encoding="utf-8")
    made = cargo_incular("package", *formats, "--app", app)
    files = [Path(line) for line in made.splitlines()]
    for file in files:
        assert file.is_file(), f"{file} was not made"
        assert version in file.name, file
    return files


def stays_up(command):
    """Starts an app, and fails unless it is still there after a while."""
    print("+", *command, flush=True)
    # An AppImage starts the app as another process, which ends with its group.
    app = subprocess.Popen([str(part) for part in command], start_new_session=True)
    try:
        code = app.wait(SETTLE_SECONDS)
    except subprocess.TimeoutExpired:
        print("the app started")
        os.killpg(app.pid, signal.SIGTERM)
        app.wait()
        return
    raise SystemExit(f"the app ended with {code}")


# Windows


def powershell(script):
    # Windows PowerShell: the newer one lacks parts of the Appx module. Its own
    # modules load only without the path that the newer one, which starts the
    # CI's steps, leaves behind.
    environment = {k: v for k, v in os.environ.items() if k.upper() != "PSMODULEPATH"}
    script = f"$ErrorActionPreference = 'Stop'; {script}"
    return output("powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                  "-Command", script, env=environment)  # fmt: skip


def windows_certificate():
    file = WORK / "certificate.pfx"
    os.environ["INCULAR_WINDOWS_CERTIFICATE_PASSWORD"] = PASSWORD
    powershell(
        f"""
        $certificate = New-SelfSignedCertificate -Type Custom -Subject '{PUBLISHER}' `
            -KeyUsage DigitalSignature -CertStoreLocation Cert:\\CurrentUser\\My `
            -TextExtension '2.5.29.37={{text}}1.3.6.1.5.5.7.3.3', '2.5.29.19={{text}}'
        $password = ConvertTo-SecureString '{PASSWORD}' -AsPlainText -Force
        Export-PfxCertificate $certificate -FilePath '{file}' -Password $password | Out-Null
        Import-PfxCertificate '{file}' -Password $password `
            -CertStoreLocation Cert:\\LocalMachine\\TrustedPeople | Out-Null
        """
    )
    return file


def check_msix(file):
    package_name = ID.replace("_", "-")
    powershell(f"Add-AppxPackage '{file}'")
    installed = powershell(
        f"$package = Get-AppxPackage {package_name}; $package.PackageFamilyName"
    )
    assert installed, "the package is not installed"
    # As the Start menu does it.
    powershell(f"Start-Process 'shell:AppsFolder\\{installed}!App'")
    time.sleep(SETTLE_SECONDS)
    path = powershell(f"(Get-Process {NAME}).Path")
    assert "WindowsApps" in path, f"{path} is not the installed app"
    file = Path(path).with_name("incular_assets") / FILE
    assert powershell(f"Test-Path '{file}'") == "True", f"{file} is missing"
    powershell(f"Stop-Process -Name {NAME}")
    # A link starts the app, which finds it among its arguments.
    link = "incular-package-check://today"
    powershell(f"Start-Process '{link}'")
    time.sleep(SETTLE_SECONDS)
    started = powershell(
        f"(Get-CimInstance Win32_Process -Filter \"Name='{NAME}.exe'\").CommandLine"
    )
    assert link in started, f"the app was started as {started}"
    powershell(f"Stop-Process -Name {NAME}")
    powershell(f"Get-AppxPackage {package_name} | Remove-AppxPackage")


# macOS


def macos_certificate():
    """A code signing certificate in a keychain of its own."""
    name = "Incular Package Check"
    key, certificate, bundle = (WORK / f"certificate.{end}" for end in ("key", "crt", "p12"))
    # The system's own openssl writes a .p12 that the keychain can read.
    openssl = "/usr/bin/openssl"
    config = WORK / "certificate.cnf"
    config.write_text(
        "[req]\ndistinguished_name = name\nx509_extensions = use\nprompt = no\n"
        f"[name]\nCN = {name}\n[use]\nbasicConstraints = critical,CA:false\n"
        "keyUsage = critical,digitalSignature\nextendedKeyUsage = critical,codeSigning\n"
    )
    run(openssl, "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", 2, "-config", config,
        "-keyout", key, "-out", certificate)  # fmt: skip
    run(openssl, "pkcs12", "-export", "-inkey", key, "-in", certificate, "-out", bundle,
        "-passout", f"pass:{PASSWORD}")  # fmt: skip
    keychain = WORK / "check.keychain-db"
    if keychain.exists():
        run("security", "delete-keychain", keychain)
    run("security", "create-keychain", "-p", PASSWORD, keychain)
    run("security", "unlock-keychain", "-p", PASSWORD, keychain)
    run("security", "import", bundle, "-k", keychain, "-P", PASSWORD, "-T", "/usr/bin/codesign")
    run("security", "set-key-partition-list", "-S", "apple-tool:,apple:", "-s", "-k", PASSWORD,
        keychain, stdout=subprocess.DEVNULL)  # fmt: skip
    others = output("security", "list-keychains", "-d", "user").replace('"', "").split()
    run("security", "list-keychains", "-d", "user", "-s", keychain, *others)
    run("sudo", "security", "authorizationdb", "write", "com.apple.trust-settings.admin", "allow")
    run("sudo", "security", "add-trusted-cert", "-d", "-r", "trustRoot", "-p", "codeSign",
        "-k", "/Library/Keychains/System.keychain", certificate)  # fmt: skip
    return name


def check_dmg(file):
    volume = WORK / "volume"
    run("hdiutil", "attach", "-nobrowse", "-readonly", "-mountpoint", volume, file)
    try:
        [bundle] = volume.glob("*.app")
        assert (volume / "Applications").is_symlink()
        installed = WORK / bundle.name
        run("ditto", bundle, installed)
    finally:
        run("hdiutil", "detach", volume)
    check_bundle(installed)


def check_bundle(app):
    run("codesign", "--verify", "--strict", "--verbose=2", app)
    run("plutil", "-lint", app / "Contents/Info.plist")
    assert (app / "Contents/Resources/incular-package.json").is_file()
    assert (app / "Contents/Resources" / PACKAGED_FILE).is_file()
    stays_up([app / "Contents/MacOS" / NAME])


def check_app_archive(file):
    directory = WORK / "archive"
    directory.mkdir(exist_ok=True)
    run("tar", "-xzf", file, "-C", directory)
    [app] = directory.glob("*.app")
    check_bundle(app)


# Linux, in an X server


def check_appimage(file):
    directory = WORK / "appimage"
    directory.mkdir(exist_ok=True)
    run(file, "--appimage-extract", cwd=directory, stdout=subprocess.DEVNULL)
    root = directory / "squashfs-root"
    run("desktop-file-validate", root / f"{ID}.desktop")
    assert (root / "usr/bin/incular-package.json").is_file()
    assert (root / "usr/bin" / PACKAGED_FILE).is_file()
    # Without FUSE, which containers and some runners lack.
    stays_up([file, "--appimage-extract-and-run"])


def check_flatpak(file):
    flathub = "https://dl.flathub.org/repo/flathub.flatpakrepo"
    run("flatpak", "remote-add", "--user", "--if-not-exists", "flathub", flathub)
    run("flatpak", "install", "--user", "--noninteractive", file)
    try:
        for file in ("incular-package.json", PACKAGED_FILE):
            run("flatpak", "run", "--command=test", ID, "-f", f"/app/bin/{file}")
        stays_up(["flatpak", "run", ID])
    finally:
        subprocess.run(["flatpak", "kill", ID], check=False)
        run("flatpak", "uninstall", "--user", "--noninteractive", ID)


CHECKS = {
    ".msix": check_msix,
    ".dmg": check_dmg,
    ".gz": check_app_archive,
    ".AppImage": check_appimage,
    ".flatpak": check_flatpak,
}


def main():
    app = make_app()
    formats = ["appimage", "flatpak"] if sys.platform == "linux" else []
    made = package(app, "1.0.0", *formats)
    for file in made:
        print(f"== {file.name}", flush=True)
        CHECKS[file.suffix](file)
    # An update test starts here: `package(app, "1.1.0")` makes the next
    # version of the app that `made` holds.


if __name__ == "__main__":
    main()
