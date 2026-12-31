// Ported from PixiJS v8.24.0 src/utils/__tests__/path.test.ts (MIT, see THIRD_PARTY_NOTICES.md).

use rpixi::assets::path;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const PAGE: &str = "http://localhost/";

fn absolute(url: &str, base: Option<&str>, root: Option<&str>) -> String {
    path::to_absolute(url, base, root, PAGE)
}

#[test]
fn should_convert_paths_to_posix() {
    assert_eq!(path::to_posix(r"C:\foo\bar"), "C:/foo/bar");
    assert_eq!(path::to_posix(r"C:\foo\bar/"), "C:/foo/bar/");
    assert_eq!(path::to_posix(r"C:\foo/bar"), "C:/foo/bar");
    assert_eq!(path::to_posix(r"foo\bar"), "foo/bar");
    assert_eq!(path::to_posix(r"foo\bar/baz"), "foo/bar/baz");
}

#[test]
fn should_check_if_path_is_a_url() {
    assert!(path::is_url("http://foo.com"));
    assert!(path::is_url("https://foo.com"));
    assert!(path::is_url("http://foo.com/bar/baz"));
    assert!(path::is_url("https://foo.com/bar/baz"));
    assert!(path::is_url("https://foo.com/bar/baz/"));
    assert!(!path::is_url("file:///foo/bar/baz"));
    assert!(!path::is_url("data:text/plain;base64,SGk="));
    assert!(!path::is_url(
        "blob:http://example.com/00000000-0000-0000-0000-000000000000"
    ));
    assert!(!path::is_url(
        "blob:https://example.com/00000000-0000-0000-0000-000000000000"
    ));
    assert!(!path::is_url("C:/foo/bar"));
    assert!(!path::is_url(r"C:\foo\bar"));
    assert!(!path::is_url("//foo.com"));
    assert!(!path::is_url("foo.com"));
    assert!(!path::is_url("/foo.com"));
    assert!(!path::is_url("foo/bar"));
}

#[test]
fn should_check_if_a_path_contains_a_protocol() {
    assert!(path::has_protocol("http://foo.com"));
    assert!(path::has_protocol("https://foo.com"));
    assert!(path::has_protocol("https://foo.com/"));
    assert!(path::has_protocol("file:///foo/bar/baz"));
    assert!(path::has_protocol("data:text/plain;base64,SGk="));
    assert!(path::has_protocol(
        "blob:http://example.com/00000000-0000-0000-0000-000000000000"
    ));
    assert!(path::has_protocol(
        "blob:https://example.com/00000000-0000-0000-0000-000000000000"
    ));
    assert!(path::has_protocol("C:/foo/bar"));
    assert!(path::has_protocol(r"C:\foo\bar"));
    assert!(!path::has_protocol("//foo.com"));
    assert!(!path::has_protocol("foo.com"));
    assert!(!path::has_protocol("/foo.com"));
    assert!(!path::has_protocol("foo/bar"));
}

#[test]
fn should_extract_the_protocol_from_a_url() {
    assert_eq!(path::protocol("http://foo.com"), "http://");
    assert_eq!(path::protocol("https://foo.com"), "https://");
    assert_eq!(path::protocol("https://foo.com/"), "https://");
    assert_eq!(path::protocol("file:///foo/bar/baz"), "file:///");
    assert_eq!(path::protocol("data:text/plain;base64,SGk="), "data:");
    assert_eq!(
        path::protocol("blob:http://example.com/00000000-0000-0000-0000-000000000000"),
        "blob:"
    );
    assert_eq!(
        path::protocol("blob:https://example.com/00000000-0000-0000-0000-000000000000"),
        "blob:"
    );
    assert_eq!(path::protocol("C:/foo/bar"), "C:/");
    assert_eq!(path::protocol(r"C:\foo\bar"), "C:/");
    assert_eq!(path::protocol("/foo/bar/baz"), "");
    assert_eq!(path::protocol(r"foo\bar\baz"), "");
}

#[test]
fn should_state_if_a_path_is_absolute_or_not() {
    assert!(path::is_absolute("http://foo.com/bar/baz"));
    assert!(path::is_absolute("https://foo.com/bar/baz"));
    assert!(path::is_absolute("https://foo.com/bar/baz/"));
    assert!(path::is_absolute("file:///foo/bar/baz"));
    assert!(path::is_absolute("data:text/plain;base64,SGk="));
    assert!(path::is_absolute(
        "blob:http://example.com/00000000-0000-0000-0000-000000000000"
    ));
    assert!(path::is_absolute(
        "blob:https://example.com/00000000-0000-0000-0000-000000000000"
    ));
    assert!(path::is_absolute(r"C:\foo\bar"));
    assert!(path::is_absolute("C:/foo/bar"));
    assert!(path::is_absolute("C:/foo/bar/"));
    assert!(path::is_absolute("/foo/bar"));
    assert!(path::is_absolute("/foo/bar/"));
    assert!(!path::is_absolute("foo/bar"));
    assert!(!path::is_absolute("foo/bar/"));
    assert!(!path::is_absolute(r"foo\bar"));
    assert!(!path::is_absolute("../foo/bar"));
    assert!(!path::is_absolute("./foo/bar"));
}

#[test]
fn should_normalise_the_path() {
    assert_eq!(
        path::normalize("https://foo.com/bar/baz//file"),
        "https://foo.com/bar/baz/file"
    );
    assert_eq!(
        path::normalize("https://foo.com/bar/baz/../file"),
        "https://foo.com/bar/file"
    );
    assert_eq!(
        path::normalize("https://foo.com/../bar/baz//file"),
        "https://foo.com/bar/baz/file"
    );
    assert_eq!(
        path::normalize("https://foo.com/../../bar/baz//file"),
        "https://foo.com/bar/baz/file"
    );
    assert_eq!(
        path::normalize("https://foo.com/../../../../../bar/baz//file"),
        "https://foo.com/bar/baz/file"
    );
    assert_eq!(
        path::normalize("file:///foo/../../../../../bar/baz//file"),
        "file:///bar/baz/file"
    );
    assert_eq!(
        path::normalize("file:///foo/bar/baz//file"),
        "file:///foo/bar/baz/file"
    );
    assert_eq!(
        path::normalize("data:text/plain;base64,SGk="),
        "data:text/plain;base64,SGk="
    );
    assert_eq!(
        path::normalize("blob:http://example.com/00000000-0000-0000-0000-000000000000"),
        "blob:http://example.com/00000000-0000-0000-0000-000000000000"
    );
    assert_eq!(
        path::normalize("blob:https://example.com/00000000-0000-0000-0000-000000000000"),
        "blob:https://example.com/00000000-0000-0000-0000-000000000000"
    );
    assert_eq!(
        path::normalize("C:/foo/../../../../../bar/baz//file"),
        "C:/bar/baz/file"
    );
    assert_eq!(
        path::normalize(r"C:\foo\bar\baz\file"),
        "C:/foo/bar/baz/file"
    );
    assert_eq!(
        path::normalize(r"C:/foo\bar\baz\file"),
        "C:/foo/bar/baz/file"
    );
    assert_eq!(
        path::normalize("/foo/../../../../../bar/baz//file"),
        "/bar/baz/file"
    );
    assert_eq!(path::normalize("/foo/bar/baz/file"), "/foo/bar/baz/file");
    assert_eq!(path::normalize("foo"), "foo");
}

#[test]
fn should_join_paths() {
    assert_eq!(
        path::join(&["http://foo.com/index.html", "../bar/baz/file"]),
        "http://foo.com/bar/baz/file"
    );
    assert_eq!(
        path::join(&["http://foo.com/bar/index.html", "../baz/file"]),
        "http://foo.com/baz/file"
    );
    assert_eq!(
        path::join(&["http://foo.com/bar/index.html", "./baz/file"]),
        "http://foo.com/bar/baz/file"
    );
    assert_eq!(
        path::join(&["http://foo.com/bar/index.html", "baz/file"]),
        "http://foo.com/bar/baz/file"
    );
    assert_eq!(
        path::join(&["http://foo.com/bar/index.html?var=a", "../baz/file"]),
        "http://foo.com/baz/file"
    );
    assert_eq!(
        path::join(&["http://foo.com/bar/index.html?var=a#hash", "../baz/file"]),
        "http://foo.com/baz/file"
    );
    assert_eq!(
        path::join(&["http://foo.com/bar/index.html#hash", "../baz/file"]),
        "http://foo.com/baz/file"
    );
    assert_eq!(
        path::join(&["http://foo.com/bar3.0/", "./baz/file"]),
        "http://foo.com/bar3.0/baz/file"
    );
    assert_eq!(
        path::join(&["http://foo.com/bar3.0/", "../baz/file"]),
        "http://foo.com/baz/file"
    );
    assert_eq!(
        path::join(&["http://foo.com/bar/", "../baz3.0/file"]),
        "http://foo.com/baz3.0/file"
    );
    assert_eq!(
        path::join(&["http://foo.com", "../bar/baz/file"]),
        "http://foo.com/bar/baz/file"
    );
    assert_eq!(
        path::join(&["https://foo.com", "../bar/baz/file"]),
        "https://foo.com/bar/baz/file"
    );
    assert_eq!(
        path::join(&["file:///foo", "../bar/baz/file"]),
        "file:///bar/baz/file"
    );
    assert_eq!(path::join(&["/foo", "../bar/baz/file"]), "/bar/baz/file");
    assert_eq!(
        path::join(&["C:/foo", "../bar/baz/file"]),
        "C:/bar/baz/file"
    );
    assert_eq!(
        path::join(&[r"C:\foo", r"..\bar\baz\file"]),
        "C:/bar/baz/file"
    );
    assert_eq!(
        path::join(&["http://foo.com", "../../bar/baz/file"]),
        "http://foo.com/bar/baz/file"
    );
    assert_eq!(
        path::join(&["https://foo.com", "../../bar/baz/file"]),
        "https://foo.com/bar/baz/file"
    );
    assert_eq!(
        path::join(&["file:///foo", "../../bar/baz/file"]),
        "file:///bar/baz/file"
    );
    assert_eq!(path::join(&["/foo", "../../bar/baz/file"]), "/bar/baz/file");
    assert_eq!(
        path::join(&["C:/foo", "../../bar/baz/file"]),
        "C:/bar/baz/file"
    );
    assert_eq!(
        path::join(&[r"C:\foo", r"..\..\bar\baz\file"]),
        "C:/bar/baz/file"
    );
    assert_eq!(
        path::join(&["http://foo.com", "bar/baz/file", "../test"]),
        "http://foo.com/bar/baz/test"
    );
    assert_eq!(
        path::join(&["https://foo.com", "bar/baz/file", "../test"]),
        "https://foo.com/bar/baz/test"
    );
    assert_eq!(
        path::join(&["file:///foo", "bar/baz/file", "../test"]),
        "file:///foo/bar/baz/test"
    );
    assert_eq!(
        path::join(&["/foo", "bar/baz/file", "../test"]),
        "/foo/bar/baz/test"
    );
    assert_eq!(
        path::join(&["C:/foo", "bar/baz/file", "../test"]),
        "C:/foo/bar/baz/test"
    );
    assert_eq!(
        path::join(&[r"C:\foo", "bar/baz/file", "../test"]),
        "C:/foo/bar/baz/test"
    );
}

#[test]
fn should_get_the_directory_name() {
    assert_eq!(path::dirname(r"C:\domain/"), "C:/");
    assert_eq!(path::dirname("C:/domain/"), "C:/");
    assert_eq!(path::dirname("/domain"), "/");
    assert_eq!(path::dirname(r"C:\"), "C:/");
    assert_eq!(path::dirname("C:/"), "C:/");
    assert_eq!(path::dirname("/"), "/");
    assert_eq!(path::dirname("http://domain.com/"), "http://domain.com/");
    assert_eq!(path::dirname("file:///domain/"), "file:///");
    assert_eq!(path::dirname(r"C:\domain/path"), "C:/domain");
    assert_eq!(path::dirname("C:/domain/path"), "C:/domain");
    assert_eq!(path::dirname("/domain/path"), "/domain");
    assert_eq!(path::dirname("http://domain.com/path"), "http://domain.com");
    assert_eq!(path::dirname("file:///domain/path"), "file:///domain");
    assert_eq!(
        path::dirname(r"C:\domain/path/to/file"),
        "C:/domain/path/to"
    );
    assert_eq!(path::dirname("C:/domain/path/to/file"), "C:/domain/path/to");
    assert_eq!(path::dirname("/domain/path/to/file"), "/domain/path/to");
    assert_eq!(
        path::dirname("http://domain.com/path/to/file"),
        "http://domain.com/path/to"
    );
    assert_eq!(
        path::dirname("file:///domain/path/to/file"),
        "file:///domain/path/to"
    );
    assert_eq!(
        path::dirname("domain.com/path/to/file"),
        "domain.com/path/to"
    );
    assert_eq!(path::dirname("domain"), "");
}

#[test]
fn should_get_the_root_of_a_path() {
    assert_eq!(path::rootname("https://domain.com"), "https://domain.com/");
    assert_eq!(path::rootname("/domain"), "/");
    assert_eq!(path::rootname("C:/domain"), "C:/");
    assert_eq!(
        path::rootname("https://domain.com/path"),
        "https://domain.com/"
    );
    assert_eq!(path::rootname("https://domain.com/"), "https://domain.com/");
    assert_eq!(path::rootname("file:///domain"), "file:///");
    assert_eq!(path::rootname("/domain.com"), "/");
    assert_eq!(path::rootname("C:/domain/path"), "C:/");
}

#[test]
fn should_get_the_basename_of_a_path() {
    assert_eq!(
        path::basename("https://foo.com/bar/baz/file.txt"),
        "file.txt"
    );
    assert_eq!(
        path::basename("file:///foo.com/bar/baz/file.txt"),
        "file.txt"
    );
    assert_eq!(path::basename("C:/foo/bar/baz/file.txt"), "file.txt");
    assert_eq!(path::basename(r"C:\foo\bar\bar\file.txt"), "file.txt");
    assert_eq!(path::basename("/foo/bar/baz/file.txt"), "file.txt");
    assert_eq!(path::basename("foo/bar/baz/file.txt"), "file.txt");
    assert_eq!(
        path::basename_without("https://foo.com/bar/baz/file.txt", ".txt"),
        "file"
    );
    assert_eq!(
        path::basename_without("file:///foo/bar/baz/file.txt", ".txt"),
        "file"
    );
    assert_eq!(
        path::basename_without("C:/foo/bar/baz/file.txt", ".txt"),
        "file"
    );
    assert_eq!(
        path::basename_without(r"C:\foo\bar\bar\file.txt", ".txt"),
        "file"
    );
    assert_eq!(
        path::basename_without("/foo/bar/baz/file.txt", ".txt"),
        "file"
    );
    assert_eq!(
        path::basename_without("foo/bar/baz/file.txt", ".txt"),
        "file"
    );
}

#[test]
fn should_get_the_extension_of_a_path() {
    assert_eq!(path::extname("https://foo.com/bar/baz/file.TXT"), ".TXT");
    assert_eq!(path::extname("https://foo.com/bar/baz/file.txt"), ".txt");
    assert_eq!(path::extname("file:///foo/bar/baz/file.txt"), ".txt");
    assert_eq!(path::extname("C:/foo/bar/baz/file.txt"), ".txt");
    assert_eq!(path::extname(r"C:\foo\bar\bar\file.txt"), ".txt");
    assert_eq!(path::extname("/foo/bar/baz/file.txt"), ".txt");
    assert_eq!(path::extname("foo/bar/baz/file.txt"), ".txt");
    assert_eq!(path::extname("foo/bar"), "");
    assert_eq!(path::extname("foo"), "");
}

#[test]
fn should_create_absolute_urls() {
    assert_eq!(
        absolute(
            "./img/browser.png",
            Some("http://example.com/page-1/"),
            None
        ),
        "http://example.com/page-1/img/browser.png"
    );
    assert_eq!(
        absolute(
            "./img/browser.png",
            Some("http://example.com/page-1/"),
            None
        ),
        "http://example.com/page-1/img/browser.png"
    );
    assert_eq!(
        absolute("browser.png", Some("http://example.com/page-1"), None),
        "http://example.com/page-1/browser.png"
    );
    assert_eq!(
        absolute("img/browser.png", Some("http://example.com/page-1/"), None),
        "http://example.com/page-1/img/browser.png"
    );
    assert_eq!(
        absolute("windows.png", Some("C:/foo/bar/"), None),
        "C:/foo/bar/windows.png"
    );
    assert_eq!(
        absolute("windows.png", Some("C:/foo/bar"), None),
        "C:/foo/bar/windows.png"
    );
    assert_eq!(
        absolute("windows.png", Some(r"C:\foo\bar\"), None),
        "C:/foo/bar/windows.png"
    );
    assert_eq!(
        absolute("mac.png", Some("/foo/bar/"), None),
        "/foo/bar/mac.png"
    );
    assert_eq!(
        absolute("mac.png", Some("/foo/bar"), None),
        "/foo/bar/mac.png"
    );
    assert_eq!(
        absolute(
            "./img3.0/browser.png",
            Some("http://example.com/page-1/"),
            None
        ),
        "http://example.com/page-1/img3.0/browser.png"
    );
    assert_eq!(
        absolute(
            "./browser.png",
            Some("http://example.com/page-1/bar3.0"),
            None
        ),
        "http://example.com/page-1/bar3.0/browser.png"
    );
    assert_eq!(
        absolute(
            "./img/browser.png",
            Some("http://example.com/page-1/bar3.0"),
            None
        ),
        "http://example.com/page-1/bar3.0/img/browser.png"
    );
    assert_eq!(
        absolute(
            "img/browser.png",
            Some("http://example.com/page-1/bar3.0"),
            None
        ),
        "http://example.com/page-1/bar3.0/img/browser.png"
    );
    assert_eq!(
        absolute("windows.png", Some("C:/foo/bar/baz3.0"), None),
        "C:/foo/bar/baz3.0/windows.png"
    );
    assert_eq!(
        absolute("mac.png", Some("/foo/bar/baz3.0"), None),
        "/foo/bar/baz3.0/mac.png"
    );
    assert_eq!(
        absolute(
            "./browser.png",
            Some("http://example.com/page-1/bar3.0?var=a#hash"),
            None
        ),
        "http://example.com/page-1/bar3.0/browser.png"
    );
    assert_eq!(
        absolute(
            "./img/browser.png",
            Some("http://example.com/page-1/bar3.0?var=a#hash"),
            None
        ),
        "http://example.com/page-1/bar3.0/img/browser.png"
    );
    assert_eq!(
        absolute(
            "img/browser.png",
            Some("http://example.com/page-1/bar3.0?var=a#hash"),
            None
        ),
        "http://example.com/page-1/bar3.0/img/browser.png"
    );
    assert_eq!(
        absolute(
            "./browser.png",
            Some("http://example.com/page-1/index.html"),
            None
        ),
        "http://example.com/page-1/browser.png"
    );
    assert_eq!(
        absolute(
            "./img/browser.png",
            Some("http://example.com/page-1/index.html"),
            None
        ),
        "http://example.com/page-1/img/browser.png"
    );
    assert_eq!(
        absolute(
            "img/browser.png",
            Some("http://example.com/page-1/index.html"),
            None
        ),
        "http://example.com/page-1/img/browser.png"
    );
    assert_eq!(
        absolute("windows.png", Some("C:/foo/bar/index.html"), None),
        "C:/foo/bar/windows.png"
    );
    assert_eq!(
        absolute("mac.png", Some("/foo/bar/index.html"), None),
        "/foo/bar/mac.png"
    );
    assert_eq!(
        absolute(
            "./browser.png",
            Some("http://example.com/page-1/index.html?var=a#hash"),
            None
        ),
        "http://example.com/page-1/browser.png"
    );
    assert_eq!(
        absolute(
            "./img/browser.png",
            Some("http://example.com/page-1/index.html?var=a#hash"),
            None
        ),
        "http://example.com/page-1/img/browser.png"
    );
    assert_eq!(
        absolute(
            "img/browser.png",
            Some("http://example.com/page-1/index.html?var=a#hash"),
            None
        ),
        "http://example.com/page-1/img/browser.png"
    );
    assert_eq!(
        absolute(
            "img/browser.png",
            Some("http://example.com/page-1?var=a#hash"),
            None
        ),
        "http://example.com/page-1/img/browser.png"
    );
    assert_eq!(
        absolute(
            "img/browser.png",
            Some("http://example.com/page-1/?var=a#hash"),
            None
        ),
        "http://example.com/page-1/img/browser.png"
    );
    assert_eq!(
        absolute("/browser.png", None, Some("http://example.com/")),
        "http://example.com/browser.png"
    );
    assert_eq!(
        absolute("/browser.png", None, Some("http://example.com")),
        "http://example.com/browser.png"
    );
    assert_eq!(
        absolute("/windows.png", None, Some("C:/foo/")),
        "C:/foo/windows.png"
    );
    assert_eq!(
        absolute("/windows.png", None, Some("C:/foo")),
        "C:/foo/windows.png"
    );
    assert_eq!(
        absolute("/windows.png", None, Some(r"C:\foo\")),
        "C:/foo/windows.png"
    );
    assert_eq!(absolute("/mac.png", None, Some("/foo/")), "/foo/mac.png");
    assert_eq!(absolute("/mac.png", None, Some("/foo")), "/foo/mac.png");
    assert_eq!(
        absolute(
            "//cdn.example.com/img/browser.png",
            Some("https://example.com/page-1/"),
            None
        ),
        "https://cdn.example.com/img/browser.png"
    );
    assert_eq!(
        absolute(
            "//cdn.example.com/img/browser.png",
            Some("http://example.com/page-1/index.html?var=a#hash"),
            None
        ),
        "http://cdn.example.com/img/browser.png"
    );
    assert_eq!(
        absolute("http://example.com/browser.png", None, None),
        "http://example.com/browser.png"
    );
    assert_eq!(
        absolute("data:text/plain;base64,SGk=", None, None),
        "data:text/plain;base64,SGk="
    );
    assert_eq!(
        absolute(
            "blob:http://example.com/00000000-0000-0000-0000-000000000000",
            None,
            None
        ),
        "blob:http://example.com/00000000-0000-0000-0000-000000000000"
    );
    assert_eq!(
        absolute(
            "blob:https://example.com/00000000-0000-0000-0000-000000000000",
            None,
            None
        ),
        "blob:https://example.com/00000000-0000-0000-0000-000000000000"
    );
    assert_eq!(absolute("C:/windows.png", None, None), "C:/windows.png");
    assert_eq!(absolute(r"C:\windows.png", None, None), "C:/windows.png");
}

#[test]
fn should_parse_a_path() {
    for (path, [root, dir, base, ext, name]) in [
        (
            "https://domain.com/",
            [
                "https://domain.com/",
                "https://domain.com/",
                "domain.com",
                ".com",
                "domain",
            ],
        ),
        (
            "https://domain.com/path/to/file.txt",
            [
                "https://domain.com/",
                "https://domain.com/path/to",
                "file.txt",
                ".txt",
                "file",
            ],
        ),
        (
            "file:///domain/path/to/file.txt",
            [
                "file:///",
                "file:///domain/path/to",
                "file.txt",
                ".txt",
                "file",
            ],
        ),
        (
            "C:/domain.com/path/to/file.txt",
            ["C:/", "C:/domain.com/path/to", "file.txt", ".txt", "file"],
        ),
        ("C:/domain", ["C:/", "C:/", "domain", "", "domain"]),
        (
            "/domain/path/to/file.txt",
            ["/", "/domain/path/to", "file.txt", ".txt", "file"],
        ),
        ("/domain", ["/", "/", "domain", "", "domain"]),
        ("domain", ["", "", "domain", "", "domain"]),
        ("/domain/path", ["/", "/domain", "path", "", "path"]),
        (
            "http://0.0.0.0:8080/games/game3.0/resources/config.json",
            [
                "http://0.0.0.0:8080/",
                "http://0.0.0.0:8080/games/game3.0/resources",
                "config.json",
                ".json",
                "config",
            ],
        ),
        (
            "http://example.com/page-1/my-font.xml?var=a&var2=b#hash",
            [
                "http://example.com/",
                "http://example.com/page-1",
                "my-font.xml",
                ".xml",
                "my-font",
            ],
        ),
    ] {
        let parsed = path::parse(path);
        let parts = [
            &parsed.root,
            &parsed.dir,
            &parsed.base,
            &parsed.ext,
            &parsed.name,
        ];
        assert_eq!(parts, [root, dir, base, ext, name], "{path}");
    }
}

#[test]
fn should_give_protocol_relative_urls_the_protocol_of_the_page() {
    let page = "https://example.com/page-1/";
    for (url, base, expected) in [
        (
            "//cdn.example.com/img/browser.png",
            "assets/",
            "https://cdn.example.com/img/browser.png",
        ),
        (
            "img/browser.png",
            "//cdn.example.com/assets/",
            "https://cdn.example.com/assets/img/browser.png",
        ),
        (
            "/img/browser.png",
            "//cdn.example.com/assets/",
            "https://cdn.example.com/img/browser.png",
        ),
    ] {
        assert_eq!(path::to_absolute(url, Some(base), None, page), expected);
    }
}

#[test]
fn should_not_read_the_page_url_for_an_absolute_url() {
    let url = "https://example.com/browser.png";
    let absolute = path::to_absolute(url, Some("assets/"), Some("//cdn.example.com/"), "");
    assert_eq!(absolute, url);
}

#[test]
fn should_detect_if_path_is_a_data_url() {
    for url in [
        "data:image/png;base64,abc",
        "data:image/svg+xml;charset=utf-8,%3Csvg%2",
        "data:image/svg+xml;charset=utf-8;name=bar.svg,%3Csvg%2",
        "data:image/png;name=foo.png;base64,abc",
        "data:image/svg+xml;base64,abc",
        "data:,A%20note",
        "data:text/html;charset=US-ASCII,%3Ch1%3E!",
        "data:audio/mp3;base64,%3Ch1%3E!",
        "data:video/x-ms-wmv;base64,%3Ch1%3E!",
        "data:application/vnd.ms-excel;base64,PGg%2BPD%3D",
        "data:image/svg+xml;name=foobar%20(1).svg;charset=UTF-8,some-data",
        "data:image/svg+xml;name=lorem_ipsum.txt;charset=UTF-8,some-data",
        "data:text/html,a<b>('hi');</b>",
    ] {
        assert!(path::is_data_url(url), "{url}");
    }
    for url in [
        "dataxbase64",
        "data:HelloWorld",
        "data:text/html;charset=,%3Ch1%3E!",
        "data:text/plain;name=@;base64,SGVsbG8%3D",
        "data:text/html;charset,%3Ch1%3E!",
        "data:base64,abc",
        "",
        "http://wikipedia.org",
        "base64",
        "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQAQMAAAAlPW0iAAAABlBMVEUAAAD///+l2Z/dA",
    ] {
        assert!(!path::is_data_url(url), "{url}");
    }
}
