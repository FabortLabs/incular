//! What is a picture and what is a mistake.

use incular_svg::{SvgError, SvgPicture};

fn error(source: &str) -> SvgError {
    SvgPicture::parse(source).expect_err(source)
}

#[test]
fn files_start_in_many_ways() {
    for source in [
        "<svg/>",
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg></svg>\n",
        r#"<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/x.dtd"><svg/>"#,
        "<!-- made by hand -- almost --><svg viewBox='0 0 1 1'/>",
        r#"<svg:svg xmlns:svg="http://www.w3.org/2000/svg"><svg:g/></svg:svg>"#,
    ] {
        assert!(SvgPicture::parse(source).is_ok(), "{source}");
    }
}

#[test]
fn prefixed_elements_are_drawn() {
    let picture = SvgPicture::parse(
        r#"<s:svg xmlns:s="http://www.w3.org/2000/svg"><s:rect width="9" height="9"/></s:svg>"#,
    )
    .unwrap();
    assert!(!picture.draw(1., Default::default()).is_empty());
}

#[test]
fn mistakes_say_what_and_where() {
    assert_eq!(
        error("<html></html>"),
        SvgError::NotSvg {
            root: "html".into()
        }
    );
    for source in [
        "",
        "just text",
        "<svg>",
        "<svg><g></svg>",
        "<svg></g></svg>",
        "<svg a=1/>",
        "<svg a='1/>",
        "<svg",
        "<svg/><svg/>",
    ] {
        assert!(matches!(error(source), SvgError::Syntax { .. }), "{source}");
    }
    let SvgError::Syntax { line, .. } = error("<svg>\n<g>\n</a>\n</svg>") else {
        panic!("a mistake");
    };
    assert_eq!(line, 3);
    assert!(
        error("<svg>\n<g>\n</a>\n</svg>")
            .to_string()
            .contains("on line 3")
    );
}

#[test]
fn bytes_that_are_no_text_are_told_apart() {
    assert_eq!(
        SvgPicture::from_bytes(&[0x1f, 0x8b, 8, 0]).unwrap_err(),
        SvgError::Compressed
    );
    assert_eq!(
        SvgPicture::from_bytes(b"<svg>\xff</svg>").unwrap_err(),
        SvgError::NotText
    );
}

#[test]
fn entities_stand_for_characters() {
    let title = |text: &str| {
        let picture = SvgPicture::parse(&format!("<svg><title>{text}</title></svg>")).unwrap();
        picture.title().map(str::to_owned)
    };
    assert_eq!(
        title("Salt &amp; &#112;epper &#x2764;").as_deref(),
        Some("Salt & pepper ❤")
    );
    assert_eq!(title("<![CDATA[a < b]]>").as_deref(), Some("a < b"));
    assert_eq!(title("  "), None);
}
