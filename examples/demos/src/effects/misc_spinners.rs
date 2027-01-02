// Ported from PixiJS v8.24.0 examples/misc_spinners/index.ts (MIT, see THIRD_PARTY_NOTICES.md).
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

use rpixi::app::Context;
use rpixi_core::graphics::{Graphics, GraphicsContext};
use rpixi_core::interface::{Mask, NodeId, NodeKind, StrokeStyle, Texture};
use rpixi_core::math::Point;
use rpixi_core::scene::Sprite;

use crate::demo::{Demo, DemoApp, DemoResult, Setup};

pub const DEMO: Demo = Demo::new("misc_spinners", start).with_setup(Setup {
    background: "#1099bb",
    antialias: true,
    ..Setup::DEFAULT
});

const FRONT: &str = "https://pixijs.com/assets/bg_scene_rotate.jpg";
const BACK: &str = "https://pixijs.com/assets/bg_rotate.jpg";
const BALL: &str = "https://pixijs.com/assets/circle.png";

fn start(cx: &mut Context<'_>, demo: &DemoApp) -> DemoResult {
    let images = cx
        .app
        .assets
        .load_all([FRONT, BACK, BALL], Default::default());
    let app = demo.clone();
    demo.wait_for(cx, images, move |cx, images| {
        let front = images.get::<Texture>(FRONT)?;
        let ball = images.get::<Texture>(BALL)?;
        let mut groups = [app.stage(); 5];
        for (i, id) in groups.iter_mut().enumerate() {
            *id = cx.scene.create(NodeKind::Container);
            cx.scene.set_position(*id, [50. + 110. * i as f32, 50.])?;
            cx.scene.add_child(app.stage(), *id)?;
        }
        let [tile, dots, pie, frame, spinner] = groups;

        photo(cx, tile, images.get::<Texture>(BACK)?)?;
        let square = photo(cx, tile, front.clone())?;
        let sweep = mask(cx, tile, square)?;
        let mut balls = [dots; 7];
        for (i, id) in balls.iter_mut().enumerate() {
            let mut sprite = Sprite::new(ball.clone());
            sprite.set_anchor(Point::splat(0.5));
            *id = cx.scene.create(sprite);
            let a = i as f64 / 7. * TAU;
            let position = [a.cos(), a.sin()].map(|u| (50. + u * 100. / 3.) as f32);
            cx.scene.set_position(*id, position)?;
            cx.scene.add_child(dots, *id)?;
        }
        let disc = photo(cx, pie, front.clone())?;
        let sector = mask(cx, pie, disc)?;

        let rounded = photo(cx, frame, front)?;
        let clip = Graphics::new();
        clip.round_rect(0., 0., 100., 100., 15.).fill(0);
        let clip = cx.scene.create(clip);
        cx.scene.add_child(frame, clip)?;
        cx.scene.set_mask(rounded, Some(Mask::new(clip)))?;
        let outline = Graphics::new();
        outline
            .round_rect(0., 0., 100., 100., 15.)
            .stroke(StrokeStyle::new(5., 0xff0000));
        let outline = cx.scene.create(outline);
        cx.scene.add_child(frame, outline)?;
        let edge = mask(cx, frame, outline)?;

        let line = Graphics::new();
        line.round_rect(0., 0., 100., 100., 16.)
            .stroke(StrokeStyle::new(2., 0xffffff));
        let line = cx.scene.create(line);
        cx.scene.add_child(spinner, line)?;
        let half = Graphics::new();
        half.arc(0., 0., 100., 0., PI as f32, false).fill(0xff0000);
        let half = cx.scene.create(half);
        cx.scene.set_position(half, [50., 50.])?;
        cx.scene.add_child(spinner, half)?;
        cx.scene.set_mask(line, Some(Mask::new(half)))?;

        let (mut phase, mut slow, mut fast) = (0., 0., 0.);
        app.on_tick(cx, move |cx, tick| {
            let delta = tick.delta_time;
            phase = (phase + delta / 60.) % TAU;
            slow = (slow + delta / 160.) % TAU;
            fast = (fast + delta / 6.) % TAU;
            square_sweep(&sweep, phase);
            for (i, node) in balls.into_iter().enumerate() {
                let sin = (i as f64 / 7. * PI - phase).sin();
                let size = 0.5 + 0.5 * sin.powi(3).abs();
                cx.scene.set_scale(node, [size as f32; 2])?;
            }
            sector
                .clear()
                .move_to(0., 0.)
                .line_to(0., -50.)
                .arc(
                    0.,
                    0.,
                    50.,
                    -std::f32::consts::FRAC_PI_2,
                    (phase - FRAC_PI_2) as f32,
                    false,
                )
                .line_to(0., 0.)
                .fill(0xff0000);
            edge_sweep(&edge, slow);
            cx.scene.set_rotation(half, fast as f32)?;
            Ok(())
        });
        Ok(())
    });
    Ok(())
}

fn photo(
    cx: &mut Context<'_>,
    parent: NodeId,
    image: Texture,
) -> Result<NodeId, Box<dyn std::error::Error>> {
    let node = cx.scene.create(Sprite::new(image));
    cx.scene.set_size(node, [100., 100.])?;
    cx.scene.add_child(parent, node)?;
    Ok(node)
}

fn mask(
    cx: &mut Context<'_>,
    parent: NodeId,
    node: NodeId,
) -> Result<GraphicsContext, Box<dyn std::error::Error>> {
    let shape = Graphics::new();
    let path = shape.context().clone();
    let clip = cx.scene.create(shape);
    cx.scene.set_position(clip, [50., 50.])?;
    cx.scene.add_child(parent, clip)?;
    cx.scene.set_mask(node, Some(Mask::new(clip)))?;
    Ok(path)
}

// A ray from the center reaches the square when the larger absolute
// coordinate equals the half width. Each diagonal crosses one corner.
fn boundary(angle: f64, radius: f64) -> (usize, [f32; 2]) {
    let (x, y) = angle.sin_cos();
    let distance = radius / x.abs().max(y.abs());
    let corners = ((angle + FRAC_PI_4) / FRAC_PI_2).floor() as usize;
    (corners, [(x * distance) as f32, (-y * distance) as f32])
}

fn square_sweep(path: &GraphicsContext, angle: f64) {
    let (corners, [x, y]) = boundary(angle, 50.);
    path.clear().move_to(0., -50.).line_to(0., 0.).line_to(x, y);
    for [x, y] in [[50., -50.], [50., 50.], [-50., 50.], [-50., -50.]]
        .into_iter()
        .skip(corners)
    {
        path.line_to(x, y);
    }
    path.line_to(0., -50.).fill(0xff0000);
}

fn edge_sweep(path: &GraphicsContext, angle: f64) {
    let (corners, [x, y]) = boundary(angle, 45.);
    let [dx, dy] = [[0., -10.], [10., 0.], [0., 10.], [-10., 0.]][corners % 4];
    path.clear().move_to(0., 0.).move_to(0., -55.);
    for [x, y] in [[-55., -55.], [-55., 55.], [55., 55.], [55., -55.]]
        .into_iter()
        .take(4 - corners)
    {
        path.line_to(x, y);
    }
    path.line_to(x + dx, y + dy)
        .line_to(x, y)
        .line_to(0., 0.)
        .fill(0xff0000);
}

#[test]
fn square_spinners_pass_each_corner_and_return_to_the_top() {
    for i in 0..=360 {
        let angle = (i as f64).to_radians();
        let (count, [x, y]) = boundary(angle, 45.);
        assert_eq!(count, (i + 45) / 90);
        assert_eq!(x.abs().max(y.abs()), 45.);
        assert!((f64::from(x) * angle.cos() + f64::from(y) * angle.sin()).abs() < 0.00001);
    }
}
