//! Texts that changed in random ways, compared with new ones.

mod common;

use std::rc::Rc;

use common::{SANS, Stage, TC, style};
use rpixi_core::interface::testing::DrawnElement;
use rpixi_core::interface::{
    BlendMode, ColorStop, ElementKey, Filter, FilterProgram, FilterResolution, Gradient,
    GradientKind, GradientOptions, NodeId, Paint, SamplerStyle, ScaleMode, Shader, ShaderSource,
    WrapMode,
};
use rpixi_core::math::Point;
use rpixi_text::atlas::GlyphAtlas;
use rpixi_text::bitmap_library::{BitmapFontInstallOptions, BitmapFontLibrary};
use rpixi_text::bitmap_text::BitmapText;
use rpixi_text::style::{DropShadow, FillStyle, StrokeStyle, TextAlign, TextStyle};
use rpixi_text::text::Text;

struct Random(u32);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 7) as usize % end
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<T: Copy>(&mut self, list: &[T]) -> T {
        list[self.below(list.len())]
    }
}

const TEXTS: [&str; 10] = [
    "",
    " ",
    "Hamburg",
    "AVAVA To",
    "two\nlines",
    "a longer text that has to be wrapped somewhere",
    "中文，混排 Text 123。",
    "😀 and 👍🏽",
    "office fi",
    "0123456789",
];

fn change_style(random: &mut Random, style: &mut TextStyle) {
    match random.below(12) {
        0 => style.font_size = random.pick(&[0.0, 8.0, 20.0, 33.5, 100.0]),
        1 => style.fill.color = random.pick(&[[1.0; 3], [1.0, 0.0, 0.0], [0.0; 3]]),
        2 => style.letter_spacing = random.pick(&[0.0, 3.0, -1.0]),
        3 => style.align = random.pick(&[TextAlign::Left, TextAlign::Center, TextAlign::Right]),
        4 => style.word_wrap = !style.word_wrap,
        5 => style.word_wrap_width = random.pick(&[20.0, 60.0, 200.0]),
        6 => style.break_words = !style.break_words,
        7 => style.line_height = random.pick(&[0.0, 30.0]),
        8 => style.padding = random.pick(&[0.0, 5.0]),
        9 => {
            style.stroke = random.chance(50).then(|| StrokeStyle {
                width: random.pick(&[1.0, 4.0]),
                ..StrokeStyle::default()
            });
        }
        10 => {
            style.drop_shadow = random.chance(50).then(|| DropShadow {
                blur: random.pick(&[0.0, 3.0]),
                ..DropShadow::default()
            });
        }
        _ => {
            let family = random.pick(&[SANS, TC, "Installed", "Nobody"]);
            style.font_family = vec![family.to_owned()];
        }
    }
}

/// Every image that a text consists of, in order. Texts keep room for more of them, which is empty, and may divide them
/// into elements in another way.
fn drawn(stage: &Stage, nodes: &[NodeId]) -> Vec<Vec<DrawnElement>> {
    let images = |node: &NodeId| {
        let elements = stage.recording().elements();
        let quads = elements.filter(|element| element.node == *node);
        let quads = quads.flat_map(|element| {
            (0..element.positions.len() / 4).map(move |index| {
                let corners = index * 4..index * 4 + 4;
                DrawnElement {
                    node: stage.root,
                    key: ElementKey(0),
                    positions: element.positions[corners.clone()].to_vec(),
                    uvs: element.uvs[corners.clone()].to_vec(),
                    colors: element.colors[corners].to_vec(),
                    indices: Vec::new(),
                    ..element.clone()
                }
            })
        });
        quads
            .filter(|quad| quad.positions[0] != quad.positions[2])
            .collect()
    };
    nodes.iter().map(images).collect()
}

fn install(stage: &mut Stage, random: &mut Random) {
    let is_known = stage.bitmap_fonts().find("Installed").is_some();
    if is_known && random.chance(50) {
        let resources = &stage.scene.resources;
        let mut library = resources.get_mut::<BitmapFontLibrary>().unwrap();
        assert!(library.uninstall("Installed", &mut stage.scene.textures));
    } else if !is_known {
        stage.install(&BitmapFontInstallOptions::new("Installed", style(40.0)));
    }
}

#[test]
fn changed_bitmap_texts_look_like_new_ones() {
    for seed in 1..=40 {
        let mut random = Random(0x9E37_79B9_u32.wrapping_mul(seed));
        let mut stage = Stage::new();
        let add = |stage: &mut Stage| stage.add(BitmapText::new("", style(20.0)));
        let mut nodes: Vec<_> = (0..3).map(|_| add(&mut stage)).collect();
        stage.frame();

        for step in 0..30 {
            for _ in 0..=random.below(3) {
                let index = random.below(nodes.len());
                let node = nodes[index];
                match random.below(10) {
                    0 => install(&mut stage, &mut random),
                    1 => {
                        stage.scene.destroy(node).unwrap();
                        // At the end of the scene, so the order of the nodes has to follow.
                        nodes.remove(index);
                        nodes.push(add(&mut stage));
                    }
                    2 => {
                        let anchor = random.pick(&[Point::ZERO, Point::new(0.5, 1.0)]);
                        stage.change(node, |text: &mut BitmapText| text.set_anchor(anchor));
                    }
                    3..=5 => {
                        let text = random.pick(&TEXTS);
                        stage.change(node, |view: &mut BitmapText| view.set_text(text));
                    }
                    _ => stage.change(node, |text: &mut BitmapText| {
                        change_style(&mut random, text.style_mut());
                    }),
                }
            }
            stage.frame();
            let changed = drawn(&stage, &nodes);
            let bounds: Vec<_> = nodes.iter().map(|node| stage.bounds(*node)).collect();

            let twins: Vec<_> = nodes
                .iter()
                .map(|node| {
                    let text: &BitmapText = stage.view(*node);
                    let new = BitmapText::new(text.text(), text.style().clone());
                    let new = new.with_anchor(text.anchor());
                    stage.add(new)
                })
                .collect();
            stage.frame();
            let new = drawn(&stage, &twins);
            for (index, twin) in twins.into_iter().enumerate() {
                let text: &BitmapText = stage.view(nodes[index]);
                let what = format!(
                    "seed {seed}, step {step}: {:?} {:?}",
                    text.text(),
                    text.style()
                );
                assert_eq!(changed[index], new[index], "{what}");
                assert_eq!(bounds[index], stage.bounds(twin), "{what}");
                stage.scene.destroy(twin).unwrap();
            }
            // So that the next changes meet instructions that are kept.
            stage.frame();
            assert!(stage.frame().rebuilt_groups.is_empty());
        }

        for node in nodes {
            stage.scene.destroy(node).unwrap();
        }
        stage.frame();
        // Some fonts are kept in case that they are needed again.
        assert!(stage.bitmap_fonts().len() <= 9);
    }
}

fn gradient() -> Paint {
    let stop = |offset, color| ColorStop { offset, color };
    let kind = GradientKind::Linear {
        start: Point::ZERO,
        end: Point::new(1.0, 1.0),
    };
    let stops = vec![
        stop(0.0, [1.0, 0.0, 0.0, 1.0]),
        stop(1.0, [0.0, 0.0, 1.0, 1.0]),
    ];
    Paint::Gradient(Gradient::new(kind, stops, GradientOptions::default()).into())
}

fn change_text(random: &mut Random, text: &mut Text) {
    match random.below(18) {
        0 => text.set_anchor(random.pick(&[Point::ZERO, Point::new(0.5, 1.0)])),
        1 => text.set_resolution(random.pick(&[None, Some(0.5), Some(2.0)])),
        2 => text.set_auto_generate_mipmaps(random.chance(30)),
        3 => text.set_texture_style(if random.chance(30) {
            SamplerStyle::new(WrapMode::default(), ScaleMode::Nearest)
        } else {
            SamplerStyle::default()
        }),
        4 => text.style_mut().trim = random.chance(50),
        5 => {
            text.style_mut().fill.paint = if random.chance(50) {
                gradient()
            } else {
                FillStyle::default().paint
            };
        }
        6 => {
            let shadow = text.style_mut().drop_shadow.as_mut();
            shadow
                .into_iter()
                .for_each(|shadow| shadow.color = random.pick(&[[0.0; 3], [0.0, 1.0, 0.0]]));
        }
        7..=10 => text.set_text(random.pick(&TEXTS)),
        11 => text.style_mut().filters = random.chance(60).then(|| Rc::new([filter(random)]) as _),
        // As wide as each other.
        12 => text.set_text(random.pick(&["888", "808"])),
        _ => change_style(random, text.style_mut()),
    }
}

fn filter(random: &mut Random) -> Filter {
    let program = FilterProgram::Shader(Shader::new(ShaderSource::new("", "")));
    Filter {
        enabled: random.chance(80),
        padding: random.pick(&[0.0, 7.0]),
        resolution: random.pick(&[FilterResolution::Inherit, FilterResolution::Fixed(1.0)]),
        ..Filter::new(program)
    }
}

fn copy(text: &Text) -> Text {
    let mut copy = Text::new(text.text(), text.style().clone()).with_anchor(text.anchor());
    copy.set_resolution(text.resolution());
    copy.set_auto_generate_mipmaps(text.auto_generate_mipmaps());
    copy.set_texture_style(*text.texture_style());
    copy
}

#[test]
fn changed_texts_look_like_new_ones() {
    for seed in 1..=40 {
        let mut random = Random(0x9E37_79B9_u32.wrapping_mul(seed));
        let mut stage = Stage::new();
        let place = |stage: &mut Stage, text: Text, alpha: f32, blend: BlendMode| {
            let node = stage.add(text);
            stage.scene.set_position(node, [70.0, 50.0]).unwrap();
            stage.scene.set_alpha(node, alpha).unwrap();
            stage.scene.set_blend(node, blend).unwrap();
            node
        };
        let add = |stage: &mut Stage| {
            let mut text = Text::new("", style(20.0));
            if seed % 2 == 0 {
                text.style_mut().filters = Some(Rc::new([filter(&mut Random(seed))]));
            }
            place(stage, text, 1.0, BlendMode::Normal)
        };
        let mut nodes: Vec<_> = (0..3).map(|_| add(&mut stage)).collect();
        // Takes a lot of room for a while, so that glyphs are thrown away and moved.
        let crowd = stage.add(Text::new("", style(20.0)));
        stage.frame();

        for step in 0..25 {
            for _ in 0..=random.below(3) {
                let index = random.below(nodes.len());
                let node = nodes[index];
                match random.below(12) {
                    0 => {
                        stage.scene.destroy(node).unwrap();
                        nodes[index] = add(&mut stage);
                    }
                    1 | 2 => {
                        let alpha = random.pick(&[1.0, 1.0, 0.5]);
                        stage.scene.set_alpha(node, alpha).unwrap();
                    }
                    3 => {
                        let blend = random.pick(&[BlendMode::Normal, BlendMode::Add]);
                        stage.scene.set_blend(node, blend).unwrap();
                    }
                    4 | 5 => {
                        let (size, is_small) = (60 + random.below(90), random.chance(40));
                        stage.change(crowd, |text: &mut Text| {
                            text.style_mut().font_size = size as f32;
                            text.set_text(if is_small {
                                "."
                            } else {
                                "ABCDEFGHIJKLMabcdefghijk"
                            });
                        });
                    }
                    6 => stage.resolution = random.pick(&[1.0, 2.0]),
                    _ => stage.change(node, |text: &mut Text| change_text(&mut random, text)),
                }
            }
            stage.frame();
            let picture =
                |stage: &Stage, shown: NodeId| stage.picture_of(140, 100, |node| node == shown);
            let changed: Vec<_> = nodes.iter().map(|node| picture(&stage, *node)).collect();

            let twins: Vec<_> = nodes
                .iter()
                .map(|node| {
                    let new = copy(stage.view(*node));
                    let (alpha, blend) = (stage.scene.alpha(*node), stage.scene.blend(*node));
                    place(&mut stage, new, alpha, blend)
                })
                .collect();
            stage.frame();
            for (index, twin) in twins.into_iter().enumerate() {
                let text: &Text = stage.view(nodes[index]);
                let what = format!(
                    "seed {seed}, step {step}: {:?} {:?}",
                    text.text(),
                    text.style()
                );
                let new = picture(&stage, twin);
                let difference = changed[index].difference(&new);
                assert!(difference < 1e-4, "{difference}, {what}");
                assert_eq!(stage.bounds(nodes[index]), stage.bounds(twin), "{what}");
                stage.scene.destroy(twin).unwrap();
            }
            stage.frame();
            assert!(stage.frame().rebuilt_groups.is_empty());
        }

        for node in nodes.into_iter().chain([crowd]) {
            stage.scene.destroy(node).unwrap();
        }
        for _ in 0..3 {
            stage.frame();
        }
        let resources = &stage.scene.resources;
        let pages = resources.get::<GlyphAtlas>().unwrap().page_count();
        assert!(pages <= 2, "{pages} pages");
        assert_eq!(stage.scene.textures.len(), pages);
    }
}
