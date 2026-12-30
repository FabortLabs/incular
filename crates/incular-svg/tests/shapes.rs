//! Basic shapes, paths, strokes, groups and references.

use incular_core::Color;
use incular_svg::SvgFeature;

use super::support::{BLUE, LIME, RED, color_at, colors_at, commands, picture};

#[test]
fn every_basic_shape_is_drawn() {
    let gray = Some(Color::BLACK);
    let [inside, corner] = colors_at(
        r#"<rect x="10" y="10" width="40" height="20" rx="8"/>"#,
        [(30., 20.), (11., 11.)],
    );
    assert_eq!((inside, corner), (gray, None));
    let circle = r#"<circle cx="50" cy="50" r="10"/>"#;
    assert_eq!(colors_at(circle, [(57., 50.), (58., 58.)]), [gray, None]);
    let ellipse = r#"<ellipse cx="50" cy="50" rx="20" ry="5"/>"#;
    assert_eq!(colors_at(ellipse, [(65., 50.), (50., 60.)]), [gray, None]);
    let line = r#"<line x1="10" y1="10" x2="90" y2="10" stroke="red" stroke-width="4"/>"#;
    assert_eq!(colors_at(line, [(50., 11.), (50., 13.)]), [Some(RED), None]);
    let polygon = r#"<polygon points="10,10 90,10 10,90"/>"#;
    assert_eq!(colors_at(polygon, [(20., 20.), (80., 80.)]), [gray, None]);
    // A polyline is filled too, and its outline stays open.
    let polyline =
        r#"<polyline points="10 10 90 10 90 90" fill="none" stroke="blue" stroke-width="4"/>"#;
    assert_eq!(
        colors_at(polyline, [(90., 50.), (50., 50.)]),
        [Some(BLUE), None]
    );
    let path = r#"<path d="M10 10h80v80h-80z m20 20v40h40v-40z"/>"#;
    assert_eq!(colors_at(path, [(20., 20.), (50., 50.)]), [gray, None]);
}

#[test]
fn shapes_without_an_area_draw_nothing() {
    for content in [
        r#"<rect width="0" height="20"/>"#,
        r#"<rect width="20" height="-20"/>"#,
        r#"<circle r="0"/>"#,
        r#"<ellipse rx="0" ry="4"/>"#,
        "<path/>",
        r#"<path d=""/>"#,
        r#"<polygon points=""/>"#,
        r#"<g transform="scale(0)"><rect width="10" height="10"/></g>"#,
    ] {
        assert!(commands(&picture(content)).is_empty(), "{content}");
    }
}

#[test]
fn fill_rules_differ_where_an_outline_covers_itself_twice() {
    let path = |rule: &str| {
        format!(r#"<path d="M10 10h80v80h-80zM30 30h40v40h-40z" fill-rule="{rule}"/>"#)
    };
    assert_eq!(color_at(&path("nonzero"), 50., 50.), Some(Color::BLACK));
    assert_eq!(color_at(&path("evenodd"), 50., 50.), None);
}

#[test]
fn strokes_go_over_fills_unless_paint_order_says_otherwise() {
    let rect = |more: &str| {
        format!(
            r#"<rect x="20" y="20" width="60" height="60" fill="lime" stroke="red" stroke-width="20" {more}/>"#
        )
    };
    let at = [(25., 50.), (15., 50.), (50., 50.)];
    assert_eq!(colors_at(&rect(""), at), [Some(RED), Some(RED), Some(LIME)]);
    assert_eq!(
        colors_at(&rect(r#"paint-order="stroke""#), at),
        [Some(LIME), Some(RED), Some(LIME)]
    );
}

#[test]
fn dashes_leave_gaps() {
    let line =
        |more: &str| format!(r#"<path d="M0 50h100" stroke="red" stroke-width="4" {more}/>"#);
    let at = [(5., 50.), (15., 50.), (25., 50.)];
    let (on, off) = (Some(RED), None);
    assert_eq!(
        colors_at(&line(r#"stroke-dasharray="10""#), at),
        [on, off, on]
    );
    assert_eq!(
        colors_at(&line(r#"stroke-dasharray="10" stroke-dashoffset="10""#), at),
        [off, on, off]
    );
    // An odd number of lengths repeats: on for 5, 10 and 5, off for 5, 5 and 10.
    assert_eq!(
        colors_at(
            &line(r#"stroke-dasharray="5,5,10""#),
            [(7., 50.), (15., 50.), (35., 50.)]
        ),
        [off, on, off]
    );
    assert_eq!(
        colors_at(&line(r#"stroke-dasharray="none""#), at),
        [on, on, on]
    );
    assert_eq!(
        colors_at(&line(r#"stroke-dasharray="0 0""#), at),
        [on, on, on]
    );
    // `pathLength` says how long the path counts as.
    assert_eq!(
        colors_at(&line(r#"stroke-dasharray="1" pathLength="10""#), at),
        [on, off, on]
    );
}

#[test]
fn transforms_apply_from_left_to_right() {
    let rect =
        |transform: &str| format!(r#"<rect width="10" height="10" transform="{transform}"/>"#);
    let black = Some(Color::BLACK);
    let at = [(45., 25.), (25., 15.)];
    assert_eq!(
        colors_at(&rect("translate(40 20) scale(2)"), at),
        [black, None]
    );
    assert_eq!(
        colors_at(&rect("scale(2),translate(10,5)"), at),
        [None, black]
    );
    assert_eq!(color_at(&rect("rotate(90 50 50)"), 95., 5.), black);
    assert_eq!(color_at(&rect("matrix(1 0 0 1 70 70)"), 75., 75.), black);
    assert_eq!(color_at(&rect("skewX(45)"), 15., 9.), black);
}

#[test]
fn transforms_turn_about_their_origin() {
    // From the upper left quarter to the upper right one.
    let rect = |style: &str| {
        format!(
            r#"<rect x="10" y="10" width="20" height="20" style="transform: rotate(90deg); {style}"/>"#
        )
    };
    for origin in ["50px 50px", "50% 50%", "center", "center center"] {
        let content = rect(&format!("transform-origin: {origin}"));
        assert_eq!(color_at(&content, 80., 20.), Some(Color::BLACK), "{origin}");
    }
    let corner = rect("transform-origin: top right");
    assert_eq!(color_at(&corner, 180., 20.), None);
    assert_eq!(color_at(&corner, 80., -80.), None);
    // The box of the shape isn't worked out, and that is reported.
    let own_box = picture(&rect("transform-origin: center; transform-box: fill-box"));
    assert_eq!(own_box.skipped()[0].feature, SvgFeature::Value);
}

#[test]
fn use_draws_an_element_again_with_what_it_inherits() {
    let content = r##"
        <defs><rect id="box" width="20" height="20"/></defs>
        <use href="#box" fill="red"/>
        <use xlink:href="#box" x="40" y="40" fill="lime"/>
        <g fill="blue"><use href="#box" transform="translate(70 0)"/></g>
        <use href="#missing"/>"##;
    assert_eq!(
        colors_at(content, [(10., 10.), (50., 50.), (80., 10.), (30., 30.)]),
        [Some(RED), Some(LIME), Some(BLUE), None]
    );
}

#[test]
fn symbols_fit_their_view_box_in_the_size_of_use() {
    let content = r##"
        <symbol id="s" viewBox="0 0 10 10"><rect width="5" height="10" fill="red"/></symbol>
        <use href="#s" x="20" y="20" width="40" height="40"/>"##;
    assert_eq!(
        colors_at(content, [(30., 55.), (50., 30.), (5., 5.)]),
        [Some(RED), None, None]
    );
}

#[test]
fn nested_pictures_cut_off_what_sticks_out() {
    let nested = |more: &str| {
        format!(
            r#"<svg x="10" y="10" width="30" height="30" {more}><rect width="90" height="90"/></svg>"#
        )
    };
    let at = [(20., 20.), (60., 60.), (5., 5.)];
    let black = Some(Color::BLACK);
    assert_eq!(colors_at(&nested(""), at), [black, None, None]);
    assert_eq!(
        colors_at(&nested(r#"overflow="visible""#), at),
        [black, black, None]
    );
}

#[test]
fn hidden_parts_are_left_out() {
    let content = r#"
        <rect width="20" height="20" display="none"/>
        <g visibility="hidden">
            <rect x="30" width="20" height="20"/>
            <rect x="60" width="20" height="20" visibility="visible"/>
        </g>"#;
    assert_eq!(
        colors_at(content, [(10., 10.), (40., 10.), (70., 10.)]),
        [None, None, Some(Color::BLACK)]
    );
}

#[test]
fn switch_draws_its_first_child_without_conditions() {
    let content = r#"<switch>
        <rect width="50" height="50" systemLanguage="xx" fill="red"/>
        <rect width="50" height="50" fill="lime"/>
        <rect width="50" height="50" fill="blue"/>
    </switch>"#;
    assert_eq!(color_at(content, 10., 10.), Some(LIME));
}
