//! Sizes, colors of the app, sharing and what is skipped.

use incular_core::{Color, Size};
use incular_rendering::Brush;
use incular_svg::{SvgColors, SvgFeature, SvgPicture};

use super::support::{LIME, RED, brush_at, picture};

#[test]
fn the_size_comes_from_the_file() {
    for (attributes, width, height) in [
        (r#"width="40" height="20""#, 40., 20.),
        (r#"width="1in" height="50" viewBox="0 0 10 10""#, 96., 50.),
        (r#"viewBox="0 0 24 12""#, 24., 12.),
        (r#"width="48" viewBox="0 0 24 12""#, 48., 24.),
        (r#"height="6" viewBox="0 0 24 12""#, 12., 6.),
        (
            r#"width="100%" height="100%" viewBox="0 0 24 12""#,
            24.,
            12.,
        ),
        ("", 300., 150.),
    ] {
        let picture = SvgPicture::parse(&format!("<svg {attributes}/>")).unwrap();
        assert_eq!(picture.size(), Size::new(width, height), "{attributes}");
    }
}

#[test]
fn the_view_box_fits_the_size() {
    let draw = |more: &str| {
        let source = format!(
            r#"<svg width="40" height="20" viewBox="10 10 10 10" {more}><rect x="10" y="10" width="10" height="10"/></svg>"#
        );
        SvgPicture::parse(&source)
            .unwrap()
            .draw(1., SvgColors::default())
    };
    let covers = |more: &str| {
        let list = draw(more);
        [5., 15., 25., 35.].map(|x| brush_at(&list, x, 10.).is_some())
    };
    assert_eq!(covers(""), [false, true, true, false]);
    assert_eq!(
        covers(r#"preserveAspectRatio="xMinYMid meet""#),
        [true, true, false, false]
    );
    assert_eq!(covers(r#"preserveAspectRatio="none""#), [true; 4]);
    assert_eq!(covers(r#"preserveAspectRatio="xMidYMid slice""#), [true; 4]);
}

#[test]
fn the_app_gives_current_color_and_a_tint() {
    let file = picture(
        r#"<rect width="50" height="50" fill="currentColor"/>
        <rect x="50" width="50" height="50" fill="red" fill-opacity=".5"/>"#,
    );
    assert!(file.uses_current_color());
    let seen = |colors| {
        let list = file.draw(1., colors);
        [10., 60.].map(|x| brush_at(&list, x, 10.).unwrap())
    };
    let half_red = Color::rgba(255, 0, 0, 128);
    assert_eq!(
        seen(SvgColors {
            current: LIME,
            tint: None
        }),
        [LIME, half_red].map(Brush::Solid)
    );
    let blue = Color::rgba(0, 0, 255, 255);
    assert_eq!(
        seen(SvgColors {
            current: LIME,
            tint: Some(blue)
        }),
        [blue, Color::rgba(0, 0, 255, 128)].map(Brush::Solid)
    );
}

#[test]
fn a_color_in_the_file_wins_over_the_app() {
    let file = picture(r#"<g color="red"><rect width="50" height="50" fill="currentColor"/></g>"#);
    assert!(!file.uses_current_color());
    let colors = SvgColors {
        current: LIME,
        tint: None,
    };
    assert_eq!(
        brush_at(&file.draw(1., colors), 10., 10.),
        Some(Brush::Solid(RED))
    );
}

#[test]
fn the_same_text_and_scale_share_their_commands() {
    let text = r#"<svg viewBox="0 0 7 7"><rect width="7" height="7"/></svg>"#;
    let (first, second) = (
        SvgPicture::parse(text).unwrap(),
        SvgPicture::from_bytes(text.as_bytes()).unwrap(),
    );
    assert_eq!(first, second);
    let draw = |picture: &SvgPicture| picture.draw(2.5, SvgColors::default());
    assert!(std::ptr::eq(
        draw(&first).commands(),
        draw(&second).commands()
    ));
    assert_ne!(first, picture(""));
}

#[test]
fn what_is_not_drawn_is_listed_once_with_its_line() {
    let file = picture(
        r##"
        <text>a</text><text>b</text>
        <image/>
        <pattern id="p"/><rect width="9" height="9" fill="url(#p) red"/>
        <rect width="9" height="9" filter="url(#f)"/>
        <path d="M0 0h9" stroke="red" marker-end="url(#m)"/>
        <rect width="9" height="9"><animate/></rect>
        <foreignObject/>
        <path d="M0 0h9" stroke="red" vector-effect="non-scaling-stroke"/>
        <style>rect:hover { fill: red }</style>
        <path d="M0 0h9 oops"/>"##,
    );
    let skipped: Vec<_> = file
        .skipped()
        .iter()
        .map(|skipped| (skipped.feature, skipped.line))
        .collect();
    for expected in [
        (SvgFeature::Text, 2),
        (SvgFeature::Image, 3),
        (SvgFeature::Pattern, 4),
        (SvgFeature::Filter, 5),
        (SvgFeature::Marker, 6),
        (SvgFeature::Animation, 7),
        (SvgFeature::ForeignObject, 8),
        (SvgFeature::NonScalingStroke, 9),
        (SvgFeature::StyleRule, 10),
        (SvgFeature::InvalidPath, 11),
    ] {
        assert!(skipped.contains(&expected), "{expected:?} in {skipped:?}");
    }
    assert_eq!(skipped.len(), 10);
    assert!(file.skipped()[0].to_string().ends_with("on line 2"));
}
