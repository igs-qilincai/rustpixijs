use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use super::pool::Pool;
use super::{AssetLimits, Bytes, DecodeOptions, Platform};
use crate::assets::image::{self, ImageData};
#[cfg(feature = "svg")]
use crate::assets::svg;
use crate::assets::url::{percent_decode, shorten};
use crate::assets::{AssetError, ImageFormat, LocalFuture, SvgOptions, path, woff};

/// Small files can take hours to draw, for instance with masks in masks.
#[cfg(feature = "svg")]
const SVG_TIME: Duration = Duration::from_secs(10);

/// Reads files from disk and decodes them on other threads.
#[derive(Default)]
pub struct NativePlatform {
    root: Option<PathBuf>,
    mounts: Vec<(String, PathBuf)>,
    pool: Pool,
}

impl NativePlatform {
    /// Relative paths refer to the working directory.
    pub fn new() -> Self {
        Self::default()
    }

    /// Relative paths refer to `directory`. This does not lock anything in: `../`, absolute paths,
    /// `file://` URLs and symbolic links lead out of it, also those in files, such as the image of a
    /// spritesheet. Files that are not trusted must not be loaded with this platform.
    pub fn with_root(directory: impl Into<PathBuf>) -> Self {
        Self {
            root: Some(directory.into()),
            ..Self::default()
        }
    }

    /// Reads URLs that start with `prefix` from a directory. Without this, web addresses cannot be loaded,
    /// because this platform does not download files.
    ///
    /// Such URLs cannot leave the directory with `..`, but symbolic links in it are followed, and everything
    /// that is no web address is read from the disk as without mounts.
    pub fn mount(mut self, prefix: impl Into<String>, directory: impl Into<PathBuf>) -> Self {
        self.mounts.push((prefix.into(), directory.into()));
        // The most specific one counts.
        self.mounts
            .sort_by_key(|(prefix, _)| std::cmp::Reverse(prefix.len()));
        self
    }

    /// Where the file may be. A name can contain characters that have a meaning in URLs, so it is tried as
    /// it is first.
    fn candidates(&self, url: &str) -> Result<Vec<PathBuf>, AssetError> {
        let mounted = self
            .mounts
            .iter()
            .find_map(|(prefix, directory)| Some((url.strip_prefix(prefix.as_str())?, directory)));
        let (name, directory) = match mounted {
            Some((name, directory)) => (name.trim_start_matches('/'), Some(directory)),
            None if url.starts_with("file:///") => {
                let path = &url["file://".len()..];
                let has_drive = path::has_protocol(&path[1..]);
                (if has_drive { &path[1..] } else { path }, None)
            }
            None if url.contains("://") || path::is_blob_url(url) => {
                return Err(AssetError::Unsupported(format!(
                    "{} is not on this computer, and no directory is mounted for it",
                    shorten(url)
                )));
            }
            None => (url, None),
        };
        let plain = name.split(['?', '#']).next().unwrap_or_default();
        let decoded = match percent_decode(plain) {
            Cow::Borrowed(_) => None,
            Cow::Owned(bytes) => String::from_utf8(bytes).ok(),
        };
        let mut candidates = Vec::with_capacity(3);
        for name in [Some(name), Some(plain), decoded.as_deref()]
            .into_iter()
            .flatten()
        {
            let path = match directory {
                Some(directory) => inside(Path::new(name)).map(|name| directory.join(name)),
                None => Some(PathBuf::from(name)),
            };
            if let Some(path) = path
                && !candidates.contains(&path)
            {
                candidates.push(path);
            }
        }
        if candidates.is_empty() {
            return Err(AssetError::NotFound(shorten(url).into_owned()));
        }
        Ok(candidates)
    }
}

/// Resolves `..` as a server does. `None` if the path leaves the directory.
fn inside(path: &Path) -> Option<PathBuf> {
    let mut resolved = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Normal(name) => resolved.push(name),
            Component::CurDir => {}
            Component::ParentDir if resolved.pop() => {}
            _ => return None,
        }
    }
    Some(resolved)
}

/// Reads the first of the files that exists.
fn read(candidates: &[PathBuf], limits: AssetLimits) -> Result<Vec<u8>, AssetError> {
    for path in candidates {
        // Opening something else than a file, such as a pipe, could block for ever.
        let length = match fs::metadata(path) {
            Ok(metadata) if metadata.is_file() => metadata.len(),
            Ok(_) => continue,
            Err(error) if matches!(error.kind(), ErrorKind::PermissionDenied) => {
                return Err(io_error(path, &error));
            }
            Err(_) => continue,
        };
        limits.check_file(length)?;
        let bytes = Vec::with_capacity(length as usize);
        let file = File::open(path).map_err(|error| io_error(path, &error))?;
        return read_all(path, file, bytes, limits);
    }
    let name = candidates.first().map(|path| path.display().to_string());
    Err(AssetError::NotFound(
        shorten(&name.unwrap_or_default()).into_owned(),
    ))
}

/// The file may grow while it is read. One byte more than allowed is enough to notice that.
fn read_all(
    path: &Path,
    file: impl Read,
    mut bytes: Vec<u8>,
    limits: AssetLimits,
) -> Result<Vec<u8>, AssetError> {
    file.take(limits.file_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| io_error(path, &error))?;
    limits.check_file(bytes.len() as u64)?;
    Ok(bytes)
}

fn io_error(path: &Path, error: &std::io::Error) -> AssetError {
    AssetError::Io(format!("{}: {error}", path.display()))
}

impl Platform for NativePlatform {
    fn fetch(&self, url: &str, limits: AssetLimits) -> LocalFuture<Result<Bytes, AssetError>> {
        let candidates = match self.candidates(url) {
            Ok(candidates) => candidates,
            Err(error) => return Box::pin(std::future::ready(Err(error))),
        };
        let bytes = self.pool.run(move || read(&candidates, limits));
        Box::pin(async move { bytes.await.map(Bytes::from) })
    }

    fn decode_image(
        &self,
        bytes: Bytes,
        options: DecodeOptions,
    ) -> LocalFuture<Result<ImageData, AssetError>> {
        Box::pin(self.pool.run(move || image::decode(&bytes, options.limits)))
    }

    #[cfg(feature = "svg")]
    fn draw_svg(
        &self,
        source: String,
        options: SvgOptions,
    ) -> LocalFuture<Result<ImageData, AssetError>> {
        Box::pin(
            self.pool
                .run_apart(SVG_TIME, move || svg::draw(&source, &options)),
        )
    }

    #[cfg(not(feature = "svg"))]
    fn draw_svg(&self, _: String, _: SvgOptions) -> LocalFuture<Result<ImageData, AssetError>> {
        let message = "this build cannot draw SVG files, it needs the feature `svg`";
        Box::pin(std::future::ready(Err(AssetError::Unsupported(
            message.to_owned(),
        ))))
    }

    fn decompress_font(&self, bytes: Bytes) -> LocalFuture<Result<Bytes, AssetError>> {
        Box::pin(
            self.pool
                .run(move || woff::decompress(&bytes).map(Bytes::from)),
        )
    }

    fn supports(&self, format: ImageFormat) -> LocalFuture<bool> {
        Box::pin(std::future::ready(image::can_decode(format)))
    }

    fn sleep(&self, duration: Duration) -> LocalFuture<()> {
        let pause = self.pool.sleep(duration);
        Box::pin(async move {
            pause.await.ok();
        })
    }

    fn base_url(&self) -> String {
        let directory = match &self.root {
            Some(root) => std::path::absolute(root).ok(),
            None => std::env::current_dir().ok(),
        };
        let directory = directory.unwrap_or_default();
        format!("{}/", path::to_posix(&directory.to_string_lossy()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(platform: &NativePlatform, url: &str) -> Vec<String> {
        let paths = platform.candidates(url).unwrap();
        paths
            .iter()
            .map(|path| path::to_posix(&path.to_string_lossy()).into_owned())
            .collect()
    }

    #[test]
    fn urls_lead_to_files() {
        let platform = NativePlatform::new()
            .mount("https://example.com/", "site")
            .mount("https://example.com/assets/", "files");
        assert_eq!(names(&platform, "/a/b.png"), ["/a/b.png"]);
        assert_eq!(names(&platform, "file:///a/b.png"), ["/a/b.png"]);
        assert_eq!(names(&platform, "file:///C:/b.png"), ["C:/b.png"]);
        assert_eq!(
            names(&platform, "/a/b%20c.png?v=1#x"),
            ["/a/b%20c.png?v=1#x", "/a/b%20c.png", "/a/b c.png"]
        );
        assert_eq!(
            names(&platform, "https://example.com/a.png"),
            ["site/a.png"]
        );
        assert_eq!(
            names(&platform, "https://example.com/assets/a.png"),
            ["files/a.png"]
        );
        assert!(platform.candidates("https://other.com/a.png").is_err());
        assert!(platform.candidates("blob:https://other.com/1").is_err());
    }

    #[test]
    fn mounted_urls_stay_in_their_directory() {
        let platform = NativePlatform::new().mount("https://example.com/", "site");
        for url in [
            "https://example.com/../secret",
            "https://example.com/a/../../secret",
        ] {
            let error = platform.candidates(url).unwrap_err();
            assert!(matches!(error, AssetError::NotFound(name) if name == url));
        }
        assert_eq!(
            names(&platform, "https://example.com/a/.././b.png"),
            ["site/b.png"]
        );
        assert_eq!(
            names(&platform, "https://example.com/%2e%2e/secret"),
            ["site/%2e%2e/secret"]
        );
        assert_eq!(
            names(&platform, "https://example.com//etc/a"),
            ["site/etc/a"]
        );
    }

    #[test]
    fn only_files_are_read() {
        let directory = env!("CARGO_MANIFEST_DIR");
        for path in [directory, "/dev/null", "/dev/zero"] {
            let result = read(&[path.into()], AssetLimits::default());
            assert!(matches!(result, Err(AssetError::NotFound(_))), "{path}");
        }
        let file = Path::new(directory).join("Cargo.toml");
        let content = read(&[directory.into(), file], AssetLimits::default()).unwrap();
        assert!(content.starts_with(b"[package]"));
    }

    #[test]
    fn files_that_grow_are_not_read_to_their_end() {
        let limits = AssetLimits {
            file_bytes: 10,
            ..AssetLimits::default()
        };
        let read = |file: &mut dyn Read| read_all(Path::new("a"), file, Vec::new(), limits);
        assert_eq!(read(&mut &[1; 10][..]).unwrap(), [1; 10]);
        let mut file = std::io::repeat(1).take(1000);
        assert!(matches!(read(&mut file), Err(AssetError::TooLarge { .. })));
        assert_eq!(file.limit(), 1000 - 11);
    }
}
