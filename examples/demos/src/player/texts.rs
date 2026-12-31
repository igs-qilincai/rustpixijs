//! Which texts a stage shows. The comparison has other rules for them, so it wants to know what they are, and also
//! pictures without them. The counterpart for PixiJS is `describeTexts` in `tests/demos/page/pixi.js`.

use std::collections::BTreeMap;

use rpixi_core::color::Color;
use rpixi_core::interface::{
    FillStyle, GradientKind, LineJoin, NodeId, NodeKind, Paint, SceneError, StrokeStyle,
    TextureLibrary, TextureSpace,
};
use rpixi_core::math::Matrix;
use rpixi_core::scene::Scene;
use serde::Serialize;

/// Everything the comparison wants to know about a text.
#[derive(Debug, Serialize)]
pub struct TextDescription {
    #[serde(flatten)]
    pub content: TextContent,
    pub alpha: f32,
    /// `#rrggbb`.
    pub tint: String,
    /// Left, top, width and height on the screen.
    pub bounds: [f32; 4],
}

/// What a text says about itself.
#[derive(Debug, Serialize)]
pub struct TextContent {
    pub kind: TextKind,
    pub text: String,
    /// Families, weight and style, such as `Arial, sans-serif 700 italic`.
    pub font: String,
    pub size: f32,
    /// `None` for HTML.
    pub lines: Option<usize>,
    pub fill: PaintDescription,
    pub stroke: Option<StrokeDescription>,
    pub shadow: Option<ShadowDescription>,
    pub tags: Option<BTreeMap<String, TagDescription>>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub enum TextKind {
    Text,
    BitmapText,
    #[serde(rename = "HTMLText")]
    HtmlText,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum PaintDescription {
    /// `#rrggbbaa`.
    Color(String),
    Gradient {
        gradient: &'static str,
        space: &'static str,
        /// A point, or a center with its radius.
        from: Vec<f32>,
        to: Vec<f32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        scale: Option<f32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        rotation: Option<f32>,
        /// Offset and color.
        stops: Vec<(f32, String)>,
    },
    Pattern {
        /// Size of the texture.
        pattern: [f32; 2],
        transform: Option<[f32; 6]>,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrokeDescription {
    pub paint: PaintDescription,
    pub width: f32,
    pub join: &'static str,
    pub miter_limit: f32,
}

#[derive(Debug, Serialize)]
pub struct ShadowDescription {
    pub alpha: f32,
    pub angle: f32,
    pub blur: f32,
    /// `#rrggbb`.
    pub color: String,
    pub distance: f32,
}

/// What the style of a tag says. Everything else is that of the text.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagDescription {
    pub font_family: Option<String>,
    pub font_weight: Option<String>,
    pub font_style: Option<String>,
    pub size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<PaintDescription>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<StrokeDescription>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<ShadowDescription>,
}

/// Recognizes texts, with the exception of a `BitmapText` whose font comes from a file.
///
/// rpixi has no texts yet. Whoever adds them describes them here, and this module does the rest.
fn text_of(_node: &NodeKind, _textures: &TextureLibrary) -> Option<TextContent> {
    None
}

/// The texts below a node in the order in which they are drawn.
pub fn describe(scene: &mut Scene, root: NodeId) -> Result<Vec<TextDescription>, SceneError> {
    let mut texts = Vec::new();
    for node in shown_nodes(scene, root) {
        let kind = scene.kind(node);
        let content = kind.and_then(|kind| text_of(kind, &scene.textures));
        let Some(content) = content.filter(|content| !content.text.is_empty()) else {
            continue;
        };
        let bounds = scene.global_bounds(node)?.rectangle();
        let [r, g, b] = scene.global_tint(node)?;
        texts.push(TextDescription {
            content,
            alpha: scene.global_alpha(node)?,
            tint: format!("#{r:02x}{g:02x}{b:02x}"),
            bounds: [bounds.x, bounds.y, bounds.width, bounds.height],
        });
    }
    Ok(texts)
}

/// Those that draw something themselves.
fn shown_nodes(scene: &Scene, root: NodeId) -> Vec<NodeId> {
    let mut nodes = Vec::new();
    let mut waiting = vec![root];
    while let Some(node) = waiting.pop() {
        if !scene.visible(node) || scene.alpha(node) == 0.0 || !scene.renderable(node) {
            continue;
        }
        if scene.kind(node).is_some_and(|kind| kind.view().is_some()) {
            nodes.push(node);
        }
        waiting.extend(scene.children(node).iter().rev());
    }
    nodes
}

/// Leaves out the texts below a node until [`show`] gets the result. In contrast to being invisible, this does not
/// change any bounds, and so not what filters and caches cover.
pub(super) fn hide(scene: &mut Scene, root: NodeId) -> Vec<NodeId> {
    hide_if(scene, root, |scene, node| {
        let kind = scene.kind(node);
        kind.is_some_and(|kind| text_of(kind, &scene.textures).is_some())
    })
}

fn hide_if(
    scene: &mut Scene,
    root: NodeId,
    is_text: impl Fn(&Scene, NodeId) -> bool,
) -> Vec<NodeId> {
    let mut nodes = shown_nodes(scene, root);
    nodes.retain(|&node| is_text(scene, node) && scene.set_renderable(node, false).is_ok());
    nodes
}

pub(super) fn show(scene: &mut Scene, nodes: Vec<NodeId>) {
    for node in nodes {
        // It is no error if one was deleted.
        _ = scene.set_renderable(node, true);
    }
}

/// `#rrggbbaa`.
fn hexa(color: [f32; 4]) -> String {
    Color::new(color).unwrap_or_default().to_hexa()
}

/// For the fill of a text.
pub fn describe_paint(style: &FillStyle, textures: &TextureLibrary) -> PaintDescription {
    let size = |texture: &rpixi_core::interface::Texture| {
        let frame = textures.layout(texture).map(|layout| layout.orig);
        frame.map_or([0.0; 2], |frame| [frame.width, frame.height])
    };
    let list = |Matrix { a, b, c, d, tx, ty }: Matrix| [a, b, c, d, tx, ty];
    match &style.paint {
        Paint::Gradient(gradient) => {
            let space = match gradient.options().space {
                TextureSpace::Local => "local",
                TextureSpace::Global => "global",
            };
            let stops = gradient.stops().iter();
            let stops = stops.map(|stop| (stop.offset, hexa(stop.color))).collect();
            match *gradient.kind() {
                GradientKind::Linear { start, end } => PaintDescription::Gradient {
                    gradient: "linear",
                    space,
                    from: vec![start.x, start.y],
                    to: vec![end.x, end.y],
                    scale: None,
                    rotation: None,
                    stops,
                },
                GradientKind::Radial {
                    center,
                    inner_radius,
                    outer_center,
                    outer_radius,
                    scale,
                    rotation,
                } => PaintDescription::Gradient {
                    gradient: "radial",
                    space,
                    from: vec![center.x, center.y, inner_radius],
                    to: vec![outer_center.x, outer_center.y, outer_radius],
                    scale: Some(scale),
                    rotation: Some(rotation),
                    stops,
                },
            }
        }
        Paint::Pattern(pattern) => PaintDescription::Pattern {
            pattern: size(&pattern.texture),
            transform: Some(list(pattern.transform)),
        },
        Paint::Texture {
            texture, matrix, ..
        } => PaintDescription::Pattern {
            pattern: size(texture),
            transform: matrix.map(list),
        },
        _ => {
            let [r, g, b] = style.color;
            PaintDescription::Color(hexa([r, g, b, style.alpha]))
        }
    }
}

/// For the outline of a text.
pub fn describe_stroke(style: &StrokeStyle, textures: &TextureLibrary) -> StrokeDescription {
    StrokeDescription {
        paint: describe_paint(&style.fill, textures),
        width: style.width,
        join: match style.join {
            LineJoin::Miter => "miter",
            LineJoin::Round => "round",
            LineJoin::Bevel => "bevel",
        },
        miter_limit: style.miter_limit,
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use rpixi_core::interface::{ColorStop, Gradient, GradientOptions, Pattern, TextureDescriptor};
    use rpixi_core::math::Point;
    use rpixi_core::scene::Sprite;
    use serde_json::json;

    use super::*;

    #[test]
    fn only_shown_texts_are_hidden_and_shown_again() {
        let mut scene = Scene::new();
        let root = scene.create(NodeKind::Container);
        let mut add = |parent, label: &str| {
            let node = scene.create(Sprite::default());
            scene.set_label(node, label).unwrap();
            scene.add_child(parent, node).unwrap();
            node
        };
        let picture = add(root, "picture");
        let text = add(picture, "text");
        let left_out = add(root, "text");
        let invisible = add(root, "text");
        scene.set_renderable(left_out, false).unwrap();
        scene.set_visible(invisible, false).unwrap();

        let is_text = |scene: &Scene, node| scene.label(node) == Some("text");
        assert_eq!(shown_nodes(&scene, root), [picture, text]);
        let hidden = hide_if(&mut scene, root, is_text);
        assert_eq!(hidden, [text]);
        assert!(!scene.renderable(text) && scene.renderable(picture));
        show(&mut scene, hidden);
        assert!(scene.renderable(text));
        assert!(!scene.renderable(left_out));
    }

    /// The other side of the comparison is `describePaint` in `tests/demos/page/pixi.js`.
    #[test]
    fn paints_are_written_like_those_of_pixi() {
        let mut textures = TextureLibrary::default();
        let check = |paint: Paint, expected: serde_json::Value| {
            let style = FillStyle {
                color: [1.0, 0.0, 0.2],
                alpha: 0.4,
                paint,
            };
            let found = describe_paint(&style, &textures);
            assert_eq!(serde_json::to_value(found).unwrap(), expected);
        };
        check(Paint::Solid, json!("#ff003366"));
        let stops = vec![
            ColorStop {
                offset: 0.0,
                color: [1.0; 4],
            },
            ColorStop {
                offset: 0.5,
                color: [0.0, 0.0, 0.0, 0.0],
            },
        ];
        let stops_text = json!([[0.0, "#ffffffff"], [0.5, "#00000000"]]);
        let linear = GradientKind::Linear {
            start: Point::new(1.0, 2.0),
            end: Point::new(3.0, 4.0),
        };
        let gradient = Gradient::new(linear, stops.clone(), GradientOptions::default());
        check(
            Paint::Gradient(Rc::new(gradient)),
            json!({
                "gradient": "linear", "space": "local", "from": [1.0, 2.0], "to": [3.0, 4.0], "stops": stops_text,
            }),
        );
        let radial = GradientKind::Radial {
            center: Point::new(1.0, 2.0),
            inner_radius: 3.0,
            outer_center: Point::new(4.0, 5.0),
            outer_radius: 6.0,
            scale: 1.0,
            rotation: 0.0,
        };
        let options = GradientOptions {
            space: TextureSpace::Global,
            ..GradientOptions::default()
        };
        check(
            Paint::Gradient(Rc::new(Gradient::new(radial, stops, options))),
            json!({
                "gradient": "radial", "space": "global", "from": [1.0, 2.0, 3.0], "to": [4.0, 5.0, 6.0],
                "scale": 1.0, "rotation": 0.0, "stops": stops_text,
            }),
        );
        let descriptor = TextureDescriptor {
            resolution: 2.0,
            ..TextureDescriptor::new(4, 2)
        };
        let id = textures.create(descriptor, vec![0; 32]).unwrap();
        let style = FillStyle {
            paint: Paint::Pattern(Rc::new(Pattern::new(id.into()))),
            ..FillStyle::default()
        };
        let found = serde_json::to_value(describe_paint(&style, &textures)).unwrap();
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        assert_eq!(
            found,
            json!({ "pattern": [2.0, 1.0], "transform": identity })
        );
    }

    #[test]
    fn strokes_and_kinds_have_the_names_of_pixi() {
        let stroke = describe_stroke(&StrokeStyle::default(), &TextureLibrary::default());
        let expected =
            json!({ "paint": "#ffffffff", "width": 1.0, "join": "miter", "miterLimit": 10.0 });
        assert_eq!(serde_json::to_value(stroke).unwrap(), expected);
        let kinds = [TextKind::Text, TextKind::BitmapText, TextKind::HtmlText];
        let expected = json!(["Text", "BitmapText", "HTMLText"]);
        assert_eq!(serde_json::to_value(kinds).unwrap(), expected);
    }
}
