//! Paths and URLs as PixiJS treats them, independent of the platform.

// Ported from PixiJS v8.24.0 src/utils/path.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::borrow::Cow;

fn remove_url_params(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or_default()
}

/// Resolves `.` and `..` and drops empty segments. Nothing leads above the start.
fn normalize_segments(path: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            _ => segments.push(segment),
        }
    }
    segments.join("/")
}

/// Replaces backslashes.
pub fn to_posix(path: &str) -> Cow<'_, str> {
    if path.contains('\\') {
        Cow::Owned(path.replace('\\', "/"))
    } else {
        Cow::Borrowed(path)
    }
}

/// Whether the path starts with `http:` or `https:`.
pub fn is_url(path: &str) -> bool {
    path.starts_with("http:") || path.starts_with("https:")
}

/// The text before the first colon, if it is one of the characters that can end a protocol.
fn protocol_end(path: &str) -> Option<usize> {
    match path.find(['/', ':']) {
        Some(at) if at > 0 && path[at..].starts_with(':') => Some(at),
        _ => None,
    }
}

/// Whether the path is a complete `data:` URL.
pub fn is_data_url(path: &str) -> bool {
    let Some(rest) = strip_prefix_ignoring_case(path, "data:") else {
        return false;
    };
    // The header has no comma, because no character allowed in it is one.
    let Some((header, body)) = rest.split_once(',') else {
        return false;
    };
    let is_name = |c: char| c.is_ascii_alphanumeric() || "-.!#$%*+{}|~`".contains(c);
    let is_value = |c: char| is_name(c) || "()_".contains(c);
    let header = match header.len().checked_sub(";base64".len()) {
        Some(at) if header.is_char_boundary(at) && header[at..].eq_ignore_ascii_case(";base64") => {
            &header[..at]
        }
        _ => header,
    };
    let mut parts = header.split(';');
    let mime = parts.next().unwrap_or_default();
    let header_fits = if header.is_empty() {
        true
    } else {
        mime.split_once('/').is_some_and(|(kind, subtype)| {
            !kind.is_empty()
                && kind.chars().all(|c| c.is_ascii_alphabetic())
                && !subtype.is_empty()
                && subtype
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-+.".contains(c))
        }) && parts.all(|parameter| {
            parameter.split_once('=').is_some_and(|(name, value)| {
                !name.is_empty()
                    && name.chars().all(is_name)
                    && !value.is_empty()
                    && value.chars().all(is_value)
            })
        })
    };
    header_fits
        && body.chars().all(|c| {
            c.is_ascii_alphanumeric() || "!$&',()*+;=-._~:@/?%<>".contains(c) || c.is_whitespace()
        })
}

pub fn is_blob_url(path: &str) -> bool {
    path.starts_with("blob:")
}

pub(super) fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let start = text.get(..prefix.len())?;
    start
        .eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// Whether the path starts with a protocol or a drive letter.
pub fn has_protocol(path: &str) -> bool {
    protocol_end(&to_posix(path)).is_some()
}

/// The protocol with its slashes, for example `https://` or `C:/`. Empty if there is none.
pub fn protocol(path: &str) -> String {
    let path = to_posix(path);
    protocol_of(&path).to_owned()
}

fn protocol_of(path: &str) -> &str {
    if path.starts_with("file:///") {
        return &path[..8];
    }
    let Some(end) = protocol_end(path) else {
        return "";
    };
    let slashes = path[end + 1..]
        .bytes()
        .take(2)
        .take_while(|c| *c == b'/')
        .count();
    &path[..end + 1 + slashes]
}

/// Gives a URL that starts with `//` the protocol of `base`, or else that of `page`.
fn add_protocol<'a>(url: &'a str, base: &str, page: &str) -> Cow<'a, str> {
    let is_relative = url
        .strip_prefix("//")
        .is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'));
    if !is_relative {
        return Cow::Borrowed(url);
    }
    let find = |text: &str| {
        protocol_end(text)
            .filter(|end| text[end + 1..].starts_with("//"))
            .map(|end| text[..=end].to_owned())
    };
    match find(base).or_else(|| find(page)) {
        Some(protocol) => Cow::Owned(protocol + url),
        None => Cow::Borrowed(url),
    }
}

/// Makes a URL absolute. `base` and `root` are what relative paths and paths that start with a slash
/// refer to; without them it is `page`, the address of the application.
pub fn to_absolute(url: &str, base: Option<&str>, root: Option<&str>, page: &str) -> String {
    if strip_prefix_ignoring_case(url, "data:").is_some() && is_data_url(url) || is_blob_url(url) {
        return url.to_owned();
    }
    let base = to_posix(base.unwrap_or(page));
    let base = remove_url_params(&base);
    let url = to_posix(url);
    let url = add_protocol(&url, base, page);
    if let Some(rest) = url.strip_prefix('/') {
        let root = match root {
            Some(root) => to_posix(root).into_owned(),
            None => rootname(&add_protocol(base, "", page)),
        };
        let root = remove_url_params(&root);
        return join(&[&add_protocol(root, base, page), rest]);
    }
    if is_absolute(&url) {
        url.into_owned()
    } else {
        join(&[&add_protocol(base, "", page), &url])
    }
}

/// Resolves `.`, `..` and repeated slashes.
pub fn normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    if is_data_url(path) || is_blob_url(path) {
        return path.to_owned();
    }
    let path = to_posix(path);
    let mut protocol = String::new();
    let is_absolute = path.starts_with('/');
    let mut rest = &*path;
    if has_protocol(&path) {
        protocol = rootname(&path);
        rest = path.get(protocol.len()..).unwrap_or_default();
    }
    let mut result = normalize_segments(rest);
    if !result.is_empty() && rest.ends_with('/') {
        result.push('/');
    }
    if is_absolute {
        format!("/{result}")
    } else {
        protocol + &result
    }
}

pub fn is_absolute(path: &str) -> bool {
    path.starts_with(['/', '\\']) || has_protocol(path)
}

/// Joins paths. A path that ends with an HTML file stands for the directory of the file.
pub fn join(segments: &[&str]) -> String {
    let mut joined = String::new();
    let mut previous = "";
    for segment in segments {
        if !segment.is_empty() {
            if !joined.is_empty() {
                let is_page = extname(previous).eq_ignore_ascii_case(".html");
                joined.push_str(if is_page { "/../" } else { "/" });
            }
            joined.push_str(segment);
        }
        previous = segment;
    }
    normalize(&joined)
}

/// The path without its last segment.
pub fn dirname(path: &str) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    let path = to_posix(path);
    let has_root = path.starts_with('/');
    let protocol = protocol_of(&path);
    let rest = &path[protocol.len()..];
    // The first character never counts as a separator, so that the root stays.
    let trimmed = rest.trim_end_matches('/');
    let end = trimmed.rfind('/').filter(|end| *end >= 1);
    match end {
        None if has_root => "/".to_owned(),
        None if is_url(&path) => path.into_owned(),
        None => protocol.to_owned(),
        Some(1) if has_root => "//".to_owned(),
        Some(end) => format!("{protocol}{}", &rest[..end]),
    }
}

/// The protocol and host, the drive, or a slash. Empty for relative paths.
pub fn rootname(path: &str) -> String {
    let path = to_posix(path);
    let root = if path.starts_with('/') {
        "/"
    } else {
        protocol_of(&path)
    };
    if !is_url(&path) {
        return root.to_owned();
    }
    let host = match path[root.len()..].find('/') {
        Some(at) => &path[..root.len() + at],
        None => &path,
    };
    if host.ends_with('/') {
        host.to_owned()
    } else {
        format!("{host}/")
    }
}

/// The last segment without query and hash.
pub fn basename(path: &str) -> String {
    let path = to_posix(path);
    last_segment(remove_url_params(&path)).to_owned()
}

/// Like [`basename`], without `extension` at its end.
pub fn basename_without(path: &str, extension: &str) -> String {
    let name = basename(path);
    match name.strip_suffix(extension) {
        Some(stem) if !stem.is_empty() => stem.to_owned(),
        _ => name,
    }
}

fn last_segment(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    path.rsplit('/').next().unwrap_or_default()
}

/// The extension with its dot, or nothing. Names that start with their only dot have none.
pub fn extname(path: &str) -> String {
    let path = to_posix(path);
    split_extension(last_segment(remove_url_params(&path)))
        .1
        .to_owned()
}

fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(at) if at > 0 && name != ".." => name.split_at(at),
        _ => (name, ""),
    }
}

/// The parts of a path, see [`parse`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedPath {
    pub root: String,
    pub dir: String,
    /// The last segment.
    pub base: String,
    /// The extension with its dot.
    pub ext: String,
    /// The last segment without the extension.
    pub name: String,
}

/// Takes a path apart.
pub fn parse(path: &str) -> ParsedPath {
    if path.is_empty() {
        return ParsedPath::default();
    }
    let path = to_posix(path);
    let path = remove_url_params(&path);
    let base = last_segment(path);
    let (name, ext) = split_extension(base);
    ParsedPath {
        root: rootname(path),
        dir: dirname(path),
        base: base.to_owned(),
        ext: ext.to_owned(),
        name: name.to_owned(),
    }
}
