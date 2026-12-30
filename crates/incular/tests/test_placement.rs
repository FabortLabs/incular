use std::fs;
use std::path::Path;

#[test]
fn test_code_is_kept_under_tests_directories() {
    let repository = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut violations = Vec::new();

    for root in ["crates", "tools", "examples"] {
        collect_rust_files(&repository.join(root), repository, &mut violations);
    }

    violations.sort();
    if !violations.is_empty() {
        panic!(
            "test code must live under a tests/ directory:\n{}",
            violations.join("\n")
        );
    }
}

fn collect_rust_files(directory: &Path, repository: &Path, violations: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, repository, violations);
            continue;
        }
        if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
            continue;
        }

        let relative = path.strip_prefix(repository).unwrap_or(&path);
        if has_tests_component(relative) {
            continue;
        }

        let relative_display = relative.display().to_string();
        if is_legacy_example_test_file(relative) {
            violations.push(format!(
                "{relative_display}: move the file into the example's tests/ directory"
            ));
        }

        let Ok(source) = fs::read_to_string(&path) else {
            violations.push(format!("{relative_display}: could not read Rust source"));
            continue;
        };

        let mut lines = source.lines().enumerate();
        while let Some((line_number, line)) = lines.next() {
            let trimmed = line.trim_start();
            // The facade's `testing` feature is an API for applications.
            let test_cfg = trimmed.starts_with("#[cfg(")
                && trimmed
                    .replace("feature = \"testing\"", "")
                    .contains("test");
            if test_cfg && external_module(&path, trimmed, lines.clone().map(|(_, line)| line)) {
                continue;
            }
            let has_test_attribute =
                test_cfg || trimmed.starts_with("#[test]") || trimmed.starts_with("#[bench]");
            // Every source file is scanned, so a test module in its own file
            // is caught by its attributes; module names are not inspected
            // (`mod hit_test;` is not test code).
            if has_test_attribute {
                violations.push(format!(
                    "{relative_display}:{}: move test code into a tests/ directory",
                    line_number + 1
                ));
            }
        }
    }
}

// A declaration alone can give an out-of-line unit test access to a
// private implementation. Keep rejecting inline bodies and helpers.
fn external_module<'a>(file: &Path, cfg: &str, mut lines: impl Iterator<Item = &'a str>) -> bool {
    let Some(first) = lines.next() else {
        return false;
    };
    let target = first
        .trim()
        .strip_prefix("#[path = \"")
        .and_then(|s| s.strip_suffix("\"]"));
    let declaration = if target.is_some() {
        lines.next().unwrap_or_default()
    } else {
        first
    };
    let Some(name) = declaration
        .trim()
        .strip_prefix("pub(crate) ")
        .unwrap_or(declaration.trim())
        .strip_prefix("mod ")
        .and_then(|s| s.strip_suffix(';'))
    else {
        return false;
    };
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return false;
    }
    let Some(target) = target else {
        // A platform implementation may also be built on the test host.
        // Its source file is scanned independently.
        return cfg.starts_with("#[cfg(any(test, ")
            && file.with_extension("").join(format!("{name}.rs")).is_file();
    };
    if cfg.trim_end() != "#[cfg(test)]" || name != "tests" {
        return false;
    }
    let Some(package) = file
        .ancestors()
        .find(|dir| dir.join("Cargo.toml").is_file())
    else {
        return false;
    };
    let Some(parent) = file.parent() else {
        return false;
    };
    let (Ok(unit), Ok(path)) = (
        package.join("tests/unit").canonicalize(),
        parent.join(target).canonicalize(),
    ) else {
        return false;
    };
    path.parent() == Some(unit.as_path())
        && path.is_file()
        && path.extension().is_some_and(|ext| ext == "rs")
}

#[test]
fn only_external_private_test_files_can_be_mounted_from_production_code() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../incular-host/src/surface.rs");
    let allowed = |s: &str| external_module(&file, "#[cfg(test)]", s.lines());
    assert!(allowed(
        "#[path = \"../tests/unit/surface.rs\"]\nmod tests;"
    ));
    assert!(!allowed("#[path = \"surface.rs\"]\nmod tests;"));
    assert!(!allowed(
        "#[path = \"../tests/unit/surface.rs\"]\nmod helper;"
    ));
    assert!(!allowed(
        "#[path = \"../tests/unit/surface.rs\"]\nmod tests {}"
    ));
    assert!(!allowed("fn helper() {}"));
    assert!(!allowed("mod tests;"));
}

fn has_tests_component(path: &Path) -> bool {
    path.components()
        .any(|component| component.as_os_str() == "tests")
}

fn is_legacy_example_test_file(path: &Path) -> bool {
    let components: Vec<_> = path.components().collect();
    components.len() == 3
        && components[0].as_os_str() == "examples"
        && matches!(
            components[2].as_os_str().to_str(),
            Some("tests.rs" | "example_tests.rs" | "simulations.rs")
        )
}
