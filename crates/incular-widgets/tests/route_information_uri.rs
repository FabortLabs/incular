use incular_widgets::RouteInformation;
use serde_json::json;

#[test]
fn a_relative_or_rooted_uri_preserves_its_path_repeated_query_values_and_fragment() {
    let rooted = RouteInformation::from_uri("/a?abc=def&abc=jkl#mno");
    assert_eq!(rooted.location(), "/a?abc=def&abc=jkl#mno");
    assert_eq!(rooted.uri(), "/a?abc=def&abc=jkl#mno");

    let relative = RouteInformation::from_uri("1");
    assert_eq!(relative.location(), "1");
    assert_eq!(relative.uri(), "1");
    // Incular's named-route convenience API remains distinct and normalized.
    assert_eq!(RouteInformation::new("1").uri(), "/1");
}

#[test]
fn the_legacy_location_omits_authority_but_the_full_uri_retains_it() {
    let bare = RouteInformation::from_uri("http://mydomain.com");
    assert_eq!(bare.uri(), "http://mydomain.com");
    assert_eq!(bare.location(), "/");

    let absolute = RouteInformation::from_uri("http://mydomain.com/abc?def=ghi&def=jkl#mno");
    assert_eq!(
        absolute.uri(),
        "http://mydomain.com/abc?def=ghi&def=jkl#mno"
    );
    assert_eq!(absolute.location(), "/abc?def=ghi&def=jkl#mno");
}

#[test]
fn serializing_route_information_keeps_the_full_uri_and_state_after_restoration() {
    let route = RouteInformation::with_uri_state(
        "https://EXAMPLE.com/a%20b?k=1&z=x+y&k=2#frag%20ment",
        Some(json!({"position": 25})),
    );
    assert_eq!(
        route.uri(),
        "https://example.com/a%20b?k=1&z=x+y&k=2#frag%20ment"
    );
    assert_eq!(route.location(), "/a b?k=1&k=2&z=x+y#frag ment");
    assert_eq!(route.state(), Some(&json!({"position": 25})));
    assert_eq!(
        RouteInformation::from_json(&route.to_json()).unwrap(),
        route
    );
}
