// Ported from PixiJS v8.24.0 examples/rendering_render-layer/{index,Fish,CharacterUI}.ts (MIT, see THIRD_PARTY_NOTICES.md).
use rpixi::app::Context;
use rpixi::assets::LoadedAssets;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    Effects, FillStyle, NodeId, NodeKind, SamplerStyle, ScaleMode, Texture, WrapMode,
};
use rpixi_core::math::Point;
use rpixi_core::objects::TilingSprite;
use rpixi_core::scene::{RenderLayer, Scene, Sprite};
use rpixi_render::filter::DisplacementFilter;
use rpixi_text::style::TextStyle;
use rpixi_text::text::Text;
use std::f64::consts::{PI, TAU};

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

const WIDTH: f32 = 630.;
const HEIGHT: f32 = 410.;
pub const DEMO: Demo = Demo::new("rendering_render-layer", start).with_setup(Setup {
    size: Some([WIDTH, HEIGHT]),
    antialias: true,
    ..Setup::DEFAULT
});

const ASSETS: [&str; 5] = [
    "https://pixijs.com/assets/pond/displacement_BG.jpg",
    "https://pixijs.com/assets/pond/overlay.png",
    "https://pixijs.com/assets/pond/displacement_map.png",
    "https://pixijs.com/assets/pond/displacement_fish1.png",
    "https://pixijs.com/assets/pond/displacement_fish2.png",
];

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    #[cfg(target_arch = "wasm32")]
    demo.canvas()?
        .set_attribute(
            "style",
            "position:absolute;left:calc(50% - 315px);top:calc(50% - 205px)",
        )
        .map_err(|_| "could not center the pond")?;
    let images = cx.app.assets.load_all(ASSETS, Default::default());
    let app = demo.clone();
    demo.wait_for(cx, images, move |cx, images| swarm(cx, &app, &images));
    Ok(())
}

struct Fish {
    node: NodeId,
    body: NodeId,
    speed: f64,
    direction: f64,
    x: f64,
    y: f64,
}

fn wrap(value: f64, size: f32) -> f64 {
    let size = f64::from(size);
    if value > size + 100. {
        value - (size + 200.)
    } else if value < -100. {
        value + (size + 200.)
    } else {
        value
    }
}

impl Fish {
    fn swim(&mut self, scene: &mut Scene) -> DemoResult {
        self.direction += 0.001;
        scene.set_rotation(self.body, (PI - self.direction) as f32)?;
        self.x = wrap(self.x + self.speed * (-self.direction).cos(), WIDTH);
        self.y = wrap(self.y + self.speed * (-self.direction).sin(), HEIGHT);
        scene.set_position(self.node, [self.x as f32, self.y as f32])?;
        Ok(())
    }
}

fn name_tag(scene: &mut Scene, fish: NodeId, layer: NodeId, name: &str) -> DemoResult {
    let tag = scene.create(NodeKind::Container);
    let style = TextStyle {
        font_size: 16.,
        fill: FillStyle::new(0, 1.),
        ..TextStyle::default()
    };
    let label = Text::new(name, style)
        .with_resolution(2.)
        .with_anchor(Point::splat(0.5));
    let label = scene.create_view(label);
    let size = scene.size(label)?;
    let bg = Graphics::new();
    bg.round_rect(
        -size.x / 2. - 10.,
        -size.y / 2. - 10.,
        size.x + 20.,
        size.y + 20.,
        20.,
    )
    .fill(0xffff00);
    let bg = scene.create(bg);
    scene.add_child(tag, bg)?;
    scene.add_child(tag, label)?;
    scene.add_child(fish, tag)?;
    // Inherit the fish transform, then draw on top of the filtered pond.
    scene.attach_to_layer(layer, tag)?;
    Ok(())
}

fn swarm(cx: &mut Context<'_>, demo: &DemoApp, images: &LoadedAssets) -> DemoResult {
    let scene = &mut *cx.scene;
    let [background, overlay, map, a, b] = ASSETS;
    let pond = scene.create(NodeKind::Container);
    let background = scene.create(Sprite::new(images.get::<Texture>(background)?));
    scene.add_child(pond, background)?;
    scene.add_child(demo.stage(), pond)?;
    let map = images.get::<Texture>(map)?;
    scene.textures.set_style(
        map.source(),
        SamplerStyle::new(WrapMode::Repeat, ScaleMode::Linear),
    )?;
    let map = scene.create(Sprite::new(map));
    scene.add_child(pond, map)?;
    let filter = DisplacementFilter::new(scene, map).ok_or("missing displacement sprite")?;
    filter.set_scale([40.; 2]);
    scene.set_effects(
        pond,
        Effects {
            filters: Some([filter.filter()].into()),
            ..Effects::default()
        },
    )?;

    let layer = scene.create(RenderLayer::new());
    let names = [
        "Alice", "Bob", "Caroline", "David", "Ellie", "Frank", "Gloria", "Henry", "Isabel", "Jack",
    ];
    let mut fishes = Vec::with_capacity(names.len());
    for (i, name) in names.into_iter().enumerate() {
        let node = scene.create(NodeKind::Container);
        let mut sprite = Sprite::new(images.get::<Texture>([a, b][i % 2])?);
        sprite.set_anchor(Point::splat(0.5));
        let body = scene.create(sprite);
        scene.add_child(node, body)?;
        scene.add_child(pond, node)?;
        let fish = Fish {
            node,
            body,
            speed: 1. + demo.random(),
            direction: demo.random() * TAU,
            x: demo.random() * f64::from(WIDTH),
            y: demo.random() * f64::from(HEIGHT),
        };
        scene.set_position(node, [fish.x as f32, fish.y as f32])?;
        name_tag(scene, node, layer, name)?;
        fishes.push(fish);
    }
    let water = TilingSprite::new(images.get::<Texture>(overlay)?, WIDTH, HEIGHT);
    let water = scene.create_view(water);
    scene.add_child(pond, water)?;
    scene.add_child(demo.stage(), layer)?;
    let mut drift = 0.;
    demo.on_tick(cx, move |cx, _| {
        drift += 0.5;
        let offset = Point::splat(drift);
        cx.scene
            .view_mut::<TilingSprite>(water)
            .ok_or("missing pond overlay")?
            .tile_position = offset;
        cx.scene.set_position(map, offset)?;
        for fish in &mut fishes {
            fish.swim(cx.scene)?;
        }
        Ok(())
    });
    Ok(())
}

#[test]
fn fish_wrap_outside_the_pond_preserving_their_excess_motion() {
    assert_eq!(wrap(730., WIDTH), 730.);
    assert_eq!(wrap(730.25, WIDTH), -99.75);
    assert_eq!(wrap(-100., HEIGHT), -100.);
    assert_eq!(wrap(-101.5, HEIGHT), 508.5);
}
