//! Shared parsing for public route information and platform navigation messages.

use super::router::RouteInformation;
use serde_json::Value;
use std::collections::HashMap;

pub(super) fn parse(input: &str, state: Option<Value>) -> RouteInformation {
    let network_path = input.starts_with("//");
    let absolute_input = if network_path {
        format!("http:{input}")
    } else {
        input.to_owned()
    };
    let parsed = url::Url::parse(&absolute_input).ok();
    let serialized = match parsed.as_ref() {
        Some(parsed) => {
            let start = if network_path { "http:".len() } else { 0 };
            let mut serialized = parsed.as_str()[start..].to_owned();
            // WHATWG URLs add a root slash for a bare authority. Dart Uri
            // retains the empty original path while its legacy view uses "/".
            if parsed.path() == "/"
                && let Some((_, authority)) = absolute_input.split_once("://")
                && !authority
                    .split(['?', '#'])
                    .next()
                    .unwrap_or("")
                    .contains('/')
            {
                serialized.remove(parsed[..url::Position::BeforePath].len() - start);
            }
            serialized
        }
        None => input.to_owned(),
    };
    let uri = normalize_percent_escapes(&serialized);
    let (path, query, fragment) = if let Some(parsed) = parsed.as_ref() {
        (parsed.path(), parsed.query(), parsed.fragment())
    } else {
        let (before_fragment, fragment) = uri
            .split_once('#')
            .map_or((&*uri, None), |(a, b)| (a, Some(b)));
        let (path, query) = before_fragment
            .split_once('?')
            .map_or((before_fragment, None), |(a, b)| (a, Some(b)));
        (path, query, fragment)
    };

    let mut location = if path.is_empty() {
        "/".to_owned()
    } else {
        percent_encoding::percent_decode_str(path)
            .decode_utf8_lossy()
            .into_owned()
    };
    if let Some(query) = query {
        // Dart Uri.queryParametersAll groups repeats in first-key order.
        // Building the legacy Uri uses form encoding for spaces, then
        // decodes percent escapes but not the literal query plus sign.
        let mut groups: Vec<(std::borrow::Cow<'_, str>, Vec<std::borrow::Cow<'_, str>>)> =
            Vec::new();
        let mut key_index = HashMap::new();
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            let index = *key_index.entry(key.clone()).or_insert_with(|| {
                groups.push((key, Vec::new()));
                groups.len() - 1
            });
            groups[index].1.push(value);
        }
        let mut separator = '?';
        for (key, values) in groups {
            for value in values {
                location.push(separator);
                separator = '&';
                append_legacy_query_part(&mut location, &key);
                if !value.is_empty() {
                    location.push('=');
                    append_legacy_query_part(&mut location, &value);
                }
            }
        }
    }
    if let Some(fragment) = fragment.filter(|fragment| !fragment.is_empty()) {
        location.push('#');
        location.push_str(&percent_encoding::percent_decode_str(fragment).decode_utf8_lossy());
    }
    RouteInformation::from_platform_uri(uri, location, state)
}

fn append_legacy_query_part(location: &mut String, part: &str) {
    location.extend(
        part.chars()
            .map(|character| if character == ' ' { '+' } else { character }),
    );
}

fn normalize_percent_escapes(value: &str) -> String {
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
            if !first.is_ascii() || first <= b' ' || first == b'%' {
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

/// Dart's platform-history equivalence ignores authority and scheme, then
/// compares the encoded path and fragment and the decoded query multiset.
pub(super) fn same_history_location(left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    let (left_path, left_query, left_fragment) = history_components(left);
    let (right_path, right_query, right_fragment) = history_components(right);
    if left_path != right_path || left_fragment != right_fragment {
        return false;
    }
    if left_query == right_query {
        return true;
    }
    fn query_entries(query: &str) -> Vec<(std::borrow::Cow<'_, str>, std::borrow::Cow<'_, str>)> {
        let mut entries: Vec<_> = url::form_urlencoded::parse(query.as_bytes()).collect();
        entries.sort_unstable();
        entries
    }
    query_entries(left_query) == query_entries(right_query)
}

fn history_components(uri: &str) -> (&str, &str, &str) {
    let (before_fragment, fragment) = uri.split_once('#').unwrap_or((uri, ""));
    let (before_query, query) = before_fragment
        .split_once('?')
        .unwrap_or((before_fragment, ""));
    let without_scheme = before_query
        .split_once(':')
        .filter(|(scheme, _)| {
            let mut chars = scheme.bytes();
            chars
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic())
                && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'))
        })
        .map_or(before_query, |(_, rest)| rest);
    let path = without_scheme
        .strip_prefix("//")
        .map_or(without_scheme, |authority_and_path| {
            authority_and_path
                .find('/')
                .map_or("", |start| &authority_and_path[start..])
        });
    (path, query, fragment)
}
