//! Labels with the letters of a font file. `pixi.js` has the same with PixiJS.

use rpixi::app::Context;
use rpixi_core::interface::NodeId;
use rpixi_text::font::{FontDescriptor, FontLibrary};
use rpixi_text::style::{FillStyle, TextStyle};
use rpixi_text::text::Text;
use serde::Deserialize;

use crate::random::{Random, number_of};
use crate::scene::{Block, Content, Create, Error, Options, SIZE};

pub const CREATE: Option<Create> = Some(create);

const FAMILY: &str = "Rpixi Test Sans";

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
    let font = options.file("font")?.to_vec();
    let mut fonts = cx.scene.resources.get_mut::<FontLibrary>()?;
    fonts.add(font, &FontDescriptor::default())?;
    drop(fonts);
    let style = TextStyle {
        font_family: vec![FAMILY.to_owned()],
        font_size: 20.0,
        // White. The default is black.
        fill: FillStyle::default(),
        ..TextStyle::default()
    };
    let mut random = Random::new(7);
    let mut labels = Vec::with_capacity(options.count);
    for index in 0..options.count {
        let text = format_args!("Label {index}\nframe 0");
        let label = cx.scene.create_view(Text::new(text, style.clone()));
        let x = random.between(0.0, f64::from(SIZE[0]) - 130.0).floor();
        let y = random.between(0.0, f64::from(SIZE[1]) - 56.0).floor();
        cx.scene.set_position(label, [x as f32, y as f32])?;
        cx.scene.add_child(stage, label)?;
        labels.push(label);
    }
    Ok(Box::new(Labels { labels, changes }))
}

impl Content for Labels {
    fn change(&mut self, cx: &mut Context<'_>, step: u32) -> Result<(), Error> {
        if !self.changes {
            return Ok(());
        }
        let count = self.labels.len();
        for (index, label) in self.labels.iter().enumerate() {
            let number = number_of(step, index, count);
            let label = cx.scene.view_mut::<Text>(*label);
            let label = label.ok_or("a label is missing")?;
            label.set_text(format_args!("Label {index}\nframe {number}"));
        }
        Ok(())
    }

    fn blocks(&self, cx: &mut Context<'_>) -> Vec<Block> {
        let block = |label: &NodeId| {
            let size = cx.scene.size(*label).ok()?;
            let text = cx.scene.view::<Text>(*label)?;
            Some(Block {
                text: text.text().to_owned(),
                size: text.style().font_size,
                lines: text.layout().lines.len(),
                width: size.x,
                height: size.y,
            })
        };
        // The driver notices it if some are missing.
        self.labels.iter().filter_map(block).collect()
    }
}
