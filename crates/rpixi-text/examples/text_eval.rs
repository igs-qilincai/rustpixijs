//! Native half of the evaluation. See `EVALUATION.md`.

#[cfg(not(target_arch = "wasm32"))]
#[path = "../eval/atlas.rs"]
mod atlas;
#[cfg(not(target_arch = "wasm32"))]
#[path = "../eval/cases.rs"]
mod cases;
#[cfg(not(target_arch = "wasm32"))]
#[path = "../eval/vector.rs"]
mod vector;

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts");
    let mut fonts = rpixi_text::font::FontLibrary::new();
    for name in cases::FONT_FILES {
        cases::add_font(&mut fonts, std::fs::read(directory.join(name))?);
    }

    let start = std::time::Instant::now();
    let now = || start.elapsed().as_secs_f64() * 1000.0;
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["report"] => print!("{}", cases::report(&mut fonts)),
        ["atlas"] => atlas::report(&mut fonts),
        ["bench"] => print!("{}", cases::bench(&mut fonts, now)),
        ["bench-font", font] => print!("{}", cases::bench_font(&std::fs::read(font)?, now)),
        ["vector", font, text] => vector::compare(&std::fs::read(font)?, text)?,
        _ => {
            return Err(
                "usage: text_eval report | atlas | bench | bench-font FONT | vector FONT TEXT"
                    .into(),
            );
        }
    }
    Ok(())
}
