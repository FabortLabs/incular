//! The files and fonts an app ships with, which `Incular.toml` lists under
//! `[assets]` and `[fonts]`. Every platform's package holds them in a
//! directory named `incular_assets`, where the app looks for them (see
//! `incular_assets::app_asset_bundle`).

use crate::{cli::AssetsArgs, config::FILE_NAME, process, project::Project};
use anyhow::{Context, Result, bail};
use incular_assets::{AppFiles, AssetManifestFormat, INDEX_KEY, PACKAGE_DIRECTORY};
use std::{collections::HashSet, fs, path::Path};

/// Finds the files the app ships with.
pub fn collect(project: &Project) -> Result<AppFiles> {
    let files = AppFiles::collect(&project.dir, &project.config.assets, &project.config.fonts)
        .with_context(|| format!("in {}", project.dir.join(FILE_NAME).display()))?;
    if !project.build_environment_files().is_empty() {
        for key in files.keys() {
            project.check_asset(&files.path(key))?;
        }
    }
    Ok(files)
}

/// Makes `directory/incular_assets` hold the app's files and nothing else,
/// or removes it when there are none. `formats` are those of the manifest the
/// platform reads.
pub fn package(files: &AppFiles, directory: &Path, formats: &[AssetManifestFormat]) -> Result<()> {
    let package = directory.join(PACKAGE_DIRECTORY);
    if package.is_dir() && !package.join(INDEX_KEY).is_file() {
        bail!(
            "{} is not one that `cargo incular` made; move it away first",
            package.display()
        );
    }
    if files.is_empty() {
        return if package.is_dir() {
            fs::remove_dir_all(&package)
                .with_context(|| format!("cannot remove {}", package.display()))
        } else {
            Ok(())
        };
    }
    let mut expected: HashSet<_> = files.keys().map(|key| package.join(key)).collect();
    for (name, contents) in formats.iter().flat_map(|&format| files.metadata(format)) {
        let path = package.join(name);
        process::write_if_changed(&path, contents)?;
        expected.insert(path);
    }
    // Before copying: a file can take the place of a former directory.
    remove_others(&package, &expected)
        .with_context(|| format!("cannot clear {}", package.display()))?;
    for key in files.keys() {
        process::copy_if_changed(&files.path(key), &package.join(key))?;
    }
    Ok(())
}

/// Deletes what is not `expected` under `directory`, and the directories that
/// leaves empty.
fn remove_others(directory: &Path, expected: &HashSet<std::path::PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path.is_dir() {
            remove_others(&path, expected)?;
            if fs::read_dir(&path)?.next().is_none() {
                fs::remove_dir(&path)?;
            }
        } else if !expected.contains(&path) {
            fs::remove_file(&path)?;
        }
    }
    Ok(())
}

/// `cargo incular assets`: lists the files, or copies them for a web page.
pub fn run(args: &AssetsArgs) -> Result<()> {
    let project = Project::find(&args.which.selection())?;
    let files = collect(&project)?;
    if let Some(out) = &args.out {
        // A page reads the JSON form, everything else the binary one.
        let formats = [AssetManifestFormat::Binary, AssetManifestFormat::WebJson];
        package(&files, out, &formats)?;
        println!("{}", out.join(PACKAGE_DIRECTORY).display());
        return Ok(());
    }
    let mut total = 0;
    for key in files.keys() {
        let path = files.path(key);
        let size = fs::metadata(&path)
            .with_context(|| format!("cannot read {}", path.display()))?
            .len();
        total += size;
        let family = files
            .fonts()
            .find(|(_, fonts)| fonts.iter().any(|font| font == key))
            .map_or_else(String::new, |(family, _)| format!("  (font {family})"));
        println!("{:>9}  {key}{family}", kilobytes(size));
    }
    println!("{:>9}  in {} files", kilobytes(total), files.keys().len());
    Ok(())
}

/// The files in one line, for `cargo incular info`.
pub fn summary(files: &AppFiles) -> String {
    if files.is_empty() {
        return "none (those in assets/ ship with the app)".to_owned();
    }
    let families: Vec<&str> = files.fonts().map(|(family, _)| family).collect();
    let fonts = if families.is_empty() {
        String::new()
    } else {
        format!(", with the fonts {}", families.join(", "))
    };
    format!("{}{fonts}", files.keys().len())
}

fn kilobytes(bytes: u64) -> String {
    format!("{:.1} KB", bytes as f64 / 1000.0)
}
