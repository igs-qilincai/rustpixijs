// Ported from PixiJS v8.24.0 src/assets/utils and src/utils/network/getResolutionOfUrl.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::borrow::Cow;

use super::path;

/// Expands `{a,b}` groups: `image@{1,2}x.png` stands for two URLs.
pub fn string_variations(text: &str) -> Vec<String> {
    let mut groups = Vec::new();
    let mut rest = 0;
    while let Some(start) = text[rest..].find('{').map(|at| rest + at) {
        let Some(end) = text[start..].find('}').map(|at| start + at) else {
            break;
        };
        groups.push((start, end));
        rest = end + 1;
    }
    let mut variations = vec![String::new()];
    let mut done = 0;
    for (start, end) in groups {
        let options = text[start + 1..end].split(',');
        // A few groups can stand for more URLs than there is memory.
        if variations.len().saturating_mul(options.clone().count()) > MAX_VARIATIONS {
            log::warn!("[Assets] too many variations in {}", shorten(text));
            return vec![text.to_owned()];
        }
        variations = variations
            .iter()
            .flat_map(|prefix| {
                options
                    .clone()
                    .map(move |option| format!("{prefix}{}{option}", &text[done..start]))
            })
            .collect();
        done = end + 1;
    }
    for variation in &mut variations {
        variation.push_str(&text[done..]);
    }
    variations
}

const MAX_VARIATIONS: usize = 4096;

/// Appends the query of `source` to `target`.
pub fn copy_search_params(target: String, source: &str) -> String {
    match source.split('?').nth(1) {
        Some(query) if !query.is_empty() => format!("{target}?{query}"),
        _ => target,
    }
}

/// Whether this is a `data:` URL of one of the types.
pub fn is_data_url_of(url: &str, mimes: &[&str]) -> bool {
    url.strip_prefix("data:")
        .is_some_and(|rest| mimes.iter().any(|mime| rest.starts_with(mime)))
}

pub(super) fn is_font(url: &str) -> bool {
    is_data_url_of(url, &["font/ttf", "font/otf", "font/woff", "font/woff2"])
        || has_extension(url, &[".ttf", ".otf", ".woff", ".woff2"])
}

/// Whether the path in a URL ends with one of the extensions, which are lower case and have a dot.
pub fn has_extension(url: &str, extensions: &[&str]) -> bool {
    // Nothing but a data URL gets this long, and it has no extension.
    if url.starts_with("data:") {
        return false;
    }
    let extension = path::extname(url).to_ascii_lowercase();
    extensions.contains(&&*extension)
}

/// The text after the last dot, without query and hash. The whole URL if there is no dot.
pub(super) fn url_extension(url: &str) -> &str {
    let last = url.rsplit('.').next().unwrap_or_default();
    last.split(['?', '#']).next().unwrap_or_default()
}

/// The number in `@2x`.
pub(super) fn retina_prefix(url: &str) -> Option<f64> {
    if url.starts_with("data:") {
        return None;
    }
    url.match_indices('@').find_map(|(at, _)| {
        let rest = &url[at + 1..];
        let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.')?;
        (end > 0 && rest[end..].starts_with('x')).then(|| parse_float(&rest[..end]))?
    })
}

/// The resolution that a file name such as `image@2x.png` states.
pub fn resolution_of_url(url: &str) -> Option<f64> {
    retina_prefix(url)
}

/// Reads the number at the start of a text, as `parseFloat` does.
pub(super) fn parse_float(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let mut end = 0;
    let mut has_dot = false;
    let mut has_digit = false;
    for (at, c) in text.char_indices() {
        match c {
            '0'..='9' => has_digit = true,
            '.' if !has_dot => has_dot = true,
            '+' | '-' if at == 0 => {}
            _ => break,
        }
        end = at + 1;
    }
    if !has_digit {
        return None;
    }
    let mantissa = &text[..end];
    if let Some(exponent) = text[end..].strip_prefix(['e', 'E']) {
        let digits = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        let count = digits.bytes().take_while(u8::is_ascii_digit).count();
        if count > 0 {
            let length = end + 1 + (exponent.len() - digits.len()) + count;
            return text[..length].parse().ok();
        }
    }
    mantissa.parse().ok()
}

/// `encodeURIComponent`
pub(super) fn encode_component(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Replaces `%20` and the like. Anything that is no valid escape stays.
pub(super) fn percent_decode(text: &str) -> Cow<'_, [u8]> {
    if !text.contains('%') {
        return Cow::Borrowed(text.as_bytes());
    }
    let bytes = text.as_bytes();
    let digit = |at: usize| bytes.get(at).and_then(|c| char::from(*c).to_digit(16));
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        match (byte, digit(at + 1), digit(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                decoded.push((high * 16 + low) as u8);
                at += 3;
            }
            _ => {
                decoded.push(byte);
                at += 1;
            }
        }
    }
    Cow::Owned(decoded)
}

/// The content of a `data:` URL. `None` if it is malformed.
pub(super) fn decode_data_url(url: &str) -> Option<Vec<u8>> {
    let (header, body) = path::strip_prefix_ignoring_case(url, "data:")?.split_once(',')?;
    // Like for any other URL, a hash starts the fragment.
    let body = percent_decode(body.split('#').next().unwrap_or_default());
    let is_base64 = header
        .rsplit(';')
        .next()
        .is_some_and(|last| header.contains(';') && last.trim().eq_ignore_ascii_case("base64"));
    if is_base64 {
        decode_base64(&body)
    } else {
        Some(body.into_owned())
    }
}

/// Decodes as browsers do: white space is ignored and padding optional.
fn decode_base64(text: &[u8]) -> Option<Vec<u8>> {
    let mut decoded = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count, mut padding) = (0u32, 0u32, 0u32);
    for &c in text {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                padding += 1;
                continue;
            }
            c if c.is_ascii_whitespace() => continue,
            _ => return None,
        };
        if padding > 0 {
            return None;
        }
        bits = bits << 6 | u32::from(value);
        count += 1;
        if count == 4 {
            decoded.extend_from_slice(&bits.to_be_bytes()[1..]);
            (bits, count) = (0, 0);
        }
    }
    if padding > 0 && count + padding != 4 {
        return None;
    }
    match count {
        0 => {}
        2 => decoded.push((bits >> 4) as u8),
        3 => decoded.extend_from_slice(&((bits >> 2) as u16).to_be_bytes()),
        _ => return None,
    }
    Some(decoded)
}

/// A URL for messages and labels. Data URLs can be megabytes long.
pub(super) fn shorten(url: &str) -> Cow<'_, str> {
    const LENGTH: usize = 200;
    match url.char_indices().nth(LENGTH) {
        Some((end, _)) => Cow::Owned(format!("{}…", &url[..end])),
        None => Cow::Borrowed(url),
    }
}
