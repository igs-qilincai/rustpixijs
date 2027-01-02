// Recreated from the appearance and behavior of the pixijs-site text_alignment demo.

use rpixi::app::{Context, UpdatePriority};
use rpixi::assets::UnresolvedAsset;
use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{FillStyle, NodeId, NodeKind};
use rpixi_core::math::Point;
use rpixi_core::scene::Scene;
use rpixi_text::style::{TextAlign, TextStyle};
use rpixi_text::text::Text;

use super::graphics_svg_export::sono;
use crate::common::{At, Ease, Repeat, STANDARD_SETUP, Timeline, Timing, setup};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("text_alignment", start).with_setup(STANDARD_SETUP);

const COLUMN: f32 = 480.;
const LEADING: f32 = 28.;
const BAR: f32 = COLUMN + 16.;
const LEFT: f32 = 400.;
const TOP: f32 = 208.;

struct Mode {
    align: TextAlign,
    name: &'static str,
    color: u32,
    // Phase of the entry, with the initial reveal starting at zero.
    start: f64,
    duration: f64,
}

const LEFT_EDGE: [f32; 2] = [0.66, 0.12];
const MODES: [Mode; 5] = [
    Mode {
        align: TextAlign::Left,
        name: "left",
        color: 0x667788,
        start: 0.,
        duration: 0.45,
    },
    Mode {
        align: TextAlign::Center,
        name: "center",
        color: 0xbb8fce,
        start: 2.05,
        duration: 0.42,
    },
    Mode {
        align: TextAlign::Right,
        name: "right",
        color: 0xf7dc6f,
        start: 3.62,
        duration: 0.42,
    },
    Mode {
        align: TextAlign::Justify,
        name: "justify",
        color: 0x4ecdc4,
        start: 5.19,
        duration: 0.46,
    },
    Mode {
        align: TextAlign::Left,
        name: "left",
        color: 0x667788,
        start: 7.31,
        duration: 0.42,
    },
];

struct Preview {
    panel: NodeId,
    heading: NodeId,
    paragraphs: [NodeId; 2],
    guides: [NodeId; 2],
    markers: Vec<(NodeId, f32)>,
    flash: NodeId,
    dot: NodeId,
    room: f32,
    height: f32,
}

fn add(
    scene: &mut Scene,
    parent: NodeId,
    shape: Graphics,
    x: f32,
    y: f32,
) -> Result<NodeId, Box<dyn std::error::Error>> {
    let node = scene.create(shape);
    scene.set_position(node, [x, y])?;
    scene.add_child(parent, node)?;
    Ok(node)
}

fn tint(scene: &mut Scene, node: NodeId, color: u32) -> DemoResult {
    let [_, r, g, b] = color.to_be_bytes();
    scene.set_tint(node, [r, g, b])?;
    Ok(())
}

fn guide(scene: &mut Scene, parent: NodeId, x: f32) -> Result<NodeId, Box<dyn std::error::Error>> {
    let rect = Graphics::new();
    rect.rect(0., 0., 2., 1.).fill(0xffffff);
    add(scene, parent, rect, x, TOP)
}

fn heading(mode: &Mode) -> String {
    format!("align: '{}'", mode.name)
}

impl Preview {
    fn new(
        scene: &mut Scene,
        parent: NodeId,
        paragraph: &str,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let stage = scene.create(NodeKind::Container);
        scene.add_child(parent, stage)?;
        scene.set_position(stage, [0., 25.])?;

        let guides = [guide(scene, stage, 387.)?, guide(scene, stage, 891.)?];
        let panel = Graphics::new();
        panel
            .round_rect(368., 140., 544., 350., 12.)
            .fill(FillStyle::new(0x1a1a2e, 0.85));
        let panel = add(scene, stage, panel, 0., 0.)?;
        let initial = &MODES[0];
        let heading = scene.create_view(Text::new(heading(initial), sono(18., 700, initial.color)));
        let style = TextStyle {
            line_height: LEADING,
            word_wrap: true,
            word_wrap_width: COLUMN,
            ..sono(17., 400, 0xccccdd)
        };
        let paragraphs =
            [style.clone(), style].map(|style| scene.create_view(Text::new(paragraph, style)));
        // Measure after wrapping and before adding the two text layers above the markers.
        let height = scene.height(paragraphs[0])?;
        let lines = &scene
            .view::<Text>(paragraphs[0])
            .ok_or("missing layout")?
            .layout()
            .lines;
        let widths: Vec<_> = lines.iter().map(|l| l.width).collect();
        let room = COLUMN - widths.iter().sum::<f32>() / widths.len().max(1) as f32;
        let mut markers = Vec::with_capacity(widths.len());
        for (i, width) in widths.into_iter().enumerate() {
            let rect = Graphics::new();
            rect.round_rect(0., 0., BAR, 22., 3.)
                .fill(FillStyle::new(0xffffff, 0.16));
            let marker = add(scene, stage, rect, LEFT - 8., TOP + 1. + LEADING * i as f32)?;
            markers.push((marker, width));
        }
        scene.add_child(stage, heading)?;
        for text in paragraphs {
            scene.set_position(text, [LEFT, TOP])?;
            scene.add_child(stage, text)?;
        }
        scene.set_alpha(paragraphs[1], 0.)?;
        let flash = Graphics::new();
        for x in [387., 891.] {
            flash.rect(x, TOP, 2., height).fill(MODES[3].color);
        }
        let flash = add(scene, stage, flash, 0., 0.)?;
        scene.set_alpha(flash, 0.)?;
        let dots = scene.create(NodeKind::Container);
        scene.add_child(stage, dots)?;
        for i in 0..4 {
            let g = Graphics::new();
            g.circle(0., 0., 4.).fill(0x334455);
            add(scene, dots, g, dot_x(i), 479.)?;
        }
        let g = Graphics::new();
        g.circle(0., 0., 5.).fill(0xffffff);
        let dot = add(scene, dots, g, dot_x(0), 479.)?;

        let preview = Self {
            panel,
            heading,
            paragraphs,
            guides,
            markers,
            flash,
            dot,
            room,
            height,
        };
        preview.select(scene, 0)?;
        preview.enter(scene, 0.)?;
        Ok(preview)
    }

    fn select(&self, scene: &mut Scene, index: usize) -> DemoResult {
        let mode = &MODES[index];
        let title = scene
            .view_mut::<Text>(self.heading)
            .ok_or("missing heading")?;
        title.set_text(heading(mode));
        title.style_mut().fill = FillStyle::new(mode.color, 1.);
        scene
            .view_mut::<Text>(self.paragraphs[index % 2])
            .ok_or("missing paragraph")?
            .style_mut()
            .align = mode.align;
        for (node, _) in &self.markers {
            tint(scene, *node, mode.color)?;
        }
        for node in [self.dot, self.guides[0], self.guides[1]] {
            tint(scene, node, mode.color)?;
        }
        Ok(())
    }

    fn enter(&self, scene: &mut Scene, t: f64) -> DemoResult {
        let fade = |delay, duration, ease| sample(t - delay, duration, ease);
        scene.set_alpha(self.panel, fade(0., 0.45, Ease::Power1Out))?;
        for (i, guide) in self.guides.into_iter().enumerate() {
            let delay = 0.08 * (1 + i) as f64;
            let height = self.height * fade(delay, 0.55, Ease::Power2Out);
            scene.set_scale(guide, [1., height])?;
            scene.set_alpha(
                guide,
                lerp(0.12, LEFT_EDGE[i], fade(0.5, 0.34, Ease::SineOut)),
            )?;
        }
        let title = fade(0.18, 0.45, Ease::Power2Out);
        scene.set_position(self.heading, [LEFT, 176. - 6. * title])?;
        scene.set_scale(self.heading, Point::splat(0.96))?;
        scene.set_alpha(self.heading, title)?;
        let body = fade(0.24, 0.45, Ease::Power2Out);
        scene.set_position(self.paragraphs[0], [LEFT, TOP + 4. - 4. * body])?;
        scene.set_alpha(self.paragraphs[0], body)?;
        for (i, &(node, width)) in self.markers.iter().enumerate() {
            let reveal = fade(0.24 + i as f64 * 0.035, 0.46, Ease::Power3Out);
            scene.set_scale(node, [(width + 16.) / BAR * reveal, 1.])?;
        }
        scene.set_alpha(self.dot, fade(0.35, 0.24, Ease::SineOut))?;
        scene.set_scale(
            self.dot,
            Point::splat(1.22 - 0.22 * fade(0.35, 0.38, Ease::BackOut(2.1))),
        )?;
        Ok(())
    }

    fn switch(&self, scene: &mut Scene, index: usize, t: f64) -> DemoResult {
        let old = &MODES[index - 1];
        let new = &MODES[index];
        let p = sample(t, new.duration, Ease::Power3InOut);
        let indicator = sample(t, 0.36, Ease::Power3InOut);
        scene.set_scale(
            self.heading,
            Point::splat(0.96 + 0.04 * sample(t, 0.3, Ease::BackOut(1.7))),
        )?;
        scene.set_position(
            self.dot,
            [lerp(dot_x(index - 1), dot_x(index), indicator), 479.],
        )?;
        scene.set_scale(
            self.dot,
            Point::splat(1.22 - 0.22 * sample(t, 0.36, Ease::BackOut(1.8))),
        )?;
        let from = edges(old.align);
        let to = edges(new.align);
        for (i, node) in self.guides.into_iter().enumerate() {
            scene.set_alpha(node, lerp(from[i], to[i], sample(t, 0.3, Ease::SineOut)))?;
        }
        for (i, &(node, width)) in self.markers.iter().enumerate() {
            let last = i + 1 == self.markers.len();
            let (x0, w0) = bar(old.align, width, last);
            let (x1, w1) = bar(new.align, width, last);
            scene.set_position(
                node,
                [LEFT - 8. + lerp(x0, x1, p), TOP + 1. + LEADING * i as f32],
            )?;
            scene.set_scale(node, [lerp(w0, w1, p), 1.])?;
            if new.align == TextAlign::Justify {
                scene.set_alpha(node, pulse(t - 0.42, i, self.markers.len()))?;
            }
        }
        let distance = (factor(new.align) - factor(old.align)) * self.room;
        let next = self.paragraphs[index % 2];
        let prev = self.paragraphs[1 - index % 2];
        scene.set_alpha(next, p)?;
        scene.set_alpha(prev, 1. - p)?;
        scene.set_position(next, [LEFT - distance * (1. - p), TOP])?;
        scene.set_position(prev, [LEFT + distance * p, TOP + p])?;
        if new.align == TextAlign::Justify {
            let flash = if t < 0.54 {
                sample(t - 0.42, 0.12, Ease::SineOut)
            } else {
                1. - sample(t - 0.54, 0.24, Ease::SineInOut)
            };
            scene.set_alpha(self.flash, flash)?;
        }
        Ok(())
    }
}

// Dim successive lines as they meet both edges, then restore them in reverse.
fn pulse(seconds: f64, line: usize, count: usize) -> f32 {
    let step = 0.015;
    let duration = 0.12;
    let turn = duration + step * (count - 1) as f64;
    let local = seconds.min(2. * turn - seconds) - line as f64 * step;
    1. - 0.16 * sample(local, duration, Ease::SineInOut)
}

fn dot_x(index: usize) -> f32 {
    613. + 18. * (index % 4) as f32
}
fn lerp(a: f32, b: f32, p: f32) -> f32 {
    a + (b - a) * p
}
fn sample(t: f64, duration: f64, ease: Ease) -> f32 {
    let x = Timing::new(duration).at(t.max(0.)).unwrap().progress;
    ease.value(0., 1., x) as f32
}
fn edges(align: TextAlign) -> [f32; 2] {
    match align {
        TextAlign::Left => LEFT_EDGE,
        TextAlign::Center => [0.12, 0.12],
        TextAlign::Right => [0.12, 0.56],
        TextAlign::Justify => [0.66, 0.56],
    }
}
fn factor(align: TextAlign) -> f32 {
    match align {
        TextAlign::Left | TextAlign::Justify => 0.,
        TextAlign::Center => 0.5,
        TextAlign::Right => 1.,
    }
}
fn bar(align: TextAlign, width: f32, last: bool) -> (f32, f32) {
    let justify = align == TextAlign::Justify && !last;
    (
        factor(align) * (COLUMN - width),
        if justify { 1. } else { (width + 16.) / BAR },
    )
}

// Only the switches repeat. After the first reveal, hold the current
// paragraph until the first switch of the next cycle.
const INTRO: f64 = 0.95;
const CYCLE: f64 = 7.73;

fn switches() -> Timeline<usize> {
    let mut timeline = Timeline::default();
    timeline
        .delay(INTRO)
        .call(At::Seconds(0.), |active| *active = 0);
    for (index, mode) in MODES.iter().enumerate().skip(1) {
        timeline.call(At::Seconds(mode.start - INTRO), move |active| {
            *active = index
        });
    }
    let hold = CYCLE - timeline.duration();
    timeline.repeat(Repeat::Forever, false, hold);
    timeline
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    // The paragraph stays in the local reference directory.
    let sample = UnresolvedAsset::new(DemoApp::reference("rpixi-local/text_alignment.txt"))
        .with_alias("paragraph");
    setup(cx, demo, [sample], |cx, app, loaded| {
        let paragraph = loaded.get::<String>("paragraph")?;
        let preview = Preview::new(cx.scene, app.stage(), &paragraph)?;
        let mut timeline = switches();
        let cycle = Timing {
            repeat: Repeat::Forever,
            delay: INTRO,
            ..Timing::new(CYCLE)
        };
        let mut index = 0;
        let mut elapsed = 0.;
        app.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
            let old = index;
            let dt = tick.delta_ms / 1000.;
            timeline.advance(&mut index, dt);
            elapsed += dt;
            if elapsed - dt < INTRO {
                preview.enter(cx.scene, elapsed)?;
            }
            if old != index {
                preview.select(cx.scene, index)?;
                if index == 0 {
                    cx.scene.set_scale(preview.heading, Point::splat(0.96))?;
                    cx.scene.set_scale(preview.dot, Point::splat(1.22))?;
                }
            }
            if index != 0 {
                let age = cycle.at(elapsed).unwrap().time + INTRO - MODES[index].start;
                if age - dt < 1. {
                    preview.switch(cx.scene, index, age)?;
                }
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
    fn switching_repeats_without_replaying_the_entrance() {
        let mut timeline = switches();
        let mut index = 0;
        let mut changes = Vec::new();
        for frame in 1..=1080 {
            let previous = index;
            timeline.advance(&mut index, 1. / 60.);
            if index != previous {
                changes.push((frame, index));
            }
        }
        assert_eq!(
            changes,
            [
                (123, 1),
                (218, 2),
                (312, 3),
                (439, 4),
                (521, 0),
                (587, 1),
                (681, 2),
                (776, 3),
                (903, 4),
                (985, 0),
                (1051, 1)
            ]
        );
    }

    #[test]
    fn the_last_line_dims_last_and_recovers_first() {
        assert_eq!(pulse(0., 0, 8), 1.);
        assert_eq!(pulse(0.06, 0, 8), 0.92);
        assert_eq!(pulse(0.06, 7, 8), 1.);
        assert!(pulse(0.225, 7, 8) < 0.85);
        assert_eq!(pulse(0.39, 7, 8), 1.);
        assert_eq!(pulse(0.39, 0, 8), 0.92);
        assert_eq!(pulse(0.45, 0, 8), 1.);
    }

    #[test]
    fn alignment_changes_the_marker_position_and_justifies_all_but_the_last() {
        assert_eq!(bar(TextAlign::Left, 232., false), (0., 0.5));
        assert_eq!(bar(TextAlign::Center, 232., false), (124., 0.5));
        assert_eq!(bar(TextAlign::Right, 232., false), (248., 0.5));
        assert_eq!(bar(TextAlign::Justify, 232., false), (0., 1.));
        assert_eq!(bar(TextAlign::Justify, 232., true), (0., 0.5));
    }
}
