// Ported from PixiJS v8.24.0 tests/visual/scenes/graphics (MIT, see THIRD_PARTY_NOTICES.md).

use std::f32::consts::FRAC_PI_6;

use rpixi_core::interface::{
    FillStyle, LineCap, NodeKind, Paint, Pattern, Repetition, StrokeStyle, Texture,
    TextureDescriptor, TextureFrame, TextureRegion, TextureSpace, WrapMode,
};
use rpixi_core::math::{GroupD8, Matrix};
use rpixi_core::scene::Sprite;
use rpixi_core::shapes::Rectangle;
use rpixi_render::GenerateTextureOptions;

use super::{graphics, linear, textured, with_wrap};
use crate::engine::{SceneError, Setup};
use crate::scene::{Scene, SceneContext};

use TextureSpace::{Global, Local};

fn pattern(texture: &Texture, space: TextureSpace) -> Pattern {
    Pattern {
        space,
        ..Pattern::new(texture.clone())
    }
}

fn repeated(texture: &Texture, repetition: Repetition) -> Pattern {
    Pattern {
        repetition,
        ..Pattern::new(texture.clone())
    }
}

fn transformed(texture: &Texture, transform: Matrix) -> Pattern {
    Pattern {
        transform,
        ..Pattern::new(texture.clone())
    }
}

const fn scaled(x: f32, y: f32) -> Matrix {
    Matrix::new(x, 0.0, 0.0, y, 0.0, 0.0)
}

pub const GLOBAL_MULTI: Scene = bunny_drawing!("graphics-fill-pattern-global-multi", |g, bunny| {
    let pattern = pattern(&bunny, Global);
    g.rect(0.0, 0.0, 60.0, 60.0).fill(&pattern);
    g.rect(64.0, 64.0, 60.0, 60.0).fill(&pattern);
});

pub const LOCAL_STROKE: Scene = bunny_drawing!("graphics-fill-pattern-local-stroke", |g, bunny| {
    g.rect(14.0, 14.0, 100.0, 100.0)
        .stroke(StrokeStyle::new(12.0, pattern(&bunny, Local)));
});

pub const LOCAL: Scene = bunny_drawing!("graphics-fill-pattern-local", |g, bunny| {
    // One copy for each shape, then four by four, and at last copies that do not depend on the
    // shape.
    let subdivided = Pattern {
        transform: scaled(0.25, 0.25),
        ..pattern(&bunny, Local)
    };
    for (y, pattern) in [
        (0.0, pattern(&bunny, Local)),
        (70.0, subdivided),
        (140.0, pattern(&bunny, Global)),
    ] {
        g.rect(0.0, y, 192.0, 60.0).fill(&pattern);
        g.rect(208.0, y, 48.0, 60.0).fill(&pattern);
    }
})
.setup(Setup::sized(280, 220));

pub const NO_REPEAT: Scene = bunny_drawing!("graphics-fill-pattern-no-repeat", |g, bunny| {
    g.rect(0.0, 0.0, 128.0, 128.0)
        .fill(repeated(&bunny, Repetition::NoRepeat));
});

pub const RECT_VS_CIRCLE: Scene =
    bunny_drawing!("graphics-fill-pattern-rect-vs-circle", |g, bunny| {
        let pattern = pattern(&bunny, Local);
        g.rect(4.0, 34.0, 56.0, 56.0).fill(&pattern);
        g.circle(96.0, 62.0, 30.0).fill(&pattern);
    });

pub const REPEAT_X: Scene = bunny_drawing!("graphics-fill-pattern-repeat-x", |g, bunny| {
    g.rect(0.0, 0.0, 128.0, 128.0)
        .fill(repeated(&bunny, Repetition::RepeatX));
});

pub const REPEAT_Y: Scene = bunny_drawing!("graphics-fill-pattern-repeat-y", |g, bunny| {
    g.rect(0.0, 0.0, 128.0, 128.0)
        .fill(repeated(&bunny, Repetition::RepeatY));
});

pub const REPEAT: Scene = bunny_drawing!("graphics-fill-pattern-repeat", |g, bunny| {
    g.rect(0.0, 0.0, 128.0, 128.0)
        .fill(repeated(&bunny, Repetition::Repeat));
});

pub const ROTATE: Scene = bunny_drawing!("graphics-fill-pattern-rotate", |g, bunny| {
    let mut matrix = Matrix::IDENTITY;
    matrix.rotate(FRAC_PI_6);
    g.rect(0.0, 0.0, 128.0, 128.0)
        .fill(transformed(&bunny, matrix));
});

pub const SCALE: Scene = bunny_drawing!("graphics-fill-pattern-scale", |g, bunny| {
    g.rect(0.0, 0.0, 128.0, 128.0)
        .fill(transformed(&bunny, scaled(2.0, 2.0)));
});

pub const SKEW: Scene = bunny_drawing!("graphics-fill-pattern-skew", |g, bunny| {
    let skewed = Matrix::new(1.0, 0.0, 0.5, 1.0, 0.0, 0.0);
    g.rect(0.0, 0.0, 128.0, 128.0)
        .fill(transformed(&bunny, skewed));
});

pub const TRANSLATE: Scene = bunny_drawing!("graphics-fill-pattern-translate", |g, bunny| {
    let moved = Matrix::new(1.0, 0.0, 0.0, 1.0, 20.0, 10.0);
    g.rect(0.0, 0.0, 128.0, 128.0)
        .fill(transformed(&bunny, moved));
});

pub const TEXTURE_FRAME: Scene = Scene::new("graphics-fill-texture-frame", |cx| {
    Box::pin(texture_frame(cx))
});

pub const TEXTURE_GLOBAL: Scene = bunny_drawing!("graphics-fill-texture-global", |g, bunny| {
    g.rect(10.0, 10.0, 108.0, 40.0)
        .fill(textured(&bunny, Global));
    g.rect(10.0, 60.0, 40.0, 60.0)
        .fill(textured(&bunny, Global));
});

pub const TEXTURE_LOCAL_SHAPES: Scene =
    bunny_drawing!("graphics-fill-texture-local-shapes", |g, bunny| {
        g.rect(8.0, 8.0, 50.0, 36.0).fill(textured(&bunny, Local));
        g.circle(94.0, 26.0, 22.0).fill(textured(&bunny, Local));
        g.poly([8.0, 120.0, 64.0, 60.0, 120.0, 120.0], true)
            .fill(textured(&bunny, Local));
    });

pub const TEXTURE_LOCAL: Scene = bunny_drawing!("graphics-fill-texture-local", |g, bunny| {
    g.rect(10.0, 10.0, 108.0, 40.0)
        .fill(textured(&bunny, Local));
    g.rect(10.0, 60.0, 40.0, 60.0).fill(textured(&bunny, Local));
});

pub const TEXTURE_ROTATED_FRAME: Scene = Scene::new("graphics-fill-texture-rotated-frame", |cx| {
    Box::pin(texture_rotated_frame(cx))
});

pub const FILLS: Scene = Scene::new("graphics-fills", |cx| Box::pin(fills(cx)));

pub const RECT_FILLS_COMPARE: Scene = Scene::new("graphics-rect-fills-compare", |cx| {
    Box::pin(rect_fills_compare(cx))
});

pub const RECT_FILLS: Scene = Scene::new("graphics-rect-fills", |cx| Box::pin(rect_fills(cx)));

pub const STROKE_PATTERN_GLOBAL_MULTI: Scene =
    bunny_drawing!("graphics-stroke-pattern-global-multi", |g, bunny| {
        let stroke = StrokeStyle::new(12.0, pattern(&bunny, Global));
        g.rect(8.0, 8.0, 50.0, 50.0).stroke(&stroke);
        g.rect(70.0, 70.0, 50.0, 50.0).stroke(&stroke);
    });

pub const STROKE_PATTERN: Scene = bunny_drawing!("graphics-stroke-pattern", |g, bunny| {
    g.rect(14.0, 14.0, 100.0, 100.0)
        .stroke(StrokeStyle::new(12.0, repeated(&bunny, Repetition::Repeat)));
});

pub const STROKE_TEXTURE_GLOBAL: Scene =
    bunny_drawing!("graphics-stroke-texture-global", |g, bunny| {
        let stroke = StrokeStyle::new(12.0, textured(&bunny, Global));
        g.rect(8.0, 8.0, 50.0, 50.0).stroke(&stroke);
        g.rect(70.0, 70.0, 50.0, 50.0).stroke(&stroke);
    });

pub const STROKE_TEXTURE_LOCAL: Scene =
    bunny_drawing!("graphics-stroke-texture-local", |g, bunny| {
        let stroke = StrokeStyle::new(12.0, textured(&bunny, Local));
        g.rect(8.0, 8.0, 50.0, 50.0).stroke(&stroke);
        g.circle(94.0, 94.0, 24.0).stroke(&stroke);
    });

pub const STROKE_TEXTURE: Scene = bunny_drawing!("graphics-stroke-texture", |g, bunny| {
    g.rect(14.0, 14.0, 100.0, 100.0)
        .stroke(StrokeStyle::new(15.0, &bunny));
});

pub const TEXTURE_DEFAULT_ARGS: Scene =
    bunny_drawing!("graphics-texture-default-args", |g, bunny| {
        g.texture(&bunny, 0xffffff, 0.0, 0.0, None, None);
    });

pub const TEXTURE_METHOD: Scene = bunny_drawing!("graphics-texture-method", |g, bunny| {
    for (tint, x, y) in [
        (0xffffff, 0.0, 0.0),
        (0xff0000, 64.0, 0.0),
        (0x00ff00, 0.0, 64.0),
        (0x0000ff, 64.0, 64.0),
    ] {
        g.texture(&bunny, tint, x, y, Some(60.0), Some(60.0));
    }
});

pub const TEXTURE_NATURAL_SIZE: Scene =
    bunny_drawing!("graphics-texture-natural-size", |g, bunny| {
        g.texture(&bunny, 0xffffff, 30.0, 40.0, None, None);
        g.texture(&bunny, 0xffffff, 70.0, 80.0, None, None);
    });

pub const TEXTURE: Scene = bunny_drawing!("graphics-texture", |g, bunny| {
    for (tint, y) in [(0x000000, 0.0), (0xff0000, 50.0), (0xffffff, 100.0)] {
        g.texture(&bunny, tint, 0.0, y, Some(100.0), Some(50.0));
    }
});

pub const TILE: Scene = Scene::new("graphics-tile", |cx| Box::pin(async { tile(cx) }));

/// Upstream draws into a canvas.
async fn load_drawing(
    cx: &mut SceneContext,
    [width, height]: [u32; 2],
    content: &str,
) -> Result<Texture, SceneError> {
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}'>{content}</svg>"
    );
    let svg = svg.replace('#', "%23");
    cx.stage.load(format!("data:image/svg+xml,{svg}")).await
}

async fn texture_frame(cx: &mut SceneContext) -> Result<(), SceneError> {
    let source = "<rect width='128' height='128' fill='#555555'/>\
        <rect x='40' y='24' width='48' height='48' fill='#c0392b'/>\
        <rect x='42' y='26' width='44' height='44' fill='none' stroke='#ffffff' stroke-width='4'/>\
        <path d='M40 72L88 24' stroke='#f1c40f' stroke-width='4'/>";
    let source = load_drawing(cx, [128, 128], source).await?.source();
    let frame = Rectangle::new(40.0, 24.0, 48.0, 48.0);
    let texture = Texture::new(
        source,
        TextureFrame {
            frame: Some(frame),
            ..TextureFrame::default()
        },
    );
    // From the bounds of the shape to the part of the source.
    let mut matrix = Matrix::new(
        frame.width / 128.0,
        0.0,
        0.0,
        frame.height / 128.0,
        frame.x / 128.0,
        frame.y / 128.0,
    );
    matrix.invert();
    let style = FillStyle {
        paint: Paint::Texture {
            texture,
            matrix: Some(matrix),
            space: Local,
        },
        ..FillStyle::default()
    };
    cx.stage
        .add(graphics(|g| {
            g.rect(4.0, 4.0, 120.0, 120.0).fill(style);
        }))
        .map(drop)
}

/// The same image as it is, as a part of an atlas where it is turned, and as a fill with that part.
async fn texture_rotated_frame(cx: &mut SceneContext) -> Result<(), SceneError> {
    let image = "<rect width='48' height='32' fill='#27ae60'/>\
        <rect width='16' height='32' fill='#c0392b'/>\
        <rect x='2' y='2' width='10' height='10' fill='#f1c40f'/>\
        <path d='M0 32L48 0' stroke='#ffffff' stroke-width='3'/>";
    let original = load_drawing(cx, [48, 32], image).await?;
    let atlas = format!(
        "<rect width='96' height='96' fill='#8e44ad'/>\
        <rect width='24' height='96' fill='#2c3e50'/>\
        <clipPath id='image'><rect width='48' height='32'/></clipPath>\
        <g transform='matrix(0 1 -1 0 56 16)'><g clip-path='url(#image)'>{image}</g></g>"
    );
    let atlas = load_drawing(cx, [96, 96], &atlas).await?.source();
    let texture = Texture::new(
        atlas,
        TextureFrame {
            frame: Some(Rectangle::new(24.0, 16.0, 32.0, 48.0)),
            orig: Some(Rectangle::new(0.0, 0.0, 48.0, 32.0)),
            trim: None,
            rotate: GroupD8::S,
        },
    );
    let original = cx.stage.add(Sprite::new(original))?;
    let sprite = cx.stage.add(Sprite::new(texture.clone()))?;
    let fill = cx.stage.add(graphics(|g| {
        g.rect(0.0, 0.0, 48.0, 32.0)
            .fill(textured(&texture, Global));
    }))?;
    for (node, y) in [(original, 4.0), (sprite, 46.0), (fill, 88.0)] {
        cx.stage.scene().set_position(node, [40.0, y])?;
    }
    Ok(())
}

async fn fills(cx: &mut SceneContext) -> Result<(), SceneError> {
    let texture: Texture = cx.stage.load("bg_scene_rotate.jpg").await?;
    let stops = [(0.0, "red"), (1.0, "blue")];
    let diagonal = linear([0.0, 0.0], [50.0, 50.0], Global, &stops);
    let diagonal = with_wrap(&diagonal, WrapMode::Repeat);
    let stops = [(0.0, "blue"), (1.0, "yellow")];
    let vertical = linear([0.0, 0.0], [0.0, 1.0], Local, &stops);
    let all = cx.stage.add(NodeKind::Container)?;
    let scene = cx.stage.scene();
    let square = |fill: FillStyle| {
        graphics(|g| {
            g.rect(0.0, 0.0, 100.0, 100.0).fill(fill);
        })
    };
    for (rect, position) in [
        (square(textured(&texture, Local)), [0.0, 0.0]),
        (square(textured(&texture, Global)), [100.0, 0.0]),
        (square(FillStyle::new(diagonal, 1.0)), [0.0, 100.0]),
        (square(FillStyle::new(vertical, 1.0)), [100.0, 100.0]),
    ] {
        let node = scene.create(rect);
        scene.set_position(node, position)?;
        scene.add_child(all, node)?;
    }
    scene.set_size(all, [128.0, 128.0])?;
    Ok(())
}

async fn rect_fills_compare(cx: &mut SceneContext) -> Result<(), SceneError> {
    let bunny: Texture = cx
        .stage
        .load("/tests/utils/assets/textures/bunny.png")
        .await?;
    let path = "/tests/utils/assets/textures/piece-newt-single.png";
    let newt: Texture = cx.stage.load(path).await?;
    for (space, x, y, texture) in [
        (Global, 0.0, 0.0, &bunny),
        (Local, 55.0, 0.0, &bunny),
        (Global, 0.0, 55.0, &newt),
        (Local, 55.0, 55.0, &newt),
    ] {
        for fill in [FillStyle::new(0xff0000, 1.0), textured(texture, space)] {
            cx.stage.add(graphics(|g| {
                g.rect(x, y, 50.0, 50.0).fill(fill);
            }))?;
        }
    }
    Ok(())
}

async fn rect_fills(cx: &mut SceneContext) -> Result<(), SceneError> {
    let bunny: Texture = cx
        .stage
        .load("/tests/utils/assets/textures/bunny.png")
        .await?;
    let bunny = cut(cx, &bunny, 13, 19)?;
    let path = "/tests/utils/assets/textures/piece-newt-single.png";
    let newt: Texture = cx.stage.load(path).await?;
    let textured = |texture: &Texture, matrix| FillStyle {
        paint: Paint::Texture {
            texture: texture.clone(),
            matrix,
            space: Global,
        },
        ..FillStyle::default()
    };

    let stops = [(0.0, "#ff0000"), (0.5, "#00ff00"), (1.0, "#0000ff")];
    let gradient = linear([0.0, 0.0], [50.0, 50.0], Global, &stops);
    let mut matrix = Matrix::IDENTITY;
    matrix.rotate(0.5).scale(0.5, 1.0);
    let red = FillStyle {
        color: [1.0, 0.0, 0.0],
        ..textured(&bunny, None)
    };
    for rect in [
        graphics(|g| {
            g.rect(50.0, 0.0, 50.0, 50.0).fill(textured(&bunny, None));
        }),
        graphics(|g| {
            g.rect(0.0, 0.0, 50.0, 50.0).fill(gradient);
        }),
        graphics(|g| {
            g.rect(0.0, 50.0, 50.0, 50.0)
                .fill(textured(&bunny, Some(matrix)));
        }),
        graphics(|g| {
            g.line_to(50.0, 50.0)
                .stroke(StrokeStyle::new(5.0, textured(&bunny, None)))
                .move_to(0.0, 50.0)
                .line_to(50.0, 0.0)
                .stroke(StrokeStyle::new(10.0, textured(&bunny, None)));
        }),
        graphics(|g| {
            g.rect(50.0, 50.0, 50.0, 50.0)
                .fill(textured(&newt, Some(scaled(0.2, 0.2))))
                .stroke(StrokeStyle::new(5.0, red));
        }),
    ] {
        cx.stage.add(rect)?;
    }
    Ok(())
}

/// The upper left corner of an image. Upstream gets it from a `width` and `height` in the data of
/// the asset.
fn cut(
    cx: &mut SceneContext,
    texture: &Texture,
    width: u32,
    height: u32,
) -> Result<Texture, SceneError> {
    let textures = &mut cx.stage.scene().textures;
    let region = TextureRegion {
        width,
        height,
        ..TextureRegion::default()
    };
    let source = textures.get(texture.source());
    let rows = source.map(|source| source.rows(&region).collect::<Vec<_>>());
    let pixels = rows.unwrap_or_default().concat();
    let descriptor = TextureDescriptor::new(width, height);
    Ok(textures.create(descriptor, pixels)?.into())
}

fn tile(cx: &mut SceneContext) -> Result<(), SceneError> {
    let scene = cx.stage.scene();
    let target = scene.create(graphics(|g| {
        g.move_to(8.0, 0.0)
            .line_to(0.0, 8.0)
            .move_to(12.0, 20.0)
            .line_to(20.0, 12.0)
            .stroke(StrokeStyle {
                cap: LineCap::Round,
                ..StrokeStyle::new(4.0, 0x000000)
            });
    }));
    let region = scene.local_bounds(target)?.rectangle();
    let options = GenerateTextureOptions::new(region);
    let texture = cx.stage.app.context().generate_texture(target, &options)?;
    cx.stage
        .add(graphics(|g| {
            g.rect(0.0, 0.0, 128.0, 128.0)
                .fill(textured(&texture.into(), Global));
        }))
        .map(drop)
}
