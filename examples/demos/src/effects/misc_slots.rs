// Ported from PixiJS v8.24.0 examples/misc_slots.ts (MIT, see THIRD_PARTY_NOTICES.md).
use std::cell::RefCell;
use std::rc::Rc;

use rpixi::app::Context;
use rpixi::events::{Cursor, EventType, SceneEvents};
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{
    ColorStop, Effects, EventMode, FillStyle, Gradient, GradientKind, GradientOptions, NodeId,
    NodeKind, Paint, StrokeStyle, Texture,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_render::filter::BlurFilter;
use rpixi_text::style::{DropShadow, FontStyle, TextStyle};
use rpixi_text::text::Text;

use crate::common::Ease;
use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("misc_slots", start).with_setup(Setup {
    background: "#1099bb",
    ..Setup::DEFAULT
});

const ASSETS: [&str; 4] = [
    "https://pixijs.com/assets/eggHead.png",
    "https://pixijs.com/assets/flowerTop.png",
    "https://pixijs.com/assets/helmlok.png",
    "https://pixijs.com/assets/skully.png",
];

const SIZE: f32 = 150.;
const WIDTH: f32 = 160.;
const REELS: usize = 5;

struct Spin {
    at: f64,
    from: f64,
    to: f64,
    duration: f64,
}

impl Spin {
    fn new(at: f64, from: f64, index: usize, extra: f64) -> Self {
        let i = index as f64;
        Self {
            at,
            from,
            to: from + 10. + 5. * i + extra,
            duration: 2500. + 600. * (i + extra),
        }
    }

    fn sample(&self, now: f64) -> f64 {
        // Use the common cubic back ease, including the small overshoot.
        let t = Ease::BackOut(0.5).sample(((now - self.at) / self.duration).min(1.));
        self.from * (1. - t) + self.to * t
    }
}

struct Reel {
    symbols: Vec<Symbol>,
    blur: BlurFilter,
    previous: f64,
    position: f64,
    spin: Option<Spin>,
}

struct Symbol {
    node: NodeId,
    x: f32,
    y: f64,
}

fn pick(demo: &DemoApp, textures: &[Texture]) -> Texture {
    textures[(demo.random() * textures.len() as f64) as usize].clone()
}

fn fit(
    cx: &mut Context<'_>,
    node: NodeId,
    texture: &Texture,
) -> Result<f32, Box<dyn std::error::Error>> {
    let size = cx
        .scene
        .textures
        .size(texture.source())
        .ok_or("missing reel texture")?;
    let scale = f64::from(SIZE) / f64::from(size.x.max(size.y));
    cx.scene.set_scale(node, [scale as f32; 2])?;
    Ok(((f64::from(SIZE) - scale * f64::from(size.x)) / 2.).round() as f32)
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let images = cx.app.assets.load_all(ASSETS, Default::default());
    let app = demo.clone();
    demo.wait_for(cx, images, move |cx, images| {
        let textures = ASSETS
            .into_iter()
            .map(|url| images.get::<Texture>(url))
            .collect::<Result<Vec<_>, _>>()?;
        add_reels(cx, &app, textures)
    });
    Ok(())
}

fn add_reels(cx: &mut Context<'_>, demo: &DemoApp, textures: Vec<Texture>) -> DemoResult {
    let stage = demo.stage();
    let screen = demo.screen();
    let margin = (screen.height - SIZE * 3.) / 2.;
    let group = cx.scene.create(NodeKind::Container);
    cx.scene.set_position(
        group,
        [(screen.width - WIDTH * REELS as f32).round(), margin],
    )?;
    let mut reels = Vec::with_capacity(REELS);
    for i in 0..REELS {
        let reel = cx.scene.create(NodeKind::Container);
        cx.scene.set_position(reel, [i as f32 * WIDTH, 0.])?;
        cx.scene.add_child(group, reel)?;
        let blur = BlurFilter::new(0.);
        cx.scene.set_effects(
            reel,
            Effects {
                filters: Some([blur.filter()].into()),
                ..Effects::default()
            },
        )?;
        let mut symbols = Vec::with_capacity(4);
        for j in 0..4 {
            let texture = pick(demo, &textures);
            let node = cx.scene.create(Sprite::new(texture.clone()));
            let x = fit(cx, node, &texture)?;
            let y = j as f32 * SIZE;
            cx.scene.set_position(node, [x, y])?;
            cx.scene.add_child(reel, node)?;
            symbols.push(Symbol {
                node,
                x,
                y: y.into(),
            });
        }
        reels.push(Reel {
            symbols,
            blur,
            previous: 0.,
            position: 0.,
            spin: None,
        });
    }
    cx.scene.add_child(stage, group)?;
    let style = style();
    let mut bottom = group;
    for (y, label) in [
        (0., "PIXI MONSTER SLOTS!"),
        (screen.height - margin, "Spin the wheels!"),
    ] {
        let bar = Graphics::new();
        bar.rect(0., y, screen.width, margin).fill(0);
        let bar = cx.scene.create(bar);
        let text = cx.scene.create_view(Text::new(label, style.clone()));
        let size = cx.scene.size(text)?;
        cx.scene.set_position(
            text,
            [
                ((screen.width - size.x) / 2.).round(),
                y + ((margin - size.y) / 2.).round(),
            ],
        )?;
        cx.scene.add_child(bar, text)?;
        cx.scene.add_child(stage, bar)?;
        bottom = bar;
    }
    cx.scene.set_event_mode(bottom, EventMode::Static)?;
    cx.scene.set_cursor(bottom, Cursor::Pointer)?;
    let reels = Rc::new(RefCell::new(reels));
    let start = Rc::clone(&reels);
    let app = demo.clone();
    demo.on_event(cx, bottom, EventType::PointerDown, move |cx, _| {
        let mut reels = start.borrow_mut();
        if reels[REELS - 1].spin.is_none() {
            for (index, reel) in reels.iter_mut().enumerate() {
                let extra = (app.random() * 3.).floor();
                reel.spin = Some(Spin::new(cx.app.now_ms(), reel.position, index, extra));
            }
        }
        Ok(())
    })?;
    let app = demo.clone();
    let display = Rc::clone(&reels);
    demo.on_tick(cx, move |cx, _| {
        let mut reels = display.borrow_mut();
        for reel in reels.iter_mut() {
            reel.blur
                .set_strength_y(((reel.position - reel.previous) * 8.) as f32);
            reel.previous = reel.position;
            let count = reel.symbols.len() as f64;
            for (j, symbol) in reel.symbols.iter_mut().enumerate() {
                let y = ((reel.position + j as f64) % count) * f64::from(SIZE) - f64::from(SIZE);
                if y < 0. && symbol.y > f64::from(SIZE) {
                    let texture = pick(&app, &textures);
                    cx.scene
                        .view_mut::<Sprite>(symbol.node)
                        .ok_or("missing symbol")?
                        .set_texture(texture.clone());
                    symbol.x = fit(cx, symbol.node, &texture)?;
                }
                cx.scene.set_position(symbol.node, [symbol.x, y as f32])?;
                symbol.y = y;
            }
        }
        Ok(())
    });
    // The second ticker updates the position after the symbols have moved.
    demo.on_tick(cx, move |cx, _| {
        let now = cx.app.now_ms();
        for reel in reels.borrow_mut().iter_mut() {
            if let Some(spin) = &reel.spin {
                reel.position = spin.sample(now);
                if now - spin.at >= spin.duration {
                    reel.spin = None;
                }
            }
        }
        Ok(())
    });
    Ok(())
}

fn style() -> TextStyle {
    let gradient = Gradient::new(
        GradientKind::Linear {
            start: Point::ZERO,
            end: Point::new(0., 2.),
        },
        vec![
            ColorStop {
                offset: 0.,
                color: [1.; 4],
            },
            ColorStop {
                offset: 0.5,
                color: [0., 1., 0.6, 1.],
            },
        ],
        GradientOptions::default(),
    );
    TextStyle {
        font_family: vec!["Arial".into()],
        font_size: 36.,
        font_style: FontStyle::Italic,
        font_weight: 700,
        fill: FillStyle {
            paint: Paint::Gradient(gradient.into()),
            ..FillStyle::default()
        },
        stroke: Some(StrokeStyle::new(5., 0x4a1850)),
        drop_shadow: Some(DropShadow {
            color: [0.; 3],
            angle: std::f32::consts::FRAC_PI_6,
            blur: 4.,
            distance: 6.,
            ..DropShadow::default()
        }),
        word_wrap: true,
        word_wrap_width: 440.,
        ..TextStyle::default()
    }
}

#[test]
fn last_reel_overshoots_then_stops_on_the_target() {
    let spin = Spin::new(200., 4., 4, 2.);
    assert_eq!(spin.duration, 6100.);
    assert_eq!(spin.sample(200.), 4.);
    assert!(spin.sample(5600.) > 36.);
    assert_eq!(spin.sample(6300.), 36.);
    assert_eq!(spin.sample(7000.), 36.);
}
