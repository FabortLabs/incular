//! Shared URI percent-escape canonicalization for Flutter-compatible paths.

pub(crate) fn normalize_percent_escapes(
    value: &str,
    escape_raw_ascii: impl Fn(u8) -> bool,
) -> String {
    fn hex(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut result = Vec::with_capacity(value.len());
    let mut bytes = value.as_bytes();
    while let Some((&first, rest)) = bytes.split_first() {
        if first == b'%'
            && let [high, low, tail @ ..] = rest
            && let (Some(high), Some(low)) = (hex(*high), hex(*low))
        {
            let decoded = high * 16 + low;
            if decoded.is_ascii_alphanumeric() || matches!(decoded, b'-' | b'.' | b'_' | b'~') {
                result.push(decoded);
            } else {
                result.extend_from_slice(&[b'%', HEX[high as usize], HEX[low as usize]]);
            }
            bytes = tail;
        } else {
            if !first.is_ascii() || first == b'%' || escape_raw_ascii(first) {
                result.extend_from_slice(&[
                    b'%',
                    HEX[(first >> 4) as usize],
                    HEX[(first & 15) as usize],
                ]);
            } else {
                result.push(first);
            }
            bytes = rest;
        }
    }
    String::from_utf8(result).expect("URI serialization is ASCII")
}
