//! CSS colors.

use incular_core::Color;
use incular_rendering::SvgNumbers;

/// A color, or `None` when `text` isn't one. `currentColor` is not read
/// here, since it depends on the element.
pub(crate) fn color(text: &str) -> Option<Color> {
    let text = text.trim();
    if let Some(digits) = text.strip_prefix('#') {
        return hex(digits);
    }
    if let Some((name, arguments)) = text.split_once('(') {
        if name.eq_ignore_ascii_case("color") {
            return in_space(arguments.strip_suffix(')')?);
        }
        return function(name.trim_end(), arguments.strip_suffix(')')?);
    }
    named(text)
}

fn hex(digits: &str) -> Option<Color> {
    let mut nibbles = [0_u8; 8];
    if digits.len() > 8 {
        return None;
    }
    for (nibble, digit) in nibbles.iter_mut().zip(digits.chars()) {
        *nibble = u8::try_from(digit.to_digit(16)?).ok()?;
    }
    let short = |index: usize| nibbles[index] * 17;
    let long = |index: usize| nibbles[index * 2] * 16 + nibbles[index * 2 + 1];
    Some(match digits.len() {
        3 => Color::rgba(short(0), short(1), short(2), 255),
        4 => Color::rgba(short(0), short(1), short(2), short(3)),
        6 => Color::rgba(long(0), long(1), long(2), 255),
        8 => Color::rgba(long(0), long(1), long(2), long(3)),
        _ => return None,
    })
}

fn function(name: &str, arguments: &str) -> Option<Color> {
    let mut reader = SvgNumbers::new(arguments);
    let mut values = [(0., false); 4];
    let mut count = 0;
    while count < 4 && reader.has_number() {
        let value = reader.number()?;
        let percent = reader.take(b'%');
        let value = match reader.letters() {
            "" | "deg" => value,
            "rad" => value.to_degrees(),
            "turn" => value * 360.,
            _ => return None,
        };
        values[count] = (value, percent);
        count += 1;
        // The modern form sets the alpha apart: `rgb(0 0 0 / 50%)`.
        reader.skip_spaces();
        reader.take(b'/');
    }
    reader.skip_spaces();
    if count < 3 || !reader.rest().is_empty() {
        return None;
    }
    let share = |(value, percent): (f64, bool)| {
        let value = if percent { value / 100. } else { value };
        value.clamp(0., 1.)
    };
    let alpha = if count == 4 { share(values[3]) } else { 1. };
    match name.to_ascii_lowercase().as_str() {
        "rgb" | "rgba" => {
            let channel = |(value, percent): (f64, bool)| {
                let value = if percent { value * 255. / 100. } else { value };
                value.clamp(0., 255.).round() as u8
            };
            Some(Color::rgba(
                channel(values[0]),
                channel(values[1]),
                channel(values[2]),
                (alpha * 255.).round() as u8,
            ))
        }
        "hsl" | "hsla" => {
            // Saturation and lightness are percentages, with or without `%`.
            let hue = values[0].0.rem_euclid(360.);
            let part = |(value, _): (f64, bool)| value / 100.;
            Some(Color::from_ahsl(
                alpha,
                hue,
                part(values[1]),
                part(values[2]),
            ))
        }
        _ => None,
    }
}

/// `color(srgb 1 0 0)` and `color(display-p3 1 0 0 / 50%)`, which design
/// tools write for screens that show more colors.
fn in_space(arguments: &str) -> Option<Color> {
    let (space, rest) = arguments
        .trim_start()
        .split_once(|character: char| character.is_ascii_whitespace())?;
    let mut reader = SvgNumbers::new(rest);
    let mut parts = [0., 0., 0., 1.];
    for (at, part) in parts.iter_mut().enumerate() {
        reader.skip_spaces();
        if at == 3 && !reader.take(b'/') {
            break;
        }
        let value = reader.number()?;
        *part = if reader.take(b'%') {
            value / 100.
        } else {
            value
        };
    }
    reader.skip_spaces();
    if !reader.rest().is_empty() {
        return None;
    }
    let [red, green, blue, alpha] = parts;
    let [red, green, blue] = match space {
        "srgb" => [red, green, blue],
        "display-p3" => {
            // Both encode light the same way and differ in their primaries.
            let [r, g, b] = [red, green, blue].map(|part| {
                let part: f64 = part.clamp(0., 1.);
                if part <= 0.04045 {
                    part / 12.92
                } else {
                    ((part + 0.055) / 1.055).powf(2.4)
                }
            });
            [
                1.224_940 * r - 0.224_940 * g,
                -0.042_057 * r + 1.042_057 * g,
                -0.019_638 * r - 0.078_636 * g + 1.098_274 * b,
            ]
            .map(|light: f64| {
                if light <= 0.003_130_8 {
                    light * 12.92
                } else {
                    1.055 * light.powf(1. / 2.4) - 0.055
                }
            })
        }
        _ => return None,
    };
    let byte = |part: f64| (part.clamp(0., 1.) * 255.).round() as u8;
    Some(Color::rgba(byte(red), byte(green), byte(blue), byte(alpha)))
}

fn named(name: &str) -> Option<Color> {
    let name = name.to_ascii_lowercase();
    if name == "transparent" {
        return Some(Color::TRANSPARENT);
    }
    let index = NAMES
        .binary_search_by_key(&name.as_str(), |(name, _)| name)
        .ok()?;
    Some(Color::from_argb32(0xff00_0000 | NAMES[index].1))
}

/// The colors CSS names, in alphabetical order.
#[rustfmt::skip]
const NAMES: [(&str, u32); 148] = [
    ("aliceblue", 0xf0f8ff), ("antiquewhite", 0xfaebd7), ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4), ("azure", 0xf0ffff), ("beige", 0xf5f5dc), ("bisque", 0xffe4c4),
    ("black", 0x000000), ("blanchedalmond", 0xffebcd), ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2), ("brown", 0xa52a2a), ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0), ("chartreuse", 0x7fff00), ("chocolate", 0xd2691e),
    ("coral", 0xff7f50), ("cornflowerblue", 0x6495ed), ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c), ("cyan", 0x00ffff), ("darkblue", 0x00008b), ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b), ("darkgray", 0xa9a9a9), ("darkgreen", 0x006400),
    ("darkgrey", 0xa9a9a9), ("darkkhaki", 0xbdb76b), ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f), ("darkorange", 0xff8c00), ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000), ("darksalmon", 0xe9967a), ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b), ("darkslategray", 0x2f4f4f), ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1), ("darkviolet", 0x9400d3), ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff), ("dimgray", 0x696969), ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff), ("firebrick", 0xb22222), ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22), ("fuchsia", 0xff00ff), ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff), ("gold", 0xffd700), ("goldenrod", 0xdaa520), ("gray", 0x808080),
    ("green", 0x008000), ("greenyellow", 0xadff2f), ("grey", 0x808080), ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4), ("indianred", 0xcd5c5c), ("indigo", 0x4b0082), ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c), ("lavender", 0xe6e6fa), ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00), ("lemonchiffon", 0xfffacd), ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080), ("lightcyan", 0xe0ffff), ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3), ("lightgreen", 0x90ee90), ("lightgrey", 0xd3d3d3),
    ("lightpink", 0xffb6c1), ("lightsalmon", 0xffa07a), ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa), ("lightslategray", 0x778899), ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de), ("lightyellow", 0xffffe0), ("lime", 0x00ff00),
    ("limegreen", 0x32cd32), ("linen", 0xfaf0e6), ("magenta", 0xff00ff), ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa), ("mediumblue", 0x0000cd), ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db), ("mediumseagreen", 0x3cb371), ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a), ("mediumturquoise", 0x48d1cc), ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970), ("mintcream", 0xf5fffa), ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5), ("navajowhite", 0xffdead), ("navy", 0x000080), ("oldlace", 0xfdf5e6),
    ("olive", 0x808000), ("olivedrab", 0x6b8e23), ("orange", 0xffa500), ("orangered", 0xff4500),
    ("orchid", 0xda70d6), ("palegoldenrod", 0xeee8aa), ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee), ("palevioletred", 0xdb7093), ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9), ("peru", 0xcd853f), ("pink", 0xffc0cb), ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6), ("purple", 0x800080), ("rebeccapurple", 0x663399), ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f), ("royalblue", 0x4169e1), ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072), ("sandybrown", 0xf4a460), ("seagreen", 0x2e8b57), ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d), ("silver", 0xc0c0c0), ("skyblue", 0x87ceeb), ("slateblue", 0x6a5acd),
    ("slategray", 0x708090), ("slategrey", 0x708090), ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f), ("steelblue", 0x4682b4), ("tan", 0xd2b48c), ("teal", 0x008080),
    ("thistle", 0xd8bfd8), ("tomato", 0xff6347), ("turquoise", 0x40e0d0), ("violet", 0xee82ee),
    ("wheat", 0xf5deb3), ("white", 0xffffff), ("whitesmoke", 0xf5f5f5), ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];
