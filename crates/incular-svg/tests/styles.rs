//! Attributes, `style`, style sheets, inheritance and colors.

use incular_core::Color;
use incular_svg::SvgFeature;

use super::support::{BLUE, LIME, RED, color_at, colors_at, picture};

fn fill(value: &str) -> Option<Color> {
    color_at(
        &format!(r#"<rect width="50" height="50" fill="{value}"/>"#),
        10.,
        10.,
    )
}

#[test]
fn colors_are_read_in_every_notation() {
    for (text, [red, green, blue, alpha]) in [
        ("#f80", [255, 136, 0, 255]),
        ("#f808", [255, 136, 0, 136]),
        ("#FF8000", [255, 128, 0, 255]),
        ("#ff800080", [255, 128, 0, 128]),
        ("rgb(255, 128, 0)", [255, 128, 0, 255]),
        ("rgb(100%, 50%, 0%)", [255, 128, 0, 255]),
        ("rgba(255,128,0,.5)", [255, 128, 0, 128]),
        ("rgb(255 128 0 / 50%)", [255, 128, 0, 128]),
        ("hsl(120, 100%, 50%)", [0, 255, 0, 255]),
        ("hsl(240deg 100% 50% / 1)", [0, 0, 255, 255]),
        ("RebeccaPurple", [102, 51, 153, 255]),
        (" cornflowerblue ", [100, 149, 237, 255]),
    ] {
        let color = Color::rgba(red, green, blue, alpha);
        assert_eq!(fill(text), Some(color), "{text}");
    }
    assert_eq!(fill("none"), None);
    assert_eq!(fill("transparent"), None);
    // A mistake counts as if nothing were there.
    assert_eq!(fill("#12"), Some(Color::BLACK));
    assert_eq!(fill("no-such-color"), Some(Color::BLACK));
}

#[test]
fn a_value_that_is_not_read_leaves_the_one_before() {
    let styled = |style: &str| {
        let content = format!(r#"<g fill="none"><rect width="50" height="50" {style}/></g>"#);
        let is_reported = picture(&content)
            .skipped()
            .iter()
            .any(|skipped| skipped.feature == SvgFeature::Value);
        (color_at(&content, 10., 10.), is_reported)
    };
    for style in [
        r#"style="fill: red; fill: oklch(63% .26 29)""#,
        r#"fill="red" style="fill: rgb(from blue r g b)""#,
        r#"style="fill: red; fill: var(--brand)""#,
        r#"fill="red" style="stroke: red; stroke-width: 0; stroke-width: calc(1px * 9)""#,
    ] {
        assert_eq!(styled(style), (Some(RED), true), "{style}");
    }
    // Figma writes each color twice.
    let figma = r##"fill="#FF0000"
        style="fill:#FF0000;fill:color(display-p3 1.0000 0.0000 0.0000);fill-opacity:1;""##;
    assert_eq!(styled(figma), (Some(RED), false));
    assert_eq!(
        styled(r#"style="fill: var(--brand, red)""#),
        (Some(RED), false)
    );
    assert_eq!(styled(r#"fill="inherit""#), (None, false));
    assert_eq!(
        styled(r#"fill="red" style="width: 9px""#),
        (Some(RED), true)
    );
}

#[test]
fn wide_colors_become_the_nearest_ones_shown() {
    for (text, [red, green, blue, alpha]) in [
        ("color(srgb 1 0.5 0)", [255, 128, 0, 255]),
        ("color(srgb 100% 50% 0% / 50%)", [255, 128, 0, 128]),
        ("color(display-p3 1 1 1)", [255, 255, 255, 255]),
        ("color(display-p3 0 1 0 / 0.2)", [0, 255, 0, 51]),
        // Inside of both, so that all parts change.
        ("color(display-p3 0.5 0.4 0.3)", [132, 101, 73, 255]),
    ] {
        let color = Color::rgba(red, green, blue, alpha);
        assert_eq!(fill(text), Some(color), "{text}");
    }
}

#[test]
fn ancestors_are_looked_for_past_the_first_that_fits() {
    let content = r#"<style>.a > .b .c { fill: red } .a > .x .c { fill: blue }</style>
        <g class="a"><g class="b"><g class="b"><g>
            <rect class="c" width="50" height="50"/>
        </g></g></g></g>"#;
    assert_eq!(color_at(content, 10., 10.), Some(RED));
}

#[test]
fn children_inherit_and_the_nearest_declaration_wins() {
    let content = r#"<g fill="red" style="stroke: none">
        <rect width="20" height="20"/>
        <rect x="30" width="20" height="20" fill="lime"/>
        <rect x="60" width="20" height="20" fill="lime" style="fill: blue; "/>
        <g fill="lime"><rect y="30" width="20" height="20" fill="inherit"/></g>
    </g>"#;
    assert_eq!(
        colors_at(content, [(10., 10.), (40., 10.), (70., 10.), (10., 40.)]),
        [Some(RED), Some(LIME), Some(BLUE), Some(LIME)]
    );
}

#[test]
fn style_sheets_pick_by_type_class_id_and_ancestors() {
    let content = r##"
        <style><![CDATA[
            /* Later rules win when both are as specific. */
            rect { fill: blue }
            .a { fill: lime }
            .a { fill: red }
            #one, #none { fill: lime }
            g .b { fill: red }
            g > .c { fill: lime }
            rect.d.e { fill: red }
            .f { fill: red !important }
        ]]></style>
        <rect class="a" width="9" height="9"/>
        <rect id="one" class="a" x="10" width="9" height="9"/>
        <rect x="20" width="9" height="9"/>
        <g>
            <rect class="b" x="30" width="9" height="9"/>
            <g><rect class="c" x="40" width="9" height="9"/></g>
        </g>
        <rect class="c" x="50" width="9" height="9"/>
        <rect class="d  e" x="60" width="9" height="9"/>
        <rect class="d" x="70" width="9" height="9"/>
        <rect class="f" x="80" width="9" height="9" style="fill: lime"/>
        "##;
    let at = [5., 15., 25., 35., 45., 55., 65., 75., 85.].map(|x| (x, 5.));
    assert_eq!(
        colors_at(content, at),
        [RED, LIME, BLUE, RED, LIME, BLUE, RED, BLUE, RED].map(Some)
    );
    assert!(picture(content).skipped().is_empty());
}

#[test]
fn opacity_of_fill_stroke_and_element_multiply() {
    let content = r#"
        <rect width="20" height="20" fill="red" fill-opacity=".5" opacity="50%"/>
        <rect x="30" width="20" height="20" fill="red" opacity="0"/>
        <path d="M60 10h30" stroke="blue" stroke-width="4" stroke-opacity=".2"/>"#;
    assert_eq!(
        colors_at(content, [(10., 10.), (40., 10.), (70., 10.)]),
        [
            Some(Color::rgba(255, 0, 0, 64)),
            None,
            Some(Color::rgba(0, 0, 255, 51)),
        ]
    );
}

#[test]
fn lengths_have_units() {
    for (width, inside, outside) in [
        ("20", 19., 21.),
        ("20px", 19., 21.),
        ("20%", 19., 21.),
        ("1in", 95., 97.),
        ("12pt", 15., 17.),
        ("1pc", 15., 17.),
        ("1cm", 37., 39.),
        ("10mm", 37., 39.),
        ("2em", 39., 41.),
    ] {
        let content = format!(r#"<g font-size="20"><rect width="{width}" height="9"/></g>"#);
        assert_eq!(
            colors_at(&content, [(inside, 5.), (outside, 5.)]),
            [Some(Color::BLACK), None],
            "{width}"
        );
    }
}
