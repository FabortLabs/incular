//! MSIX: the installer that Windows and the Microsoft Store take.

use super::{
    Format, Packager,
    config::{WindowsSigning, is_windows_identity},
    icons::Icon,
    install_executable, program, publish, staged,
};
use crate::{android::newest_version_dir, config::AppConfig, process};
use anyhow::{Context, Result, bail};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Command,
};

/// Where the `.pfx` file's password comes from.
const CERTIFICATE_PASSWORD: &str = "INCULAR_WINDOWS_CERTIFICATE_PASSWORD";
/// A server that says when a file was signed, so that the signature outlives
/// the certificate.
const TIMESTAMP_SERVER: &str = "http://timestamp.digicert.com";
/// Marks a package without a signature, which Windows 11 installs for
/// administrators who ask for it.
const UNSIGNED: &str = "OID.2.25.311729368913984317654407730594956997722=1";

/// Makes the package.
pub(super) fn msix(packager: &Packager<'_>) -> Result<PathBuf> {
    let config = packager.config;
    let makeappx = sdk_tool("makeappx.exe")?;
    let output = packager.output(Format::Msix.extension())?;
    let work = packager.staging("msix")?;
    let root = work.join("root");
    let file = format!("{}.exe", packager.name);
    process::write_if_changed(
        &root.join("AppxManifest.xml"),
        manifest(config, &file, packager.arch)?,
    )?;
    for (name, png) in logos(&packager.icon)? {
        process::write_if_changed(&root.join("Assets").join(name), png)?;
    }
    if config.package.icon.is_some() {
        process::write_if_changed(
            &root.join("Assets/SplashScreen.png"),
            super::branding::windows_splash(&packager.icon)?,
        )?;
    }
    // The index of the logos' sizes. It is made before the executable is in
    // the directory, since it would list every file.
    let settings = work.join("priconfig.xml");
    process::write_if_changed(&settings, PRI_CONFIG)?;
    process::output(
        Command::new(sdk_tool("makepri.exe")?)
            .args(["new", "/o", "/pr"])
            .arg(&root)
            .arg("/cf")
            .arg(&settings)
            .arg("/mn")
            .arg(root.join("AppxManifest.xml"))
            .arg("/of")
            .arg(root.join("resources.pri")),
    )?;

    let executable = root.join(&file);
    install_executable(packager, Format::Msix, &executable)?;
    let mut program = std::fs::read(&executable)
        .with_context(|| format!("cannot read {}", executable.display()))?;
    copy_c_runtime(&program, packager.arch, &root)?;
    if hide_console(&mut program) {
        std::fs::write(&executable, program)
            .with_context(|| format!("cannot write {}", executable.display()))?;
    }

    let staged = staged(&output, &work);
    process::output(
        Command::new(makeappx)
            .args(["pack", "/o", "/d"])
            .arg(&root)
            .arg("/p")
            .arg(&staged),
    )?;
    match &config.package.windows.signing {
        Some(signing) => sign(signing, &packager.project.dir, &staged)?,
        None if config.package.windows.publisher.is_some() => {
            eprintln!(
                "note: not signed, which only the Microsoft Store takes; for other ways to hand it \
                 out set package.windows.signing"
            );
            if config.version.split('.').next() == Some("0") {
                eprintln!(
                    "note: the Microsoft Store refuses version {}: the first number must not be 0. \
                     Raise app.version",
                    config.version
                );
            }
        }
        None => eprintln!(
            "note: not signed, so only an administrator can install it: Add-AppxPackage \
             -AllowUnsigned {}. Set package.windows.publisher and signing",
            output.display()
        ),
    }
    publish(&staged, &output)?;
    Ok(output)
}

/// `AppxManifest.xml` for `executable` on `arch`, as Rust names it.
pub fn manifest(config: &AppConfig, executable: &str, arch: &str) -> Result<String> {
    let windows = &config.package.windows;
    let escape = process::xml_escape;
    let identity = match &windows.identity {
        Some(name) => process::expand_variable(name, "package.windows.identity")?.into_owned(),
        None => config.ios_bundle_id(),
    };
    if !is_windows_identity(&identity) {
        bail!(
            "Windows takes 3 to 50 letters, digits, . and - as a package's name, not \
             {identity:?}; set package.windows.identity"
        );
    }
    let publisher = match (&windows.publisher, &windows.signing) {
        (Some(publisher), _) => {
            process::expand_variable(publisher, "package.windows.publisher")?.into_owned()
        }
        (None, None) => format!("CN={}, {UNSIGNED}", config.id),
        (None, Some(_)) => bail!(
            "package.windows.publisher is missing: Windows wants the subject of the signing \
             certificate there, like \"CN=Example Ltd\""
        ),
    };
    let architecture = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "x86",
        other => bail!("Windows packages for {other} are not supported"),
    };
    let name = escape(&config.name);
    let description = config.package.description.as_deref();
    let description = escape(description.unwrap_or(&config.name));
    if let Some(scheme) = config
        .links
        .schemes
        .iter()
        .find(|scheme| !(2..=39).contains(&scheme.len()))
    {
        bail!("links.schemes: Windows takes 2 to 39 characters, not {scheme:?}");
    }
    let extensions = protocols(&config.links.schemes);
    let visual_end = if config.package.icon.is_some() {
        r##">
        <uap:SplashScreen Image="Assets\SplashScreen.png" BackgroundColor="#FFFFFF" Optional="true" />
      </uap:VisualElements>"##
    } else {
        " />"
    };
    Ok(format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!-- Generated by `cargo incular` from Incular.toml; edits are overwritten. -->
<Package
    xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
    xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
    xmlns:uap3="http://schemas.microsoft.com/appx/manifest/uap/windows10/3"
    xmlns:uap10="http://schemas.microsoft.com/appx/manifest/uap/windows10/10"
    xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
    IgnorableNamespaces="uap uap3 uap10 rescap">
  <Identity Name="{identity}" Version="{version}" Publisher="{publisher}" ProcessorArchitecture="{architecture}" />
  <Properties>
    <DisplayName>{name}</DisplayName>
    <PublisherDisplayName>{publisher_name}</PublisherDisplayName>
    <Description>{description}</Description>
    <Logo>Assets\StoreLogo.png</Logo>
  </Properties>
  <Resources>
    <Resource Language="en-us" />
  </Resources>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.26100.0" />
  </Dependencies>
  <Capabilities>
    <rescap:Capability Name="runFullTrust" />
  </Capabilities>
  <Applications>
    <Application Id="App" Executable="{executable}" uap10:RuntimeBehavior="packagedClassicApp" uap10:TrustLevel="mediumIL">
      <uap:VisualElements DisplayName="{name}" Description="{description}" BackgroundColor="transparent" Square150x150Logo="Assets\Square150x150Logo.png" Square44x44Logo="Assets\Square44x44Logo.png"{visual_end}
{extensions}    </Application>
  </Applications>
</Package>
"#,
        version = four_part_version(config)?,
        publisher = escape(&publisher),
        publisher_name = escape(config.publisher()),
        executable = escape(executable),
    ))
}

/// The version as Windows writes it. Its last part tells builds of one version
/// apart, except for the Microsoft Store, which keeps it for itself.
fn four_part_version(config: &AppConfig) -> Result<String> {
    let mut parts = [0_u16; 3];
    for (part, text) in parts.iter_mut().zip(config.version.split('.')) {
        *part = text.parse().with_context(|| {
            format!(
                "app.version {:?}: Windows takes parts to 65535",
                config.version
            )
        })?;
    }
    let windows = &config.package.windows;
    let for_store = windows.publisher.is_some() && windows.signing.is_none();
    let build = if for_store {
        0
    } else {
        u16::try_from(config.build - 1).unwrap_or_else(|_| {
            eprintln!(
                "note: app.build {} is too large for Windows, which will not install this over \
                 another build of {}",
                config.build, config.version
            );
            0
        })
    };
    let [major, minor, patch] = parts;
    Ok(format!("{major}.{minor}.{patch}.{build}"))
}

/// The application's extension that opens it for `[links] schemes`, with the
/// link as its argument, where `incular::links` looks for it.
fn protocols(schemes: &[String]) -> String {
    if schemes.is_empty() {
        return String::new();
    }
    let extensions: String = schemes
        .iter()
        .map(|scheme| {
            format!(
                "        <uap3:Extension Category=\"windows.protocol\"><uap3:Protocol Name=\"{scheme}\" \
                 Parameters=\"&quot;%1&quot;\" /></uap3:Extension>\n"
            )
        })
        .collect();
    format!("      <Extensions>\n{extensions}      </Extensions>\n")
}

/// The pictures the manifest names. Windows picks a size by the rest of the
/// file's name.
pub fn logos(icon: &Icon) -> Result<Vec<(String, Vec<u8>)>> {
    let scaled = [
        ("StoreLogo", 50),
        ("Square44x44Logo", 44),
        ("Square150x150Logo", 150),
    ]
    .into_iter()
    .flat_map(|(name, size)| {
        [("", 1), (".scale-200", 2), (".scale-400", 4)]
            .map(|(scale, factor)| (format!("{name}{scale}.png"), size * factor))
    });
    // For the taskbar and the Start menu's list. Without `unplated` Windows
    // puts these on a colored square.
    let unplated = [16, 24, 32, 48, 256].map(|size| {
        let name = format!("Square44x44Logo.targetsize-{size}_altform-unplated.png");
        (name, size)
    });
    scaled
        .chain(unplated)
        .map(|(name, size)| Ok((name, icon.png(size)?)))
        .collect()
}

/// Tells `makepri` to index the logos by the sizes in their names.
const PRI_CONFIG: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<resources targetOsVersion="10.0.0" majorVersion="1">
  <index root="\" startIndexAt="\">
    <default>
      <qualifier name="Language" value="en-US" />
      <qualifier name="Contrast" value="standard" />
      <qualifier name="Scale" value="200" />
      <qualifier name="HomeRegion" value="001" />
      <qualifier name="TargetSize" value="256" />
      <qualifier name="LayoutDirection" value="LTR" />
      <qualifier name="DXFeatureLevel" value="DX9" />
      <qualifier name="Configuration" value="" />
      <qualifier name="AlternateForm" value="" />
      <qualifier name="Platform" value="UAP" />
    </default>
    <indexer-config type="folder" foldernameAsQualifier="true" filenameAsQualifier="true" qualifierDelimiter="." />
  </index>
</resources>
"#;

/// Marks a console program as one with windows of its own, so that Windows
/// opens no console beside it. Whether it changed `program`.
pub fn hide_console(program: &mut [u8]) -> bool {
    const CONSOLE: [u8; 2] = [3, 0];
    const WINDOWS: [u8; 2] = [2, 0];
    let field = || {
        let header = program.get(0x3c..0x40)?.try_into().ok()?;
        let header = usize::try_from(u32::from_le_bytes(header)).ok()?;
        // The signature, the COFF header, then `Subsystem` in the optional one.
        let field = header.checked_add(4 + 20 + 68)?;
        let signed = program.get(header..header + 4)? == b"PE\0\0";
        let console = program.get(field..field + 2)? == CONSOLE;
        (signed && console).then_some(field)
    };
    let Some(field) = field() else {
        return false;
    };
    program[field..field + 2].copy_from_slice(&WINDOWS);
    true
}

/// The Visual C++ libraries that `program` names: a new Windows has none.
#[must_use]
pub fn c_runtime_libraries(program: &[u8]) -> BTreeSet<String> {
    const END: &[u8] = b".dll";
    let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    program
        .windows(END.len())
        .enumerate()
        .filter(|(_, window)| window.eq_ignore_ascii_case(END))
        .filter_map(|(end, _)| {
            let before = &program[..end];
            let start = before.iter().rposition(|byte| !is_name(byte));
            let name = before.get(start.map_or(0, |start| start + 1)..)?;
            let name = std::str::from_utf8(name).ok()?.to_ascii_lowercase();
            let known = ["vcruntime140", "msvcp140", "concrt140"]
                .iter()
                .any(|family| name.starts_with(family));
            known.then(|| name + ".dll")
        })
        .collect()
}

/// Puts the Visual C++ libraries that `program` loads beside it, and those
/// that they load.
fn copy_c_runtime(program: &[u8], arch: &str, root: &Path) -> Result<()> {
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()));
    let mut wanted = c_runtime_libraries(program);
    let mut done = BTreeSet::new();
    while let Some(name) = wanted.pop_first() {
        if !done.insert(name.clone()) {
            continue;
        }
        let library = system.join("System32").join(&name);
        let bytes = std::fs::read(&library).ok().filter(|bytes| {
            // A build for another processor can't use this computer's.
            program::platform(bytes).is_some_and(|platform| platform.arch == arch)
        });
        let Some(bytes) = bytes else {
            eprintln!(
                "warning: the app names {name}, which this computer doesn't have for {arch}. \
                 Without the Visual C++ Redistributable the app may not start"
            );
            continue;
        };
        wanted.extend(c_runtime_libraries(&bytes));
        process::write_if_changed(&root.join(&name), bytes)?;
    }
    Ok(())
}

/// Signs `package`. `dir` holds `Incular.toml`.
fn sign(signing: &WindowsSigning, dir: &Path, package: &Path) -> Result<()> {
    const KEY: &str = "package.windows.signing";
    let mut command = match signing {
        WindowsSigning::Command { command } => {
            let file = package
                .to_str()
                .context("the target directory is not UTF-8")?;
            let mut parts = command.iter().map(|part| {
                anyhow::Ok(process::expand_variable(part, KEY)?.replace("{file}", file))
            });
            let program = parts.next().context("the signing command is empty")??;
            let mut command = Command::new(program);
            command
                .args(parts.collect::<Result<Vec<_>>>()?)
                .current_dir(dir);
            command
        }
        WindowsSigning::Certificate { certificate } => {
            let certificate = dir.join(&*process::expand_variable(certificate, KEY)?);
            if !certificate.is_file() {
                bail!("{KEY}: there is no certificate {}", certificate.display());
            }
            let mut command = signtool()?;
            command.arg("/f").arg(certificate);
            if let Ok(password) = std::env::var(CERTIFICATE_PASSWORD) {
                command.args(["/p", &password]);
            }
            command.arg(package);
            command
        }
        WindowsSigning::Thumbprint { thumbprint } => {
            let thumbprint = process::expand_variable(thumbprint, KEY)?;
            let mut command = signtool()?;
            command.args(["/sha1", &thumbprint]).arg(package);
            command
        }
    };
    // Not `process::run`, whose error would show the password.
    let output = command
        .output()
        .with_context(|| format!("cannot start {}", command.get_program().display()))?;
    if !output.status.success() {
        bail!(
            "signing failed. The certificate's subject must be package.windows.publisher, and its \
             password goes in {CERTIFICATE_PASSWORD}:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}

/// `signtool sign`, before the certificate and the file.
fn signtool() -> Result<Command> {
    let mut command = Command::new(sdk_tool("signtool.exe")?);
    command.args(["sign", "/fd", "SHA256", "/td", "SHA256"]);
    command.args(["/tr", TIMESTAMP_SERVER]);
    Ok(command)
}

/// A tool of the newest Windows SDK.
pub(crate) fn sdk_tool(name: &str) -> Result<PathBuf> {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86" => "x86",
        _ => "x64",
    };
    std::env::var_os("ProgramFiles(x86)")
        .map(|programs| Path::new(&programs).join("Windows Kits/10/bin"))
        // A partial installation may lack the tool in its newest version.
        .and_then(|bin| newest_version_dir(&bin, |dir| dir.join(arch).join(name).is_file()))
        .map(|bin| bin.join(arch).join(name))
        .with_context(|| {
            format!(
                "cannot find {name}: install the Windows SDK, with Visual Studio's installer or \
                 `winget install Microsoft.WindowsSDK.10.0.26100`"
            )
        })
}
