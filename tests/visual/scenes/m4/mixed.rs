// Ported from PixiJS v8.24.0 tests/visual/scenes/container/{cache-as-texture,display-status-visual,invisible-stage-test,
// visible-stage-control}.scene.ts and tests/visual/scenes/text-bitmap/{bitmap-text-dynamic-scaling,
// bitmap-text-lineheight,bitmap-text-stroke}.scene.ts (MIT, see THIRD_PARTY_NOTICES.md).
//! Scenes that are not about text itself, and bitmap texts next to others.

use rpixi_core::graphics::Graphics;
use rpixi_core::interface::{CacheOptions, NodeId, NodeKind, View};
use rpixi_core::math::Point;
use rpixi_text::bitmap_library::BitmapFontInstallOptions;
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::style::{FontStyle, TextAlign, TextStyle};
use rpixi_text::text::Text;

use super::{
    LOADED, SANS, TC, add_bitmap, add_frame, add_test_fonts, add_view, failed, filled,
    load_variable, stroked, style,
};
use crate::engine::{SceneError, Setup};
use crate::rpixi::RpixiStage;
use crate::scene::Scene;

fn colored(font_size: f32, color: u32) -> TextStyle {
    TextStyle {
        fill: filled(color),
        ..style(SANS, font_size)
    }
}

/// Adds a text in the middle of a point.
fn add_label(
    stage: &mut RpixiStage,
    parent: NodeId,
    text: &str,
    style: TextStyle,
    position: [f32; 2],
) -> Result<(), SceneError> {
    let style = TextStyle {
        align: TextAlign::Center,
        ..style
    };
    let view = Text::new(text, style).with_anchor(Point::new(0.5, 0.5));
    add_to(stage, parent, view, position).map(drop)
}

fn add_to(
    stage: &mut RpixiStage,
    parent: NodeId,
    view: impl View,
    position: [f32; 2],
) -> Result<NodeId, SceneError> {
    let scene = stage.scene();
    let node = scene.create_view(view);
    scene.add_child(parent, node)?;
    scene.set_position(node, position)?;
    Ok(node)
}

fn add_shape(
    stage: &mut RpixiStage,
    parent: NodeId,
    shape: Graphics,
) -> Result<NodeId, SceneError> {
    let scene = stage.scene();
    let node = scene.create(shape);
    scene.add_child(parent, node)?;
    Ok(node)
}

fn add_container(
    stage: &mut RpixiStage,
    parent: NodeId,
    position: [f32; 2],
) -> Result<NodeId, SceneError> {
    let scene = stage.scene();
    let node = scene.create(NodeKind::Container);
    scene.add_child(parent, node)?;
    scene.set_position(node, position)?;
    Ok(node)
}

pub const CACHE_AS_TEXTURE: Scene = Scene::new("cache-as-texture", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        add_test_fonts(stage)?;
        let root = add_container(stage, stage.root, [128.0 / 2.0 - 30.0, 128.0 / 2.0 - 53.0])?;
        stage.scene().set_scale(root, Point::splat(0.7))?;
        let mut last = root;
        let colors = [0xFF_0000, 0x00_FF00, 0x00_00FF, 0xFF_FFFF, 0xCC_FF00];
        for (index, color) in colors.into_iter().enumerate() {
            let container = add_container(stage, last, [100.0, 0.0])?;
            add_to(
                stage,
                container,
                Text::new("hello", colored(32.0, color)),
                [0.0; 2],
            )?;
            let cache = if index == 0 {
                CacheOptions {
                    antialias: Some(true),
                    resolution: Some(2.0),
                    ..CacheOptions::default()
                }
            } else {
                CacheOptions::default()
            };
            let scene = stage.scene();
            scene.set_cache(container, Some(cache))?;
            scene.set_rotation(container, 0.42 * 3.0)?;
            last = container;
        }
        Ok(())
    })
});

pub const DISPLAY_STATUS: Scene = Scene::new("display-status-visual", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        add_test_fonts(stage)?;
        let (width, height, padding) = (150.0, 120.0, 10.0);
        let panel = |stage: &mut RpixiStage, column: f32, row: f32, color: u32, label: &str| {
            let position = [
                padding + column * (width + padding),
                padding + row * (height + padding),
            ];
            let node = add_container(stage, stage.root, position)?;
            let background = Graphics::new();
            background
                .round_rect(0.0, 0.0, width, height, 10.0)
                .fill(filled(color));
            add_shape(stage, node, background)?;
            let position = [width / 2.0, height - 25.0];
            add_label(stage, node, label, colored(12.0, 0xFF_FFFF), position)?;
            Ok::<_, SceneError>(node)
        };
        let content = |stage: &mut RpixiStage, panel, x, [width, height]: [f32; 2], color: u32| {
            let shape = Graphics::new();
            let radius = if width > 30.0 { 5.0 } else { 3.0 };
            shape
                .round_rect(x, 30.0, width, height, radius)
                .fill(filled(color));
            add_shape(stage, panel, shape)
        };
        let (large, small) = ([60.0, 40.0], [25.0, 20.0]);
        let normal = panel(stage, 0.0, 0.0, 0x2C_3E50, "Visible Stage\nVisible Content")?;
        content(stage, normal, 20.0, large, 0xE7_4C3C)?;

        let invisible = panel(stage, 1.0, 0.0, 0x34_495E, "Visible Stage\nInvisible Child")?;
        let shape = content(stage, invisible, 20.0, large, 0xF3_9C12)?;
        stage.scene().set_visible(shape, false)?;

        let transparent = panel(stage, 0.0, 1.0, 0x8E_44AD, "Visible Stage\nAlpha = 0")?;
        let shape = content(stage, transparent, 20.0, large, 0x27_AE60)?;
        stage.scene().set_alpha(shape, 0.0)?;

        let group = panel(stage, 1.0, 1.0, 0x16_A085, "Render Group\nMixed Visibility")?;
        stage.scene().set_render_group(group, true)?;
        content(stage, group, 20.0, small, 0xF1_C40F)?;
        let shape = content(stage, group, 55.0, small, 0xE6_7E22)?;
        stage.scene().set_visible(shape, false)?;
        let shape = content(stage, group, 90.0, small, 0x9B_59B6)?;
        stage.scene().set_alpha(shape, 0.5)?;

        let (x, y) = (width + padding * 1.5, height * 2.0 + padding * 4.0);
        for (text, style, y) in [
            (
                "Display Status Visual Test",
                TextStyle {
                    font_weight: 700,
                    ..colored(16.0, 0xFF_FFFF)
                },
                y,
            ),
            (
                "Top-left: Normal visible\nTop-right:\n            Child invisible\n\
                 Bottom-left: Alpha=0\nBottom-right:\n            Mixed visibility",
                colored(11.0, 0xCC_CCCC),
                y + 25.0,
            ),
        ] {
            let style = TextStyle {
                align: TextAlign::Center,
                ..style
            };
            let view = Text::new(text, style).with_anchor(Point::new(0.5, 0.0));
            add_view(stage, view, [x, y])?;
        }
        Ok(())
    })
});

pub const INVISIBLE_STAGE: Scene = Scene::new("invisible-stage-test", |cx| {
    Box::pin(async { invisible_stage(&mut cx.stage, false) })
})
.control(|cx| Box::pin(async { invisible_stage(&mut cx.stage, true) }));

fn invisible_stage(stage: &mut RpixiStage, is_visible: bool) -> Result<(), SceneError> {
    add_test_fonts(stage)?;
    let root = stage.root;
    let background = Graphics::new();
    background
        .rect(0.0, 0.0, 400.0, 300.0)
        .fill(filled(0xFF_0000));
    add_shape(stage, root, background)?;
    let circle = Graphics::new();
    circle.circle(200.0, 150.0, 80.0).fill(filled(0x00_FF00));
    add_shape(stage, root, circle)?;
    let style = TextStyle {
        font_weight: 700,
        stroke: stroked("black", 2.0),
        ..colored(24.0, 0xFF_FFFF)
    };
    let text = "IF YOU SEE THIS RED/GREEN,\nTHE FIX IS NOT WORKING!";
    add_label(stage, root, text, style, [200.0, 100.0])?;
    for index in 0..5 {
        let shape = Graphics::new();
        shape
            .round_rect(50.0 + index as f32 * 60.0, 200.0, 50.0, 50.0, 10.0)
            .fill(filled(0xFF_FF00));
        add_shape(stage, root, shape)?;
    }
    Ok(stage.scene().set_visible(root, is_visible)?)
}

/// Upstream begins the title with a check mark, which none of the fonts has. This character is in the second one.
pub const VISIBLE_STAGE: Scene = Scene::new("visible-stage-control", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        add_test_fonts(stage)?;
        let root = stage.root;
        for (color, alpha) in [(0x1A_1A2E, 1.0), (0x16_213E, 0.7)] {
            let shape = Graphics::new();
            let fill = rpixi_core::interface::FillStyle {
                alpha,
                ..filled(color)
            };
            shape.rect(0.0, 0.0, 400.0, 300.0).fill(fill);
            add_shape(stage, root, shape)?;
        }
        let title = TextStyle {
            font_family: vec![SANS.to_owned(), TC.to_owned()],
            font_weight: 700,
            letter_spacing: 2.0,
            ..colored(28.0, 0x00_FF88)
        };
        add_label(
            stage,
            root,
            "正 STAGE VISIBILITY TEST",
            title,
            [200.0, 30.0],
        )?;
        let subtitle = TextStyle {
            font_style: FontStyle::Italic,
            ..colored(14.0, 0xCC_CCCC)
        };
        let text = "All elements should be visible and rendering correctly";
        add_label(stage, root, text, subtitle, [200.0, 65.0])?;
        // Everything else is outside of the picture, but for a part of the first box.
        for (radius, color) in [(45.0, 0x0E_A5E9), (30.0, 0x38_BDF8), (15.0, 0x87_CEEB)] {
            let circle = Graphics::new();
            circle.circle(200.0, 170.0, radius).fill(filled(color));
            add_shape(stage, root, circle)?;
        }
        Ok(())
    })
});

pub const DYNAMIC_SCALING: Scene = Scene::new("bitmap-text-dynamic-scaling", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        add_test_fonts(stage)?;
        let mut y = 0.0;
        for size in (8..=32_u8).step_by(2) {
            y += f32::from(size);
            let (text, style) = (format!("Hello {size}"), style(SANS, f32::from(size)));
            add_bitmap(stage, &text, style.clone(), [10.0, y])?;
            add_view(stage, Text::new(text, style), [150.0, y])?;
        }
        Ok(())
    })
})
.setup(Setup {
    width: 300,
    height: 300,
    ..Setup::DEFAULT
});

pub const LINE_HEIGHT: Scene = Scene::new("bitmap-text-lineheight", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        add_test_fonts(stage)?;
        let style = |family, color: u32| TextStyle {
            fill: filled(color),
            line_height: 40.0,
            ..style(family, 12.0)
        };
        let view = Text::new("Test\nHello\nText", style(SANS, 0xFF_FFFF));
        let node = add_view(stage, view, [2.0, 2.0])?;
        add_frame(stage, node, 0xFF_FFFF, 1.0)?;

        let font = TextStyle {
            line_height: 10.0,
            ..super::style(SANS, 26.0)
        };
        let options = BitmapFontInstallOptions::new("Custom", font);
        let installed = stage.app.context().install_bitmap_font(&options);
        installed.map_err(failed)?;
        for (text, family, color, x) in [
            ("Test\nHello\nCustom", "Custom", 0, 36.0),
            ("Test\nHello\nArial", SANS, 0xFF_FF00, 85.0),
        ] {
            let view = BitmapText::new(text, style(family, color));
            let node = add_view(stage, view, [x, 2.0])?;
            add_frame(stage, node, color, 1.0)?;
        }
        Ok(())
    })
});

pub const STROKE: Scene = Scene::new("bitmap-text-stroke", |cx| {
    Box::pin(async {
        let stage = &mut cx.stage;
        load_variable(stage).await?;
        let style = TextStyle {
            letter_spacing: 5.0,
            stroke: stroked("#ff0000", 4.0),
            ..style(LOADED, 35.0)
        };
        let view = Text::new(
            "Canvas",
            TextStyle {
                line_height: 20.0,
                ..style.clone()
            },
        );
        add_view(stage, view, [0.0; 2])?;
        add_bitmap(stage, "Canvas", style, [0.0, 30.0]).map(drop)
    })
});
