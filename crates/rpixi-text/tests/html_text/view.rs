// Based on PixiJS v8.24.0 src/scene/text-html/__tests__/HTMLText.test.ts
// (MIT, see THIRD_PARTY_NOTICES.md).
use super::common::{Stage, style};
use rpixi_core::interface::{FrameInput, SamplerStyle, ScaleMode, WrapMode};
use rpixi_core::math::Point;
use rpixi_text::atlas::GlyphAtlas;
use rpixi_text::html_text::{
    HtmlText, default_auto_generate_mipmaps, set_default_auto_generate_mipmaps,
};

#[test]
fn creation_measurement_and_setting_new_markup() {
    let mut stage = Stage::new();
    let original = "<b>Test</b>";
    let anchor = Point::new(0.5, 0.5);
    let node = stage.add(
        HtmlText::new(original, style(22.))
            .with_anchor(anchor)
            .with_resolution(2.),
    );
    let area = stage.bounds(node);
    let view = stage.view::<HtmlText>(node);
    assert_eq!(view.text(), original);
    assert_eq!(view.layout().text, "Test");
    assert_eq!(view.anchor(), anchor);
    assert_eq!(view.resolution(), Some(2.));
    assert!(area.max_x > 0. && area.max_y > 0.);
    assert_eq!((area.min_x, area.min_y), (-area.max_x, -area.max_y));
    stage.change(node, |view: &mut HtmlText| view.style_mut().padding = 100.);
    assert_eq!(stage.bounds(node), area);
    stage.change(node, |view: &mut HtmlText| {
        view.set_anchor(Point::ZERO);
        view.set_resolution(None);
        view.set_style(style(18.));
        view.set_text("one<br>two&nbsp;three<broken");
    });
    stage.frame();
    let view = stage.view::<HtmlText>(node);
    assert_eq!(view.text(), "one<br>two&nbsp;three<broken");
    assert_eq!(super::lines(view.layout()), ["one", "two\u{a0}three"]);
    assert_eq!(view.style().font_size, 18.);
    stage.change(node, |view: &mut HtmlText| view.set_text(""));
    stage.frame();
    // The mesh can retain a collapsed quad for the next edit.
    assert!(stage.elements().iter().all(|e| e.texture.is_none()));
    assert_eq!(stage.picture(160, 80).ink(), None);
}

#[test]
fn requested_sampler_and_mipmaps_reach_the_texture() {
    let nearest = SamplerStyle::new(WrapMode::default(), ScaleMode::Nearest);
    assert!(!default_auto_generate_mipmaps());
    for default in [false, true] {
        set_default_auto_generate_mipmaps(default);
        for explicit in [None, Some(false), Some(true)] {
            let mut view = HtmlText::new("sample", style(30.));
            if let Some(value) = explicit {
                view = view.with_auto_generate_mipmaps(value);
            }
            view.set_texture_style(nearest);
            let expected = explicit.unwrap_or(default);
            assert_eq!(view.auto_generate_mipmaps(), expected);
            assert_eq!(*view.texture_style(), nearest);
            let mut stage = Stage::new();
            let node = stage.add(view);
            stage.frame();
            let texture = stage.elements()[0].texture.unwrap();
            let descriptor = stage.scene.textures.get(texture).unwrap().descriptor();
            assert_eq!(descriptor.generate_mipmaps, expected);
            assert_eq!(descriptor.mip_level_count > 1, expected);
            assert_eq!(descriptor.style, nearest);
            stage.change(node, |view: &mut HtmlText| {
                view.set_auto_generate_mipmaps(!expected);
                view.set_texture_style(SamplerStyle::default());
            });
            stage.frame();
            let texture = stage.elements()[0].texture.unwrap();
            let descriptor = stage.scene.textures.get(texture).unwrap().descriptor();
            assert_eq!(descriptor.generate_mipmaps, !expected);
            assert_eq!(descriptor.style, SamplerStyle::default());
        }
    }
    set_default_auto_generate_mipmaps(false);
}

#[test]
fn unused_and_resized_pictures_release_their_textures() {
    let mut stage = Stage::new();
    let first = stage.add(HtmlText::new("abc", style(22.)).with_auto_generate_mipmaps(true));
    let report = stage.scene.update(&FrameInput {
        root: stage.root,
        resolution: 1.,
        delta_ms: 16.,
    });
    assert!(report.errors.is_empty());
    assert!(!stage.scene.textures.is_empty());
    stage.scene.destroy(first).unwrap();
    stage.resolution = 2.;
    stage.frame();
    assert!(stage.scene.textures.is_empty());
    for n in 1..10 {
        let node =
            stage.add(HtmlText::new("A".repeat(n), style(24.)).with_auto_generate_mipmaps(true));
        stage.frame();
        let id = stage.elements()[0].texture.unwrap();
        stage.resolution *= 2.;
        stage.frame();
        let larger = stage.elements()[0].texture.unwrap();
        assert_ne!(larger, id);
        stage.scene.destroy(node).unwrap();
        stage.resolution = 2.;
        stage.frame();
        assert!(stage.scene.textures.is_empty());
    }
    stage.frame();
    stage.frame();
    let atlas = stage.scene.resources.get::<GlyphAtlas>().unwrap();
    assert_eq!(atlas.page_count(), 0);
}

#[test]
fn underline_and_strike_cover_their_own_spans() {
    let mut stage = Stage::new();
    let node = stage.add(HtmlText::new(
        r#"<span style="color:#FF000080"><u>A<s>B</s></u></span>C"#,
        style(40.),
    ));
    stage.frame();
    let layout = stage.view::<HtmlText>(node).layout();
    let baseline = layout.lines[0].baseline;
    let below = (baseline + 3.).round() as usize;
    let middle = (baseline - 13.).round() as usize;
    let image = stage.picture(180, 100);
    let mut starts = layout.spans.iter().map(|span| span.x.round() as usize + 1);
    let (a, b, c) = (
        starts.next().unwrap(),
        starts.next().unwrap(),
        starts.next().unwrap(),
    );
    for x in [a, b] {
        let red = image.at(x, below);
        assert!(
            (red[0] - 0.5).abs() < 0.01 && (red[3] - 0.5).abs() < 0.01,
            "{red:?}"
        );
        assert_eq!(&red[1..3], &[0., 0.]);
    }
    assert_eq!(image.at(c, below), [0.; 4]);
    assert_eq!(image.at(a, middle), [0.; 4]);
    assert!(image.at(b, middle)[0] > 0.49);
    stage.change(node, |view: &mut HtmlText| view.set_text("<s> </s>"));
    stage.frame();
    assert!(stage.picture(100, 100).sum(3) > 0.);
}
