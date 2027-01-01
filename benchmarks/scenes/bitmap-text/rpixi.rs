//! Labels with the letters of a prepared font. `pixi.js` has the same with PixiJS.

use rpixi::app::Context;
use rpixi_core::interface::{NodeId, Texture, TextureDescriptor};
use rpixi_text::bitmap_font::BitmapFontData;
use rpixi_text::bitmap_library::BitmapFontLibrary;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::style::TextStyle;
use serde::Deserialize;

use crate::random::{Random, number_of};
use crate::scene::{Content, Create, Error, Options, SIZE};

pub const CREATE: Option<Create> = Some(create);

#[derive(Deserialize)]
struct Params {
    changes: bool,
}

struct Labels {
    labels: Vec<NodeId>,
    changes: bool,
}

fn create(
    cx: &mut Context<'_>,
    stage: NodeId,
    options: &Options,
) -> Result<Box<dyn Content>, Error> {
    let Params { changes } = options.params()?;
    add_font(cx, options)?;
    let style = TextStyle {
        font_family: vec!["Pixels".to_owned()],
        font_size: 16.0,
        ..BitmapText::default_style()
    };
    let mut random = Random::new(6);
    let mut labels = Vec::with_capacity(options.count);
    for index in 0..options.count {
        let text = format_args!("Label {index}\nframe 0");
        let label = cx.scene.create_view(BitmapText::new(text, style.clone()));
        let x = random.between(0.0, f64::from(SIZE[0]) - 140.0).floor();
        let y = random.between(0.0, f64::from(SIZE[1]) - 36.0).floor();
        cx.scene.set_position(label, [x as f32, y as f32])?;
        cx.scene.add_child(stage, label)?;
        labels.push(label);
    }
    Ok(Box::new(Labels { labels, changes }))
}

/// What loading the font would do. The page has a character for each pixel.
fn add_font(cx: &mut Context<'_>, options: &Options) -> Result<(), Error> {
    let page = str::from_utf8(options.file("page")?)?;
    let [width, height] = [
        page.lines().next().map_or(0, str::len),
        page.lines().count(),
    ];
    let pixels = page.lines().flat_map(str::bytes);
    let pixels = pixels.flat_map(|pixel| if pixel == b'#' { [255; 4] } else { [0; 4] });
    let size = TextureDescriptor::new(width as u32, height as u32);
    let source = cx.scene.textures.create(size, pixels.collect())?;
    let data = BitmapFontData::parse(str::from_utf8(options.file("font")?)?)?;
    let mut fonts = cx.scene.resources.get_mut::<BitmapFontLibrary>()?;
    let names = [data.font_family.clone()];
    fonts.add(
        names,
        &data,
        vec![Texture::from(source)],
        &mut cx.scene.textures,
    );
    Ok(())
}

impl Content for Labels {
    fn change(&mut self, cx: &mut Context<'_>, step: u32) -> Result<(), Error> {
        if !self.changes {
            return Ok(());
        }
        let count = self.labels.len();
        for (index, label) in self.labels.iter().enumerate() {
            let number = number_of(step, index, count);
            let label = cx.scene.view_mut::<BitmapText>(*label);
            let label = label.ok_or("a label is missing")?;
            label.set_text(format_args!("Label {index}\nframe {number}"));
        }
        Ok(())
    }
}
