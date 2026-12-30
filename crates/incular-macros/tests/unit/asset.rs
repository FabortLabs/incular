use std::{fs, path::Path};

use super::{expand, missing};

/// This crate's own directory, as if it were an app.
fn problem(key: &str) -> Option<String> {
    missing(key, Path::new(env!("CARGO_MANIFEST_DIR")))
}

#[test]
fn a_file_is_found_by_its_exact_name() {
    assert_eq!(problem("src/lib.rs"), None);
    assert_eq!(problem("README.md"), None);
    let wrong_case = problem("src/Lib.rs").expect("names are case-sensitive");
    assert!(
        wrong_case.contains("did you mean \"src/lib.rs\"?"),
        "{wrong_case}"
    );
}

#[test]
fn a_wrong_name_says_what_is_there() {
    let typo = problem("src/asett.rs").expect("no such file");
    assert!(typo.contains("no \"asett.rs\" in src"), "{typo}");
    assert!(typo.contains("did you mean \"src/asset.rs\"?"), "{typo}");
    let directory = problem("srcs/lib.rs").expect("no such directory");
    assert!(
        directory.contains("did you mean \"src/lib.rs\"?"),
        "{directory}"
    );
    let unlike = problem("src/photograph.webp").expect("no such file");
    assert!(!unlike.contains("did you mean"), "{unlike}");
    assert!(
        problem("src")
            .expect("not a file")
            .contains("is a directory")
    );
}

#[test]
fn a_path_stays_inside_the_app() {
    for key in [
        "../Cargo.toml",
        "/etc/hosts",
        "src//lib.rs",
        "src\\lib.rs",
        "",
    ] {
        let problem = problem(key).unwrap_or_else(|| panic!("{key:?} was accepted"));
        assert!(problem.contains("relative to Cargo.toml"), "{problem}");
    }
}

#[test]
fn a_picture_may_exist_for_some_pixel_ratios_only() {
    let root = std::env::temp_dir().join(format!("incular-asset-{}", std::process::id()));
    fs::create_dir_all(root.join("assets/2.0x")).unwrap();
    fs::write(root.join("assets/2.0x/logo.png"), []).unwrap();
    let found = missing("assets/logo.png", &root);
    let other = missing("assets/icon.png", &root);
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(found, None);
    assert!(other.is_some());
}

#[test]
fn a_library_has_no_files_of_its_own() {
    let key = syn::parse_quote!("src/lib.rs");
    let error = expand(&key, Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap_err();
    assert!(error.to_string().contains("no Incular.toml"), "{error}");
}
