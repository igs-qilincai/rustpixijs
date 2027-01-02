// Recreated from the appearance and behavior of the pixijs-site events_visible-changed demo.

use std::cell::Cell;
use std::rc::Rc;

use rpixi::app::{Context, UpdatePriority};
use rpixi::assets::UnresolvedAsset;
use rpixi_core::graphics::Graphics;

use rpixi_core::interface::{FillStyle, NodeId, NodeKind, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::{NodeEventKind, Scene, Sprite};
use rpixi_text::style::DropShadow;
use rpixi_text::text::Text;

use super::graphics_svg_export::sono;
use crate::common::{At, Ease, STANDARD_SETUP, Timeline, get_asset_url, setup};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("events_visible-changed", start).with_setup(STANDARD_SETUP);

const SYMBOLS: [&str; 10] = [
    "star-purple-fill",
    "circle-blue-fill",
    "triangle-orange-fill",
    "pentagon-green-fill",
    "square-pink-fill",
    "star-blue-fill",
    "circle-green-fill",
    "triangle-pink-fill",
    "pentagon-purple-fill",
    "square-orange-fill",
];

const COLUMNS: usize = 8;
const ROWS: usize = 5;
const COUNT: usize = COLUMNS * ROWS;

pub(super) fn white(size: f32, weight: u16) -> rpixi_text::style::TextStyle {
    let mut style = sono(size, weight, 0xffffff);
    style.drop_shadow = Some(DropShadow {
        alpha: 0.5,
        blur: 4.,
        distance: 2.,
        ..Default::default()
    });
    style
}

struct CellView {
    tile: NodeId,
    glint: NodeId,
    since: Rc<Cell<f64>>,
}

impl CellView {
    fn watch(
        scene: &mut Scene,
        parent: NodeId,
        texture: Texture,
        i: usize,
        total: Rc<Cell<usize>>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let tile = scene.create(NodeKind::Container);
        scene.add_child(parent, tile)?;
        scene.set_position(
            tile,
            [
                325. + 80. * (i % COLUMNS) as f32,
                185. + 80. * (i / COLUMNS) as f32,
            ],
        )?;
        let g = Graphics::new();
        g.round_rect(-4., -4., 78., 78., 10.)
            .fill(FillStyle::new(0xffffff, 0.25));
        let glint = scene.create(g);
        scene.set_alpha(glint, 0.)?;
        scene.add_child(tile, glint)?;
        let mut sprite = Sprite::new(texture);
        sprite.set_anchor(Point::splat(0.5));
        let icon = scene.create(sprite);
        scene.set_position(icon, [35., 35.])?;
        scene.set_size(icon, Point::splat(70.))?;
        scene.add_child(tile, icon)?;
        // Setting the initial state before subscribing keeps it out of the count.
        scene.set_visible(tile, false)?;
        let since = Rc::new(Cell::new(f64::INFINITY));
        let flash = Rc::clone(&since);
        scene.listen(
            tile,
            NodeEventKind::VisibleChanged,
            Box::new(move |scene, node, _| {
                total.set(total.get() + 1);
                if scene.visible(node) {
                    flash.set(0.);
                }
            }),
        )?;
        Ok(Self { tile, glint, since })
    }

    fn animate(&self, scene: &mut Scene, dt: f64) -> DemoResult {
        let t = self.since.get();
        if t.is_finite() {
            let p = (t / 0.4).min(1.);
            scene.set_alpha(self.glint, Ease::Power1Out.value(1., 0., p) as f32)?;
            let scale = Ease::BackOut(2.).value(1.2, 1., (t / 0.3).min(1.)) as f32;
            scene.set_scale(self.tile, Point::splat(scale))?;
            self.since.set(if p >= 1. { f64::INFINITY } else { t + dt });
        }
        Ok(())
    }
}

type Changes = Vec<(usize, bool)>;

fn sequence() -> Timeline<Changes> {
    let mut timeline = Timeline::<Changes>::default();
    for (phase, time, show, interval) in [
        ("show", 0., true, 0.08),
        ("hide", 1.68, false, 0.08),
        ("return", 3.16, true, 0.06),
    ] {
        timeline.label(phase, At::Seconds(time));
        for i in 0..COUNT {
            let diagonal = i % COLUMNS + i / COLUMNS;
            let wave = if show {
                diagonal
            } else {
                COLUMNS + ROWS - 2 - diagonal
            };
            timeline.call(At::Label(phase, wave as f64 * interval), move |pending| {
                pending.push((i, show))
            });
        }
    }
    timeline
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let assets = SYMBOLS.map(|name| UnresolvedAsset::new(get_asset_url(name)).with_alias(name));
    setup(cx, demo, assets, |cx, app, loaded| {
        let stage = cx.scene.create(NodeKind::Container);
        cx.scene.add_child(app.stage(), stage)?;
        let label =
            Text::new("visibleChanged events: 0", white(28., 700)).with_anchor(Point::new(0., 1.));
        let title = cx.scene.create_view(label);
        // Only the original counter width sets the left edge.
        let width = cx.scene.width(title)?;
        cx.scene.set_position(title, [640. - width / 2., 145.])?;
        cx.scene.add_child(stage, title)?;
        let total = Rc::new(Cell::new(0));
        let mut tiles = Vec::with_capacity(COUNT);
        for i in 0..COUNT {
            let texture = loaded.get::<Texture>(SYMBOLS[i % SYMBOLS.len()])?;
            tiles.push(CellView::watch(
                cx.scene,
                stage,
                texture,
                i,
                Rc::clone(&total),
            )?);
        }
        let mut timeline = sequence();
        let mut changes = Vec::new();
        app.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
            let dt = tick.delta_ms / 1000.;
            timeline.advance(&mut changes, dt);
            let before = total.get();
            for (i, show) in changes.drain(..) {
                cx.scene.set_visible(tiles[i].tile, show)?;
            }
            if before != total.get() {
                cx.scene
                    .view_mut::<Text>(title)
                    .ok_or("missing event count")?
                    .set_text(format!("visibleChanged events: {}", total.get()));
            }
            for tile in &tiles {
                tile.animate(cx.scene, dt)?;
            }
            Ok(())
        });
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagonal_waves_change_each_cell_once_per_pass() {
        let mut wave = sequence();
        let mut events = Vec::new();
        let mut shown = [false; COUNT];
        let mut count = 0;
        for frame in 1..=260 {
            wave.advance(&mut events, 1. / 60.);
            for (index, value) in events.drain(..) {
                assert_ne!(shown[index], value);
                shown[index] = value;
                count += 1;
            }
            match frame {
                30 => assert_eq!(count, 25),
                60 => assert_eq!(count, 40),
                200 => assert_eq!(count, 86),
                260 => assert_eq!(count, 120),
                _ => {}
            }
        }
        assert!(shown.into_iter().all(|visible| visible));
    }
}
