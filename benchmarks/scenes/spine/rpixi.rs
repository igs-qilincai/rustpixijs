//! One shared Spine export with independent looping tracks. See the README for the license requirement.

use crate::scene::Create;

#[cfg(not(feature = "spine"))]
pub const CREATE: Option<Create> = None;

#[cfg(feature = "spine")]
pub const CREATE: Option<Create> = Some(player::create);

#[cfg(feature = "spine")]
mod player {
    use rpixi::app::Context;
    use rpixi_core::interface::{NodeId, TextureDescriptor};
    use rpixi_spine::{Spine, SpineAtlas, SpineData};
    use serde::Deserialize;

    use crate::scene::{Content, Error, Options, SIZE};

    #[derive(Deserialize)]
    struct Params {
        animation: String,
    }

    struct Players(Vec<NodeId>);

    fn grid(count: usize) -> (usize, [f32; 2]) {
        let [width, height] = SIZE.map(|size| size as f32);
        let columns = (count as f32 * width / height).sqrt().ceil() as usize;
        let cell = [
            width / columns as f32,
            height / count.div_ceil(columns) as f32,
        ];
        (columns, cell)
    }

    fn load(cx: &mut Context<'_>, options: &Options) -> Result<SpineData, Error> {
        let atlas = SpineAtlas::parse(std::str::from_utf8(options.file("atlas")?)?)?;
        let [page] = atlas.pages() else {
            return Err("expected one atlas page".into());
        };
        if page.premultiplied_alpha || page.mipmaps {
            return Err("expected a straight-alpha atlas without mipmaps".into());
        }
        let image =
            image::load_from_memory_with_format(options.file("image")?, image::ImageFormat::Png)?
                .into_rgba8();
        if image.dimensions() != (page.width, page.height) {
            return Err("atlas dimensions do not match its image".into());
        }
        let texture = cx.scene.textures.create(
            TextureDescriptor {
                alpha_mode: page.alpha_mode(),
                style: page.style,
                ..TextureDescriptor::new(page.width, page.height)
            },
            image.into_raw(),
        )?;
        Ok(SpineData::from_skel(
            options.file("skeleton")?,
            &atlas.with_textures(vec![texture])?,
        )?)
    }

    pub(super) fn create(
        cx: &mut Context<'_>,
        stage: NodeId,
        options: &Options,
    ) -> Result<Box<dyn Content>, Error> {
        rpixi_spine::install(cx);
        let Params { animation } = options.params()?;
        let data = load(cx, options)?;
        let bounds = data.sample_bounds(Default::default())?;
        if options.count == 0 || bounds.width <= 0.0 || bounds.height <= 0.0 {
            return Err("empty Spine scene".into());
        }
        let (columns, cell) = grid(options.count);
        let scale = 0.7 * (cell[0] / bounds.width).min(cell[1] / bounds.height);
        let pivot = (
            bounds.x + bounds.width * 0.5,
            bounds.y + bounds.height * 0.5,
        );
        let mut nodes = Vec::with_capacity(options.count);
        for index in 0..options.count {
            let mut spine = Spine::new(&data);
            spine.play(0, &animation, true)?;
            spine.update(index as f32 / 512.0);
            drop(spine.drain_events());
            let node = cx.scene.create_view(spine);
            let x = (index % columns) as f32 + 0.5;
            let y = (index / columns) as f32 + 0.5;
            cx.scene.set_position(node, (x * cell[0], y * cell[1]))?;
            cx.scene.set_pivot(node, pivot)?;
            cx.scene.set_scale(node, (scale, scale))?;
            cx.scene.add_child(stage, node)?;
            nodes.push(node);
        }
        Ok(Box::new(Players(nodes)))
    }

    impl Content for Players {
        fn change(&mut self, cx: &mut Context<'_>, _step: u32) -> Result<(), Error> {
            for &node in &self.0 {
                let spine = cx.scene.view_mut::<Spine>(node).ok_or("missing skeleton")?;
                spine.update(65.0 / 4096.0);
                drop(spine.drain_events());
            }
            Ok(())
        }
    }

    #[test]
    fn the_grid_has_the_same_cell_sizes_as_the_pixi_scene() {
        assert_eq!(grid(10), (5, [256.0, 360.0]));
        assert_eq!(grid(50), (10, [128.0, 144.0]));
        assert_eq!(grid(200), (19, [1280.0 / 19.0, 720.0 / 11.0]));
    }
}
