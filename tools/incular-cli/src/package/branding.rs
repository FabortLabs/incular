//! Generated app branding, using the existing opt-in [package] icon.
use super::icons::Icon;
use crate::{config::PlistValue, process};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use std::{collections::BTreeMap, path::Path, process::Command};

/// The generated Android resource source set, separate from app overrides.
pub const ANDROID_DIR: &str = "incular-branding";
pub const IOS_LAUNCH_IMAGE: &str = "IncularLaunchIcon";
pub const IOS_LAUNCH_COLOR: &str = "IncularLaunchBackground";

/// Materializes legacy launcher PNGs, adaptive layers, and launch themes.
/// Android masks the central 72 dp of a 108 dp adaptive icon; keep the logo
/// in its 66 dp safe area. The generated launch-only theme is restored to
/// the shell's ordinary runtime theme by the activity.
pub fn android_resources(icon: &Icon, root: &Path) -> Result<()> {
    for (density, legacy, frame, inset, launch) in [
        ("mdpi", 48, 108, 66, 96),
        ("hdpi", 72, 162, 99, 144),
        ("xhdpi", 96, 216, 132, 192),
        ("xxhdpi", 144, 324, 198, 288),
        ("xxxhdpi", 192, 432, 264, 384),
    ] {
        process::write_if_changed(
            &root.join(format!("mipmap-{density}/incular_app_icon.png")),
            icon.png(legacy)?,
        )?;
        process::write_if_changed(
            &root.join(format!("drawable-{density}/incular_app_foreground.png")),
            icon.canvas_png(frame, frame, inset, false)?,
        )?;
        process::write_if_changed(
            &root.join(format!("drawable-{density}/incular_launch_icon.png")),
            icon.png(launch)?,
        )?;
    }
    for (file, xml) in [
        (
            "mipmap-anydpi-v26/incular_app_icon.xml",
            r#"<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@android:color/white"/>
    <foreground android:drawable="@drawable/incular_app_foreground"/>
</adaptive-icon>
"#,
        ),
        (
            "drawable/incular_launch_background.xml",
            r#"<layer-list xmlns:android="http://schemas.android.com/apk/res/android">
    <item android:drawable="@android:color/white"/>
    <item><bitmap android:gravity="center" android:src="@drawable/incular_launch_icon"/></item>
</layer-list>
"#,
        ),
        (
            "values/incular_launch.xml",
            r#"<resources>
    <style name="Incular_Launch" parent="@android:style/Theme.Material.Light.NoActionBar">
        <item name="android:windowBackground">@drawable/incular_launch_background</item>
    </style>
</resources>
"#,
        ),
        (
            "values-v31/incular_launch.xml",
            r#"<resources>
    <style name="Incular_Launch" parent="@android:style/Theme.Material.Light.NoActionBar">
        <item name="android:windowSplashScreenBackground">@android:color/white</item>
        <item name="android:windowSplashScreenAnimatedIcon">@mipmap/incular_app_icon</item>
    </style>
</resources>
"#,
        ),
    ] {
        process::write_if_changed(&root.join(file), xml)?;
    }
    Ok(())
}

fn json_file(path: &Path, value: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    process::write_if_changed(path, bytes)
}

/// Xcode 14+ universal 1024px iOS app icon, and the named image/color used
/// by the iOS 16+ launch-screen dictionary. PNG has no alpha for AppIcon.
pub fn ios_catalog(icon: &Icon, catalog: &Path) -> Result<()> {
    let info = json!({"author":"xcode","version":1});
    json_file(&catalog.join("Contents.json"), &json!({"info":info}))?;
    let app = catalog.join("AppIcon.appiconset");
    process::write_if_changed(
        &app.join("AppIcon.png"),
        icon.canvas_png(1024, 1024, 1024, true)?,
    )?;
    json_file(
        &app.join("Contents.json"),
        &json!({
            "images":[{"filename":"AppIcon.png","idiom":"universal","platform":"ios","size":"1024x1024"}],
            "info":info
        }),
    )?;
    let launch = catalog.join(format!("{IOS_LAUNCH_IMAGE}.imageset"));
    let mut images = Vec::new();
    for scale in 1..=3 {
        let file = format!("Launch@{scale}x.png");
        process::write_if_changed(&launch.join(&file), icon.png(160 * scale)?)?;
        images.push(json!({"filename":file,"idiom":"universal","scale":format!("{scale}x")}));
    }
    json_file(
        &launch.join("Contents.json"),
        &json!({"images":images,"info":info}),
    )?;
    let color = catalog.join(format!("{IOS_LAUNCH_COLOR}.colorset"));
    json_file(
        &color.join("Contents.json"),
        &json!({"colors":[{"idiom":"universal","color":{
        "color-space":"srgb","components":{"alpha":"1.000","red":"1.000","green":"1.000","blue":"1.000"}
    }}],"info":info}),
    )
}

/// The Xcode tool invocation. Exposed for the CLI's generated-file tests.
#[must_use]
pub fn ios_actool(
    catalog: &Path,
    app: &Path,
    partial: &Path,
    platform: &str,
    minimum: &str,
) -> Command {
    let mut command = Command::new("xcrun");
    command
        .arg("actool")
        .arg("--compile")
        .arg(app)
        .args([
            "--platform",
            platform,
            "--minimum-deployment-target",
            minimum,
        ])
        .args(["--target-device", "iphone", "--target-device", "ipad"])
        .args([
            "--product-type",
            "com.apple.product-type.application",
            "--app-icon",
            "AppIcon",
        ])
        .arg("--output-partial-info-plist")
        .arg(partial)
        .arg(catalog);
    command
}

/// Merge only AppIcon keys from the compiler's partial plist. The caller
/// adds these before the app's explicit [ios.info] values.
pub fn ios_icon_entries(json: &[u8]) -> Result<BTreeMap<String, PlistValue>> {
    let mut entries: BTreeMap<String, PlistValue> =
        serde_json::from_slice(json).context("cannot read actool's partial icon plist")?;
    entries.retain(|key, _| {
        matches!(
            key.as_str(),
            "CFBundleIcons" | "CFBundleIcons~ipad" | "CFBundleIconName" | "CFBundleIconFiles"
        )
    });
    if !matches!(entries.get("CFBundleIcons"), Some(PlistValue::Dict(_)))
        && !matches!(entries.get("CFBundleIconName"), Some(PlistValue::String(name)) if name == "AppIcon")
    {
        bail!("actool did not return an AppIcon declaration");
    }
    Ok(entries)
}

pub(crate) fn compile_ios(
    icon: &Icon,
    work: &Path,
    app: &Path,
    platform: &str,
    minimum: &str,
) -> Result<BTreeMap<String, PlistValue>> {
    let catalog = work.join("Assets.xcassets");
    let partial = work.join("icon-info.plist");
    ios_catalog(icon, &catalog)?;
    // Do not accept a stale partial plist from a previous run.
    if partial.exists() {
        std::fs::remove_file(&partial)?;
    }
    process::output(&mut ios_actool(&catalog, app, &partial, platform, minimum))?;
    let output = process::output(
        Command::new("plutil")
            .args(["-convert", "json", "-o", "-", "--"])
            .arg(&partial),
    )?;
    ios_icon_entries(&output.stdout)
}

/// The content-addressed web image is shared by the favicon and the loading
/// page. Do not overwrite the user's platform/web overlay.
pub fn web_image(icon: &Icon, directory: &Path) -> Result<String> {
    let bytes = icon.png(192)?;
    let hash = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let file = format!("incular-icon-{hash}.png");
    let path = directory.join(&file);
    if path.exists() && std::fs::read(&path)? != bytes {
        bail!("web overlay conflicts with generated branding image {file}");
    }
    process::write_if_changed(&path, bytes)?;
    Ok(file)
}

/// Optional packaged Windows splash bitmap, with a system-neutral background.
pub fn windows_splash(icon: &Icon) -> Result<Vec<u8>> {
    icon.canvas_png(620, 300, 192, true)
}
