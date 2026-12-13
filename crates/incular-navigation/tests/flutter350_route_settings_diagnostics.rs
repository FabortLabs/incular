use incular_navigation::RouteSettings;

#[test]
fn a_named_route_has_quotes_around_its_name() {
    assert_eq!(
        RouteSettings::new("/home").to_string(),
        "RouteSettings(\"/home\", null)"
    );
}

#[test]
fn an_anonymous_route_has_no_quotes_around_none() {
    let settings = RouteSettings::default();
    assert_eq!(settings.to_string(), "RouteSettings(none, null)");
    assert_eq!(settings.name_option(), None);
    let explicit_empty = RouteSettings::new("");
    assert_eq!(explicit_empty.to_string(), "RouteSettings(\"\", null)");
    assert_eq!(explicit_empty.name_option(), Some(""));
}

#[test]
fn diagnostics_and_persistence_preserve_the_distinction_between_anonymous_and_empty() {
    for settings in [
        RouteSettings::default(),
        RouteSettings::new(""),
        RouteSettings::new("/home")
            .with_arguments(&"entry point")
            .unwrap(),
    ] {
        let encoded = serde_json::to_value(&settings).unwrap();
        let recovered = serde_json::from_value::<RouteSettings>(encoded).unwrap();
        assert_eq!(recovered.name_option(), settings.name_option());
        assert_eq!(recovered.to_string(), settings.to_string());
    }
    assert_eq!(
        RouteSettings::new("/home")
            .with_arguments(&"entry point")
            .unwrap()
            .to_string(),
        "RouteSettings(\"/home\", entry point)"
    );
}

#[test]
fn a_dialog_defaults_to_anonymous_without_overwriting_explicit_settings() {
    use incular_navigation::RawDialogRoute;
    use incular_widgets::SizedBox;

    let default = RawDialogRoute::new(SizedBox::shrink()).build();
    assert_eq!(default.settings.name_option(), None);
    let explicit = RawDialogRoute::new(SizedBox::shrink())
        .settings(RouteSettings::new(""))
        .build();
    assert_eq!(explicit.settings.name_option(), Some(""));
}
