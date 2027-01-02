// Ported from PixiJS v8.24.0 examples/graphics_smooth-comparison/index.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::f64::consts::{PI, TAU};

use rpixi::app::{Context, UpdatePriority};
use rpixi_core::color::Color;
use rpixi_core::graphics::{Graphics, GraphicsContext, SmoothGraphics};
use rpixi_core::interface::{
    FillStyle, Mask, NodeId, NodeKind, RenderOptions, RenderTarget, SamplerStyle, ScaleMode,
    StrokeStyle, TextureDescriptor, WrapMode,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;
use rpixi_text::style::{DropShadow, TextAlign, TextStyle};
use rpixi_text::text::Text;

use crate::common::{At, Ease, Repeat, STANDARD_SETUP, Timeline, Timing, Tween, setup};
use crate::demo::{Demo, DemoApp, DemoResult};

pub const DEMO: Demo = Demo::new("graphics_smooth-comparison", start).with_setup(STANDARD_SETUP);

const PANEL: u32 = 0x09111a;
const LOUPE: [f32; 2] = [336.0, 256.0];
const ROW: f32 = 334.0;
const SIZE: u32 = 128;
const ZOOM: f32 = 4.0;

/// Shared by the three SmoothGraphics examples.
#[derive(Clone, Copy)]
pub(super) struct Label {
    size: f32,
    color: u32,
    weight: u16,
    line_height: f32,
}

impl Label {
    pub(super) fn new(size: f32, color: u32) -> Self {
        Self {
            size,
            color,
            weight: 600,
            line_height: 0.0,
        }
    }

    pub(super) fn bold(self) -> Self {
        Self {
            weight: 700,
            ..self
        }
    }

    fn spaced(self) -> Self {
        Self {
            line_height: self.size * 1.5,
            ..self
        }
    }

    pub(super) fn add(
        self,
        cx: &mut Context<'_>,
        parent: NodeId,
        position: [f32; 2],
        text: &str,
    ) -> Result<NodeId, Box<dyn std::error::Error>> {
        let style = TextStyle {
            font_family: vec!["Sono".into(), "monospace".into()],
            font_size: self.size,
            font_weight: self.weight,
            line_height: self.line_height,
            fill: FillStyle::new(self.color, 1.0),
            align: TextAlign::Center,
            drop_shadow: Some(DropShadow {
                alpha: 0.45,
                blur: 4.0,
                distance: 2.0,
                ..DropShadow::default()
            }),
            ..TextStyle::default()
        };
        let node = cx
            .scene
            .create_view(Text::new(text, style).with_anchor(Point::splat(0.5)));
        cx.scene.set_position(node, position)?;
        cx.scene.add_child(parent, node)?;
        Ok(node)
    }

    pub(super) fn update(cx: &mut Context<'_>, node: NodeId, value: String) -> DemoResult {
        if !cx
            .scene
            .view::<Text>(node)
            .is_some_and(|text| text.text() == value)
        {
            cx.scene
                .view_mut::<Text>(node)
                .ok_or("missing readout")?
                .set_text(value);
        }
        Ok(())
    }
}

fn dial() -> GraphicsContext {
    let g = GraphicsContext::new();
    let polar =
        |radius: f64, angle: f64| [(radius * angle.cos()) as f32, (radius * angle.sin()) as f32];
    for i in 0..40 {
        let angle = TAU * f64::from(i) / 40.0;
        let [x, y] = polar(if i % 5 == 0 { 48.0 } else { 53.0 }, angle);
        let [u, v] = polar(56.0, angle);
        g.move_to(x, y).line_to(u, v);
    }
    g.stroke(StrokeStyle::new(1.0, FillStyle::new(0xb1e8ff, 0.9)));
    for i in 0..12 {
        let angle = TAU * f64::from(i) / 12.0 + PI / 12.0;
        let [x, y] = polar(16.0, angle);
        let [u, v] = polar(44.0, angle);
        g.move_to(x, y).line_to(u, v);
    }
    g.stroke(StrokeStyle::new(1.0, FillStyle::new(0xffffff, 0.55)));
    g.circle(0.0, 0.0, 58.0)
        .stroke(StrokeStyle::new(1.5, 0x20dcff));
    g.circle(0.0, 0.0, 37.0)
        .stroke(StrokeStyle::new(1.0, FillStyle::new(0xffb9c8, 0.75)));
    g.move_to(-50.0, 22.0)
        .bezier_curve_to(-26.0, -58.0, 26.0, 58.0, 50.0, -22.0, None)
        .stroke(StrokeStyle::new(2.0, 0xffd166));
    g.star(0.0, 0.0, 5, 24.0, 10.0, 0.0)
        .fill(0xff5ea8)
        .stroke(StrokeStyle::new(1.5, 0xffffff));
    for i in 0..6 {
        let [x, y] = polar(44.0, TAU * f64::from(i) / 6.0);
        g.circle(x, y, 2.0).fill(0xffd166);
    }
    g
}

struct Side {
    group: NodeId,
    art: NodeId,
    scene: NodeId,
    options: RenderOptions,
    zoomed: NodeId,
    marker: NodeId,
    center_x: f32,
    thumb: [f32; 2],
}

impl Side {
    fn new(
        cx: &mut Context<'_>,
        parent: NodeId,
        smooth: bool,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let [w, h] = LOUPE;
        let size = SIZE as f32;
        let (x, thumb_x, accent, title, caption) = if smooth {
            (
                660.0,
                660.0 + w + 16.0,
                0xb1e8ff,
                "new SmoothGraphics()",
                "anti-aliased in the shader:\nsmooth edges, even without MSAA",
            )
        } else {
            (
                620.0 - w,
                620.0 - w - 16.0 - size,
                0xffb9c8,
                "new Graphics()",
                "relies on MSAA, which render\ntextures lack: edges stair-step",
            )
        };
        let y = ROW - h / 2.0;
        let center_x = x + w / 2.0;
        let thumb_y = ROW - size / 2.0;

        // No multisampling here. Both sprites on a side share this texture.
        let target = cx.scene.textures.create_target(TextureDescriptor {
            style: SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest),
            antialias: false,
            ..TextureDescriptor::new(SIZE, SIZE)
        })?;
        let options = RenderOptions {
            target: RenderTarget::texture(target),
            clear: Some(Color::new(PANEL)?.to_array()),
            transform: None,
        };
        let scene = cx.scene.create(NodeKind::Container);
        let art = if smooth {
            cx.scene.create_view(SmoothGraphics::from_context(dial()))
        } else {
            cx.scene.create(Graphics::from_context(dial()))
        };
        cx.scene.set_position(art, [size / 2.0; 2])?;
        cx.scene.add_child(scene, art)?;

        let group = cx.scene.create(NodeKind::Container);
        let frame = || {
            let g = Graphics::new();
            g.round_rect(x, y, w, h, 14.0);
            g
        };
        let bg = frame();
        bg.fill(PANEL);
        let background = cx.scene.create(bg);
        let zoomed = cx.scene.create(Sprite::new(target));
        cx.scene.set_scale(zoomed, [ZOOM; 2])?;
        let clip = frame();
        clip.fill(0xffffff);
        let mask = cx.scene.create(clip);
        let edge = frame();
        edge.stroke(StrokeStyle::new(2.0, FillStyle::new(accent, 0.55)));
        let border = cx.scene.create(edge);
        for node in [background, zoomed, mask, border] {
            cx.scene.add_child(group, node)?;
        }
        cx.scene.set_mask(zoomed, Some(Mask::new(mask)))?;
        let tag = Label::new(13.0, accent).spaced();
        tag.add(cx, group, [center_x, y + h + 22.0], "4× texels")?;

        let thumb = cx.scene.create(Sprite::new(target));
        cx.scene.set_position(thumb, [thumb_x, thumb_y])?;
        let outline = Graphics::new();
        outline
            .round_rect(thumb_x - 2.0, thumb_y - 2.0, size + 4.0, size + 4.0, 6.0)
            .stroke(StrokeStyle::new(2.0, FillStyle::new(accent, 0.45)));
        let outline = cx.scene.create(outline);
        let area = Graphics::new();
        area.rect(-w / ZOOM / 2.0, -h / ZOOM / 2.0, w / ZOOM, h / ZOOM)
            .stroke(StrokeStyle::new(1.0, FillStyle::new(0xffffff, 0.85)));
        let marker = cx.scene.create(area);
        for node in [thumb, outline, marker] {
            cx.scene.add_child(group, node)?;
        }
        tag.add(
            cx,
            group,
            [thumb_x + size / 2.0, thumb_y + size + 22.0],
            "texture",
        )?;
        Label::new(20.0, accent)
            .bold()
            .spaced()
            .add(cx, group, [center_x, 164.0], title)?;
        Label::new(14.0, 0xcfd9e5)
            .spaced()
            .add(cx, group, [center_x, 530.0], caption)?;
        cx.scene.add_child(parent, group)?;
        Ok(Self {
            group,
            art,
            scene,
            options,
            zoomed,
            marker,
            center_x,
            thumb: [thumb_x, thumb_y],
        })
    }

    fn draw(
        &self,
        cx: &mut Context<'_>,
        [x, y]: [f64; 2],
        angle: f32,
        progress: f64,
    ) -> DemoResult {
        cx.scene.set_rotation(self.art, angle)?;
        cx.render(self.scene, &self.options)?;
        cx.scene.set_position(
            self.zoomed,
            [self.center_x - x as f32 * ZOOM, ROW - y as f32 * ZOOM],
        )?;
        cx.scene.set_position(
            self.marker,
            [self.thumb[0] + x as f32, self.thumb[1] + y as f32],
        )?;
        cx.scene
            .set_alpha(self.group, Ease::Power2Out.value(0.0, 1.0, progress) as f32)?;
        cx.scene.set_position(
            self.group,
            [0.0, Ease::Power2Out.value(14.0, 0.0, progress) as f32],
        )?;
        Ok(())
    }
}

fn pan() -> Timeline<[f64; 2]> {
    let middle = f64::from(SIZE) / 2.0;
    let [left, top] = LOUPE.map(|length| f64::from(length / ZOOM) / 2.0 + 2.0);
    let (right, bottom) = (f64::from(SIZE) - left, f64::from(SIZE) - top);
    let mut track = Timeline::default();
    track
        .repeat(Repeat::Forever, false, 0.0)
        .defaults(2.4, Ease::SineInOut);
    for [x, y] in [
        [right, top],
        [middle; 2],
        [left, bottom],
        [right, bottom],
        [middle; 2],
    ] {
        type Pan = Tween<[f64; 2]>;
        track.add(At::After(1.2), Pan::to(|p| &mut p[0], x));
        track.add(At::Together, Pan::to(|p| &mut p[1], y));
    }
    track
}

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    setup(cx, demo, [], |cx, demo, _| {
        let stage = demo.stage();
        let sides = [Side::new(cx, stage, false)?, Side::new(cx, stage, true)?];
        Label::new(13.0, 0x9fb6cf).spaced().add(
            cx,
            stage,
            [640.0, 590.0],
            "the same drawing code · two 128×128 RenderTextures, magnified 4×",
        )?;
        let mut view = [f64::from(SIZE) / 2.0; 2];
        let mut track = pan();
        let spin = Timing {
            repeat: Repeat::Forever,
            ..Timing::new(48.0)
        };
        let mut elapsed = 0.0;
        demo.on_tick_with(cx, UpdatePriority::HIGH, move |cx, tick| {
            let dt = tick.delta_ms / 1000.0;
            track.advance(&mut view, dt);
            elapsed += dt;
            let angle = spin
                .at(elapsed)
                .map_or(0.0, |p| Ease::None.value(0.0, TAU, p.progress));
            for (index, side) in sides.iter().enumerate() {
                let entrance = Timing {
                    delay: 0.15 * index as f64,
                    ..Timing::new(0.7)
                };
                let progress = entrance.at(elapsed).map_or(0.0, |p| p.progress);
                side.draw(cx, view, angle as f32, progress)?;
            }
            Ok(())
        });
        Ok(())
    })
}
