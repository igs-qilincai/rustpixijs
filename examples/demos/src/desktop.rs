//! Writes the pictures of the desktop to `target/demos/rpixi/r_n`, as `tests/demos/README.md` describes them.

mod svg;

use std::error::Error;
use std::fs;
use std::hash::{DefaultHasher, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Mutex, PoisonError};

use demos::demo::Demo;
use demos::list::{Entry, List};
use demos::player::texts::TextDescription;
use demos::player::{Offscreen, Player, PlayerOptions};
use rpixi::assets::{Assets, NativePlatform};
use rpixi_core::interface::{Backend, CapturedImage, Renderer};
use rpixi_render::wgpu;
use serde::Serialize;

use svg::{Rasterized, UsedSvg};

const USAGE: &str = "usage: cargo run -p demos -- [--demo <id>]... | --build

Draws the demos on the desktop, all that are ported or those that are named, and writes the pictures to
target/demos/rpixi/r_n. Exit codes: 0 everything was drawn, 1 something failed, 2 there is no verdict.
With --build, it only prints what identifies this build in result.json.";

/// The size of the page in the browser.
const SIZE: [f32; 2] = [1280.0, 720.0];
/// What stands for the directory `reference` in addresses. Nothing is ever sent there.
const REFERENCE: &str = "https://reference.invalid/";
/// What the demos load from the website, and where it is below `reference`. As in `tests/demos/driver/server.mjs`.
const REMOTE: [(&str, &str); 2] = [
    (
        "https://pixijs.com/assets/standard/",
        "pixijs-site/static/assets/standard",
    ),
    ("https://pixijs.com/assets/", "pixijs/examples/assets"),
];

/// Everything that was logged as an error since somebody asked.
static ERRORS: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Logger;

impl log::Log for Logger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record<'_>) {
        if record.level() == log::Level::Error {
            let mut errors = ERRORS.lock().unwrap_or_else(PoisonError::into_inner);
            errors.push(record.args().to_string());
        } else if self.enabled(record.metadata()) {
            eprintln!("warning: {}", record.args());
        }
    }

    fn flush(&self) {}
}

fn take_errors() -> Vec<String> {
    std::mem::take(&mut *ERRORS.lock().unwrap_or_else(PoisonError::into_inner))
}

pub fn main() -> ExitCode {
    _ = log::set_logger(&Logger);
    log::set_max_level(log::LevelFilter::Warn);
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<bool, Box<dyn Error>> {
    if std::env::args().skip(1).eq(["--build"]) {
        println!("{}", build()?);
        return Ok(true);
    }
    let mut wanted = Vec::new();
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match (argument.as_str(), arguments.next()) {
            ("--demo", Some(id)) => wanted.push(id),
            _ => return Err(USAGE.into()),
        }
    }
    let paths = Paths::new();
    let list: List = toml::from_str(&fs::read_to_string(paths.root.join("tests/demos.toml"))?)?;
    if let Some(id) = wanted.iter().find(|id| list.entry(id).is_none()) {
        return Err(format!("there is no demo {id}").into());
    }
    let is_wanted = |id: &str| wanted.is_empty() || wanted.iter().any(|other| other == id);
    let demos: Vec<_> = demos::ported()
        .filter(|demo| is_wanted(demo.id))
        .filter_map(|demo| Some((demo, list.entry(demo.id)?)))
        .filter(|(_, entry)| entry.r_n != "n/a")
        .collect();
    if demos.is_empty() {
        return Err("none of these is ported to the desktop".into());
    }
    let build = build()?;
    let mut has_failed = false;
    for (demo, entry) in demos {
        let errors = capture(&paths, &list, demo, entry, &build)?;
        let verdict = if errors.is_empty() { "ok  " } else { "FAIL" };
        println!("{verdict} {} r_n", demo.id);
        for error in &errors {
            println!("    {error}");
        }
        has_failed |= !errors.is_empty();
    }
    Ok(!has_failed)
}

struct Paths {
    root: PathBuf,
    reference: PathBuf,
}

impl Paths {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let reference = std::env::var_os("RPIXI_REFERENCE_DIR");
        Self {
            reference: reference.map_or_else(|| root.join("reference"), PathBuf::from),
            root,
        }
    }
}

/// Changes with every build.
fn build() -> Result<String, std::io::Error> {
    let mut hasher = DefaultHasher::new();
    hasher.write(&fs::read(std::env::current_exe()?)?);
    Ok(format!("{:016x}", hasher.finish()))
}

struct Shot {
    step: u32,
    image: CapturedImage,
    page: Option<CapturedImage>,
    background: [u8; 4],
    texts: Vec<TextDescription>,
}

#[derive(Serialize)]
struct ShotFile<'a> {
    background: [u8; 4],
    texts: &'a [TextDescription],
    #[serde(skip_serializing_if = "Option::is_none")]
    place: Option<[u32; 3]>,
}

#[derive(Serialize)]
struct ResultFile<'a> {
    errors: &'a [String],
    backend: &'a str,
    build: &'a str,
    svgs: &'a [UsedSvg],
}

/// Runs a demo twice, with and without its texts, and returns what went wrong.
fn capture(
    paths: &Paths,
    list: &List,
    demo: &'static Demo,
    entry: &Entry,
    build: &str,
) -> Result<Vec<String>, Box<dyn Error>> {
    let directory = paths.root.join("target/demos/rpixi/r_n").join(demo.id);
    if directory.exists() {
        fs::remove_dir_all(&directory)?;
    }
    fs::create_dir_all(&directory)?;
    let mut errors = Vec::new();
    let mut backend = String::new();
    let mut svgs = Vec::new();
    for has_texts in [true, false] {
        let mut shots = Vec::new();
        let drawing = AssertUnwindSafe(|| {
            pollster::block_on(draw(paths, list, demo, entry, has_texts, &mut shots))
        });
        let mut found = match catch_unwind(drawing) {
            Ok(Ok(run)) => {
                backend = run.backend;
                svgs = run.svgs;
                Vec::new()
            }
            Ok(Err(error)) => vec![error.to_string()],
            Err(_) => vec!["it panicked".to_owned()],
        };
        found.extend(take_errors());
        let when = if has_texts { "" } else { "without texts: " };
        errors.extend(found.iter().map(|error| format!("{when}{error}")));
        for shot in shots {
            let end = if has_texts { "" } else { "-plain" };
            let base = directory.join(format!("{}{end}", shot.step));
            let save = |path, image: &CapturedImage| {
                image::save_buffer(
                    path,
                    &image.pixels,
                    image.width,
                    image.height,
                    image::ExtendedColorType::Rgba8,
                )
            };
            save(base.with_extension("png"), &shot.image)?;
            if let Some(page) = &shot.page {
                save(directory.join(format!("{}-page{end}.png", shot.step)), page)?;
            }
            if has_texts {
                let description = ShotFile {
                    background: shot.background,
                    texts: &shot.texts,
                    place: shot.page.as_ref().map(|_| [0, 0, 1]),
                };
                let json = serde_json::to_string_pretty(&description)?;
                fs::write(base.with_extension("json"), json)?;
            }
        }
    }
    let result = ResultFile {
        errors: &errors,
        backend: &backend,
        build,
        svgs: &svgs,
    };
    let json = serde_json::to_string_pretty(&result)?;
    fs::write(directory.join("result.json"), json)?;
    Ok(errors)
}

struct Run {
    backend: String,
    svgs: Vec<UsedSvg>,
}

async fn draw(
    paths: &Paths,
    list: &List,
    demo: &'static Demo,
    entry: &Entry,
    has_texts: bool,
    shots: &mut Vec<Shot>,
) -> Result<Run, Box<dyn Error>> {
    let mut platform = NativePlatform::new().mount(REFERENCE, &paths.reference);
    for (address, directory) in REMOTE {
        platform = platform.mount(address, paths.reference.join(directory));
    }
    let rasterized = Rasterized::open(&paths.root, &paths.reference, entry)?;
    let fonts = list.fonts_of(entry).into_iter();
    let mut player = Player::open(PlayerOptions {
        demo,
        screen: None,
        offscreen: Offscreen::Picture,
        backends: wgpu::Backends::PRIMARY,
        size: SIZE,
        copies: 1,
        input: entry.input.clone(),
        has_texts,
        assets: Assets::with_platform(rasterized.platform(platform)),
        fonts: fonts
            .map(|(file, descriptor)| (format!("{REFERENCE}{file}"), descriptor))
            .collect(),
    })
    .await?;
    for step in 1..=entry.shots.iter().copied().max().unwrap_or(0) {
        player.prepare(step).await?;
        player.frame()?;
        if entry.shots.contains(&step) {
            let (image, page) = player.desktop_pictures(demo, has_texts).await?;
            shots.push(Shot {
                step,
                image,
                page,
                background: player.background(),
                texts: player.describe_texts()?,
            });
        }
        player.settled().await;
    }
    let cx = player.app().context();
    let renderer = cx.app.wgpu().ok_or("this is not the renderer of rpixi")?;
    Ok(Run {
        backend: match renderer.info().backend {
            Backend::Metal => "metal".to_owned(),
            other => format!("{other:?}").to_lowercase(),
        },
        svgs: rasterized.used(),
    })
}
