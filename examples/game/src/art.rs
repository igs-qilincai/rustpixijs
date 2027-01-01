//! All shapes and flame frames are generated here. Only the score and menus
//! need rebuilding during play. The moving parts use scene transforms.

use std::rc::Rc;

use rpixi::app::{AnimatedSpriteOptions, AnimationFrames, Context};
use rpixi_core::color::Color;
use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::interface::{
    ColorStop, FillStyle, Gradient, GradientKind, GradientOptions, NodeId, SamplerStyle, ScaleMode,
    TextureDescriptor, WrapMode,
};
use rpixi_core::math::Point;
use rpixi_core::scene::Scene;

use crate::lettering;
use crate::play::{DECK, Game, HEIGHT, Phase, WIDTH};

pub struct Board {
    lantern: NodeId,
    boat: NodeId,
    sparks: NodeId,
    ripple: NodeId,
    hud: GraphicsContext,
    previous: Option<(Phase, u8, u8)>,
}

fn layer(scene: &mut Scene, parent: NodeId, paint: fn(&GraphicsContext)) -> NodeId {
    let drawing = Graphics::new();
    paint(drawing.context());
    let id = scene.create(drawing);
    scene.add_child(parent, id).unwrap();
    id
}

impl Board {
    pub fn new(cx: &mut Context<'_>, root: NodeId) -> Self {
        layer(cx.scene, root, bay);
        let ripple = layer(cx.scene, root, reflections);
        let boat = layer(cx.scene, root, skiff);
        let lantern = layer(cx.scene, root, light);
        let flame = flame(cx);
        cx.scene.add_child(lantern, flame).unwrap();
        let sparks = layer(cx.scene, root, burst);
        let panel = Graphics::new();
        let hud = panel.context().clone();
        let panel = cx.scene.create(panel);
        cx.scene.add_child(root, panel).unwrap();
        Self {
            lantern,
            boat,
            sparks,
            ripple,
            hud,
            previous: None,
        }
    }

    pub fn show(&mut self, scene: &mut Scene, game: &Game) {
        let wave = (2.5 * game.clock).sin();
        scene.set_position(self.ripple, [6.0 * wave, 0.0]).unwrap();
        scene
            .set_position(self.boat, [game.boat, DECK + 1.5 * wave])
            .unwrap();
        scene.set_position(self.lantern, game.lantern).unwrap();
        scene
            .set_rotation(self.lantern, 0.14 * (3.0 * game.clock).sin())
            .unwrap();
        scene
            .set_visible(self.sparks, game.flash.is_some())
            .unwrap();
        if let Some((x, caught, age)) = game.flash {
            let progress = age / 0.45;
            let color = if caught {
                [255, 210, 84]
            } else {
                [120, 230, 253]
            };
            let height = if caught { DECK - 36. } else { DECK + 16. };
            scene.set_tint(self.sparks, color).unwrap();
            scene
                .set_position(self.sparks, [x, height - 46.0 * progress])
                .unwrap();
            scene
                .set_scale(self.sparks, Point::splat(0.4 + progress))
                .unwrap();
            scene.set_alpha(self.sparks, 1.0 - progress).unwrap();
        }
        let hud = (game.phase, game.caught, game.lives);
        if self.previous != Some(hud) {
            lettering::draw(&self.hud, game);
            self.previous = Some(hud);
        }
    }
}

fn gradient(colors: &[(f32, u32)]) -> Rc<Gradient> {
    let kind = GradientKind::Linear {
        start: Point::ZERO,
        end: Point::new(0.0, 1.0),
    };
    let stops = colors
        .iter()
        .map(|&(offset, rgb)| ColorStop {
            offset,
            color: Color::new(rgb).unwrap().to_array(),
        })
        .collect();
    Rc::new(Gradient::new(kind, stops, GradientOptions::default()))
}

fn star(g: &GraphicsContext, x: f32, y: f32, r: f32) {
    let k = r * 0.24;
    g.poly(
        [
            x,
            y - r,
            x + k,
            y - k,
            x + r,
            y,
            x + k,
            y + k,
            x,
            y + r,
            x - k,
            y + k,
            x - r,
            y,
            x - k,
            y - k,
        ],
        true,
    );
}

fn bay(g: &GraphicsContext) {
    let sky = gradient(&[(0., 0x111739), (0.65, 0x344279), (1., 0xe17783)]);
    g.rect(0., 0., WIDTH, 320.).fill(&sky);
    for i in 0..126 {
        let x = 6. + (i * 431 % 786) as f32;
        let y = 7. + ((i * i * 17 + i * 41) % 243) as f32;
        if (180.0..620.0).contains(&x) && y > 100.0 {
            continue;
        }
        if i % 9 == 0 {
            star(g, x, y, 4.);
        } else {
            g.circle(x, y, if i % 3 == 0 { 1.2 } else { 0.7 });
        }
    }
    g.fill(0xffecc1);
    for (radius, alpha) in [(85., 0.05), (65., 0.1), (49., 0.15), (38., 1.)] {
        g.circle(689., 114., radius)
            .fill(FillStyle::new(0xffe0a3, alpha));
    }
    g.circle(685., 109., 32.).fill(0xfff4c5);
    g.round_rect(612., 135., 79., 5., 2.5)
        .round_rect(695., 143., 59., 4., 2.)
        .fill(FillStyle::new(0xffcad6, 0.64));
    g.poly(
        [
            0., 218., 48., 240., 100., 225., 181., 264., 253., 240., 363., 286., 473., 266., 523.,
            279., 596., 242., 612., 251., 670., 211., 745., 245., 800., 215., 800., 320., 0., 320.,
        ],
        true,
    )
    .fill(0x484475);
    g.poly(
        [
            0., 251., 82., 279., 165., 259., 286., 315., 431., 306., 550., 315., 676., 270., 738.,
            284., 800., 258., 800., 320., 0., 320.,
        ],
        true,
    )
    .fill(0x252953);
    // The keeper's house and a beacon on the promontory.
    g.poly([95., 302., 104., 237., 120., 237., 129., 302.], true)
        .fill(0xd67c70);
    g.poly([99., 274., 102., 254., 122., 254., 125., 274.], true)
        .fill(0xffd395);
    g.rect(100., 221., 24., 20.).fill(0x201939);
    g.rect(104., 224., 6., 12.)
        .rect(114., 224., 6., 12.)
        .fill(0xffdd88);
    g.poly([94., 222., 112., 207., 130., 222.], true)
        .rect(93., 238., 38., 5.)
        .fill(0x201939);
    g.circle(112., 230., 25.)
        .fill(FillStyle::new(0xffbe54, 0.14));
    g.rect(49., 276., 37., 17.)
        .poly([42., 276., 57., 262., 78., 262., 92., 276.], true)
        .fill(0x191f42);
    g.poly(
        [0., 265., 67., 291., 130., 285., 201., 317., 0., 320.],
        true,
    )
    .poly([576., 318., 714., 293., 800., 279., 800., 320.], true)
    .fill(0x141d41);
    g.rect(57., 280., 5., 6.).rect(66., 280., 5., 6.);
    for i in 0..26 {
        g.rect(
            609. + (i * 73 % 185) as f32,
            312. - (i * 31 % 12) as f32,
            3.,
            2.,
        );
    }
    g.fill(0xffcc79);
    let water = gradient(&[(0., 0x254768), (0.32, 0x205677), (1., 0x0b1b40)]);
    g.rect(0., 318., WIDTH, HEIGHT - 318.).fill(&water);
    for i in 0..94 {
        let x = 6. + (i * 379 % 744) as f32;
        let y = 321. + (i * 89 % 171) as f32;
        let w = 5. + (i * 31 % 39) as f32;
        g.round_rect(x, y, w, 2., 1.);
    }
    g.fill(FillStyle::new(0x79deee, 0.26));
}

fn reflections(g: &GraphicsContext) {
    for (center, count) in [(689., 32), (112., 12)] {
        for i in 0..count {
            let offset = ((i * 47 % 69) as f32 - 34.) * (0.5 + i as f32 / 26.);
            let width = 7. + (i * 17 % 43) as f32;
            g.round_rect(
                center + offset - width / 2.,
                321. + i as f32 * 5.5,
                width,
                2.5,
                1.25,
            );
        }
    }
    g.fill(FillStyle::new(0xffcd78, 0.6));
}

fn skiff(g: &GraphicsContext) {
    g.ellipse(0., 22., 74., 8.)
        .fill(FillStyle::new(0x0a1534, 0.7));
    g.ellipse(0., 31., 39., 2.)
        .ellipse(-15., 38., 25., 1.5)
        .fill(FillStyle::new(0xff9769, 0.6));
    g.poly(
        [-62., -7., -43., 0., 43., 0., 62., -7., 43., 21., -43., 21.],
        true,
    )
    .fill(0x471d3f);
    g.poly([-58., -4., 58., -4., 44., 14., -44., 14.], true)
        .fill(0xd14c4a);
    g.round_rect(-58., -7., 116., 7., 3.).fill(0xffcd69);
    g.round_rect(-44., -10., 88., 4., 2.).fill(0xffefb5);
    for x in [-30., -15., 0., 15., 30.] {
        g.circle(x, 7., 2.5);
    }
    g.fill(0xffbc64);
    g.round_rect(-74., 18., 36., 3., 1.5)
        .round_rect(31., 21., 40., 3., 1.5)
        .fill(0x7fdce3);
}

fn light(g: &GraphicsContext) {
    for (radius, alpha) in [(51., 0.06), (39., 0.12), (29., 0.19)] {
        g.circle(0., 0., radius)
            .fill(FillStyle::new(0xff9d2c, alpha));
    }
    g.round_rect(-3., 18., 6., 12., 2.).fill(0xff6961);
    g.round_rect(-13., -22., 26., 44., 5.).fill(0x8d3443);
    g.round_rect(-18., -17., 36., 34., 11.).fill(0xff693b);
    g.ellipse(0., 0., 13., 17.).fill(0xffb034);
    g.ellipse(0., 0., 9., 16.).fill(0xffdb6f);
    g.rect(-11., -19., 22., 3.)
        .rect(-11., 16., 22., 3.)
        .fill(0xffcd69);
}

fn flame(cx: &mut Context<'_>) -> NodeId {
    let mut frames = Vec::new();
    for tip in [3, 4, 3, 2] {
        let mut pixels = vec![0; 7 * 8 * 4];
        for (y, radius) in [0, 0, 1, 1, 2, 2, 2, 1].into_iter().enumerate() {
            let center = if y < 3 { tip } else { 3 };
            for x in center - radius..=center + radius {
                let start = 4 * (y * 7 + x);
                pixels[start..start + 4].copy_from_slice(&[255, 255, 220, 255]);
            }
        }
        let desc = TextureDescriptor {
            style: SamplerStyle::new(WrapMode::ClampToEdge, ScaleMode::Nearest),
            ..TextureDescriptor::new(7, 8)
        };
        frames.push(cx.scene.textures.create(desc, pixels).unwrap().into());
    }
    let sprite = cx.animated_sprite(
        AnimationFrames::new(frames).unwrap(),
        AnimatedSpriteOptions {
            auto_play: true,
            animation_speed: 0.13,
            ..AnimatedSpriteOptions::default()
        },
    );
    cx.scene.set_position(sprite, [-7., -8.]).unwrap();
    cx.scene.set_scale(sprite, [2., 2.]).unwrap();
    sprite
}

fn burst(g: &GraphicsContext) {
    for (x, y, size) in [
        (-37., 2., 5.),
        (-21., -13., 9.),
        (4., -20., 6.),
        (20., 3., 8.),
        (33., -9., 5.),
    ] {
        star(g, x, y, size);
    }
    g.fill(0xffffff);
}
