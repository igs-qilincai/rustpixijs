// Ported from PixiJS v8.24.0 src/scene/text-bitmap/__tests__/BitmapFontLoader.test.ts and the font cases of
// src/assets/__tests__/Assets.test.ts and src/assets/loader/__tests__/Loader.test.ts (MIT, see
// THIRD_PARTY_NOTICES.md). The fonts are our own.

#[cfg(feature = "text")]
mod files {
    use std::rc::Rc;

    #[cfg(not(target_arch = "wasm32"))]
    use pollster::test as async_test;
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as async_test;

    use rpixi::assets::{AssetData, AssetError, AssetStores, FontAsset, UnresolvedAsset};
    use rpixi_text::style::{FontStyle, TextStyle};

    use crate::support::{BASE, FONT, World};

    const WOFF: &[u8] = include_bytes!("../fixtures/RpixiTestSans.woff");
    const WOFF2: &[u8] = include_bytes!("../fixtures/RpixiTestSans.woff2");

    /// Whether text in this family uses the first face of the asset.
    fn finds(world: &mut World, style: &TextStyle, font: &FontAsset, index: usize) -> bool {
        let faces = world.fonts.resolve(style).unwrap();
        faces[0].id == font.faces[index] && !faces[0].synthetic_bold && !faces[0].synthetic_italic
    }

    fn in_family(family: &str) -> TextStyle {
        TextStyle {
            font_family: vec![family.to_owned()],
            ..Default::default()
        }
    }

    /// WOFF2 like the font of PixiJS, if this build can read it.
    async fn ready() -> (World, &'static str) {
        let world = World::ready().await;
        if !cfg!(feature = "woff") {
            return (world, "fonts/test-sans.ttf");
        }
        world.site.add("fonts/test-sans.woff2", WOFF2);
        (world, "fonts/test-sans.woff2")
    }

    #[async_test]
    async fn should_load_a_font() {
        let (mut world, url) = ready().await;
        let font: Rc<FontAsset> = world.load(url).await;
        assert_eq!(font.family, "Test Sans");
        assert_eq!(font.faces.len(), 1);
        assert!(finds(&mut world, &in_family("Test Sans"), &font, 0));
    }

    #[async_test]
    async fn should_load_a_font_with_custom_attributes() {
        let (mut world, url) = ready().await;
        let data = AssetData::new()
            .with("family", "Overridden")
            .with("style", "italic")
            .with("weights", vec!["normal", "900"]);
        let asset = UnresolvedAsset::new(url).with_data(data);
        let font: Rc<FontAsset> = world.load(asset).await;
        assert_eq!(font.family, "Overridden");
        assert_eq!(font.faces.len(), 2);
        let style = TextStyle {
            font_style: FontStyle::Italic,
            ..in_family("Overridden")
        };
        assert!(finds(&mut world, &style, &font, 0));
        // The weights share the work.
        let count = world.site.take_decompressed();
        assert_eq!(count, usize::from(cfg!(feature = "woff")));
    }

    #[async_test]
    async fn should_unload_a_font() {
        let (mut world, url) = ready().await;
        for _ in 0..3 {
            world.load::<Rc<FontAsset>>(url).await;
            assert!(!world.fonts.is_empty());
            world.unload(url).await;
            assert!(world.fonts.is_empty());
        }
    }

    #[async_test]
    async fn should_load_fonts_with_spaces_in_their_urls() {
        let mut world = World::ready().await;
        for url in ["fonts/url with space.ttf", "fonts/url%20with%20space.ttf"] {
            assert!(world.try_load::<Rc<FontAsset>>(url).await.is_ok(), "{url}");
        }
    }

    #[async_test]
    async fn should_load_a_font_from_a_data_url() {
        let mut world = World::ready().await;
        let mut url = "data:font/ttf,".to_owned();
        for byte in FONT {
            url.push_str(&format!("%{byte:02x}"));
        }
        let data = AssetData::new().with("family", "Data");
        let asset = UnresolvedAsset::new(url).with_data(data);
        let font: Rc<FontAsset> = world.load(asset).await;
        assert!(finds(&mut world, &in_family("Data"), &font, 0));
    }

    #[async_test]
    async fn damaged_fonts_are_errors_and_leave_nothing() {
        let mut world = World::ready().await;
        world.site.add("fonts/bad.ttf", &FONT[..FONT.len() / 3]);
        world.site.add("fonts/none.ttf", b"");
        for name in ["bad.ttf", "none.ttf"] {
            let result = world
                .try_load::<Rc<FontAsset>>(format!("fonts/{name}"))
                .await;
            let error = result.unwrap_err();
            assert!(
                matches!(error.cause(), AssetError::Invalid { .. }),
                "{error}"
            );
        }
        assert!(world.fonts.is_empty());
    }

    #[cfg(feature = "woff")]
    #[async_test]
    async fn the_format_does_not_depend_on_the_name() {
        let mut world = World::ready().await;
        world.site.add("fonts/a.ttf", WOFF2);
        world.site.add("fonts/b.woff2", WOFF);
        world.site.add("fonts/c.woff", FONT);
        for (name, family) in [("a.ttf", "A"), ("b.woff2", "B"), ("c.woff", "C")] {
            let font: Rc<FontAsset> = world.load(format!("fonts/{name}")).await;
            assert!(finds(&mut world, &in_family(family), &font, 0), "{name}");
        }
        assert_eq!(world.site.take_decompressed(), 2);
    }

    #[cfg(feature = "woff")]
    #[async_test]
    async fn damaged_compressed_fonts_are_errors() {
        let mut world = World::ready().await;
        world.site.add("fonts/a.woff", &WOFF[..WOFF.len() / 2]);
        world.site.add("fonts/b.woff2", &WOFF2[..WOFF2.len() / 2]);
        for name in ["a.woff", "b.woff2"] {
            let result = world
                .try_load::<Rc<FontAsset>>(format!("fonts/{name}"))
                .await;
            assert_eq!(
                result.unwrap_err().to_string(),
                format!(
                    "failed to load {BASE}fonts/{name}: invalid font: the compressed data is damaged"
                )
            );
        }
        assert!(world.fonts.is_empty());
    }

    #[cfg(not(feature = "woff"))]
    #[async_test]
    async fn compressed_fonts_name_the_feature() {
        let mut world = World::ready().await;
        world.site.add("fonts/a.woff", WOFF);
        world.site.add("fonts/b.woff2", WOFF2);
        for (name, format) in [("a.woff", "WOFF"), ("b.woff2", "WOFF2")] {
            let result = world
                .try_load::<Rc<FontAsset>>(format!("fonts/{name}"))
                .await;
            let error = result.unwrap_err();
            assert!(matches!(error.cause(), AssetError::Unsupported(_)));
            assert_eq!(
                error.to_string(),
                format!(
                    "failed to load {BASE}fonts/{name}: this build cannot read {format} fonts, \
                     it needs the feature `woff`"
                )
            );
        }
        assert!(world.fonts.is_empty());
    }

    #[async_test]
    async fn fonts_need_a_library() {
        let mut world = World::ready().await;
        let loading = world.assets.load::<Rc<FontAsset>>("fonts/test-sans.ttf");
        let stores = AssetStores::new(&mut world.textures);
        let error = world.assets.complete(stores, loading).await.unwrap_err();
        assert!(matches!(error.cause(), AssetError::Unsupported(_)));
    }
}

#[cfg(feature = "bitmap-text")]
mod bitmap {
    use std::rc::Rc;

    #[cfg(not(target_arch = "wasm32"))]
    use pollster::test as async_test;
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as async_test;

    use rpixi::assets::{BitmapFont, FromAsset, Spritesheet, UnresolvedAsset};
    use rpixi_core::interface::{ScaleMode, Texture};
    use rpixi_core::shapes::Rectangle;
    use rpixi_text::bitmap_font::DistanceFieldKind;

    use crate::support::{BASE, PICTURE, World};

    /// A on the first image, B on the second.
    fn as_text(info: &str, pages: [&str; 2]) -> String {
        let [first, second] = pages;
        format!(
            "{info}\ncommon lineHeight=24 base=18 scaleW=26 scaleH=37 pages=2 packed=0\n\
             page id=0 file=\"{first}\"\npage id=1 file=\"{second}\"\nchars count=2\n\
             char id=65 x=2 y=3 width=19 height=20 xoffset=1 yoffset=2 xadvance=21 page=0 chnl=15\n\
             char id=66 x=4 y=5 width=6 height=7 xoffset=0 yoffset=0 xadvance=8 page=1 chnl=15\n\
             kernings count=1\nkerning first=65 second=66 amount=-2\n"
        )
    }

    const INFO: &str = "info face=\"Pixel\" size=24 bold=0 italic=0";
    const PAGES: [&str; 2] = ["ab.png", "c d.png"];

    const XML: &str = r#"<?xml version="1.0"?><font><info face="Pixel" size="24"/>
        <common lineHeight="24" base="18" scaleW="26" scaleH="37" pages="2"/>
        <pages><page id="0" file="ab.png"/><page id="1" file="c d.png"/></pages>
        <chars count="2">
            <char id="65" x="2" y="3" width="19" height="20" xoffset="1" yoffset="2" xadvance="21" page="0"/>
            <char id="66" x="4" y="5" width="6" height="7" xoffset="0" yoffset="0" xadvance="8" page="1"/>
        </chars></font>"#;

    async fn world() -> World {
        let world = World::ready().await;
        for (name, content) in [
            ("text.fnt", as_text(INFO, PAGES)),
            ("text.txt", as_text(INFO, PAGES)),
            (
                "shuffled.fnt",
                as_text("info size=24 bold=0 face=\"Pixel\"", PAGES),
            ),
            (
                "swapped.fnt",
                as_text(INFO, [PAGES[1], PAGES[0]])
                    .replace("page id=0", "page id=first")
                    .replace("page id=1", "page id=0")
                    .replace("page id=first", "page id=1"),
            ),
            ("markup.fnt", XML.to_owned()),
            ("markup.xml", XML.to_owned()),
        ] {
            world
                .site
                .add(&format!("fonts/{name}"), content.into_bytes());
        }
        for page in PAGES {
            world.site.add(&format!("fonts/{page}"), PICTURE);
        }
        world
    }

    fn check(world: &World, font: &BitmapFont, query: &str) {
        let letter = |text: &str| {
            let texture = &font.chars[text].texture;
            (world.origin(texture), texture.frame().frame.unwrap())
        };
        let page = |index: usize| format!("{BASE}fonts/{}{query}", PAGES[index]);
        let a = Rectangle::new(2.0, 3.0, 19.0, 20.0);
        assert_eq!(letter("A"), (page(0), a));
        assert_eq!(letter("B"), (page(1), Rectangle::new(4.0, 5.0, 6.0, 7.0)));
        assert!(!font.chars.contains_key("C"));
        assert_eq!(font.data.line_height, 24.0);
        assert_eq!(font.chars["A"].data.x_advance, 21.0);
    }

    #[async_test]
    async fn should_register_bitmap_fonts_of_all_kinds() {
        for name in [
            "text.fnt",
            "text.txt",
            "shuffled.fnt",
            "markup.fnt",
            "markup.xml",
        ] {
            let mut world = world().await;
            let url = format!("fonts/{name}");
            let font: Rc<BitmapFont> = world.load(url.as_str()).await;
            check(&world, &font, "");
            for key in [url.as_str(), &format!("{url}-bitmap"), "Pixel-bitmap"] {
                assert!(world.assets.has(key), "{key}");
            }
            assert_eq!(world.textures.len(), 2);

            world.unload(&url).await;
            assert!(!world.assets.has("Pixel-bitmap"));
            assert!(world.textures.is_empty());
        }
    }

    #[async_test]
    async fn texts_find_fonts_until_they_are_unloaded() {
        let mut world = world().await;
        let asset = UnresolvedAsset::from("fonts/text.fnt")
            .with_alias("letters")
            .with_alias("glyphs");
        let font: Rc<BitmapFont> = world.load(asset).await;
        let (id, library) = (font.id.unwrap(), &world.bitmap_fonts);
        for name in [
            "Pixel",
            "letters",
            "glyphs",
            &format!("{BASE}fonts/text.fnt"),
        ] {
            assert_eq!(library.find(name), Some(id), "{name}");
        }
        let installed = library.get(id).unwrap();
        let sources = |pages: &[Texture]| pages.iter().map(Texture::source).collect::<Vec<_>>();
        assert_eq!(sources(installed.pages()), sources(&font.pages));
        let letter = installed.glyph_texture("A", &world.textures).unwrap();
        let expected = &font.chars["A"].texture;
        assert_eq!(letter.source(), expected.source());
        assert_eq!(letter.frame().frame, expected.frame().frame);

        // Another font takes the name. The first one keeps the others.
        let other: Rc<BitmapFont> = world.load("fonts/markup.fnt").await;
        assert_eq!(world.bitmap_fonts.find("Pixel"), other.id);
        assert_eq!(world.bitmap_fonts.find("letters"), font.id);
        world.unload("fonts/markup.fnt").await;
        assert_eq!(world.bitmap_fonts.find("Pixel"), None);
        world.unload("letters").await;
        assert!(world.bitmap_fonts.is_empty());
        assert!(world.textures.is_empty());
    }

    #[async_test]
    async fn should_register_bitmap_font_with_url_params() {
        let mut world = world().await;
        let font: Rc<BitmapFont> = world.load("fonts/text.fnt?version=1.0.0").await;
        check(&world, &font, "?version=1.0.0");
    }

    /// Characters count the pages in the order of the file, whatever their ids are.
    #[async_test]
    async fn should_split_fonts_by_the_order_of_their_pages() {
        let mut world = world().await;
        let font: Rc<BitmapFont> = world.load("fonts/swapped.fnt").await;
        assert!(world.origin(&font.chars["A"].texture).ends_with("c d.png"));
        assert!(world.origin(&font.chars["B"].texture).ends_with("ab.png"));
    }

    #[async_test]
    async fn distance_fields_are_smooth_and_have_no_other_resolution() {
        let mut world = world().await;
        world.site.add("fonts/a@2x.png", PICTURE);
        world.site.add("fonts/b.png", PICTURE);
        for (name, kind) in [
            ("sdf", DistanceFieldKind::Sdf),
            ("msdf", DistanceFieldKind::Msdf),
        ] {
            let info = format!("{INFO}\ndistanceField fieldType={name} distanceRange=4");
            let content = as_text(&info, ["a@2x.png", "b.png"]);
            let url = format!("fonts/{name}.fnt");
            world.site.add(&url, content.into_bytes());
            let font: Rc<BitmapFont> = world.load(url).await;
            let field = font.data.distance_field.unwrap();
            assert_eq!((field.kind, field.range), (kind, 4.0));
            let descriptor = world.describe(&font.pages[0]);
            assert_eq!(descriptor.resolution, 1.0);
            assert_eq!(descriptor.style.mag_filter, ScaleMode::Linear);
            assert_eq!(descriptor.mip_level_count, 1);
        }
        let regular: Rc<BitmapFont> = world.load("fonts/text.fnt").await;
        assert_eq!(regular.data.distance_field, None);
    }

    #[async_test]
    async fn should_do_nothing_if_the_resource_is_no_font() {
        let mut world = world().await;
        let wishes = "<?xml version=\"1.0\"?><!DOCTYPE WISHES<!ELEMENT WISHES (to, from)>\
                      <Wishes >Have a good day!!</WISHES >";
        world.site.add("wishes.xml", wishes.as_bytes());
        world.site.add("letters.fnt", b"abcdefg");
        world.site.add("info.txt", b"info that is no font");
        for (url, content) in [
            ("wishes.xml", wishes),
            ("letters.fnt", "abcdefg"),
            ("info.txt", "info that is no font"),
        ] {
            assert_eq!(world.load::<String>(url).await, content);
        }
        world.site.add("notAFont.png", PICTURE);
        world.site.add("notAFont.txt", b"notAFont.png");
        assert!(world.try_load::<Texture>("notAFont.png").await.is_ok());
        assert_eq!(world.load::<String>("notAFont.txt").await, "notAFont.png");
    }

    #[async_test]
    async fn a_page_can_be_unloaded_while_its_font_is_loading() {
        let mut world = world().await;
        let url = "fonts/text.fnt";
        world.site.hold("fonts/c d.png");
        let loading = world.assets.load::<Rc<BitmapFont>>(url);
        world.until(|world| world.textures.len() == 1).await;
        world.unload("fonts/ab.png").await;
        assert!(world.textures.is_empty());
        world.site.resume();
        world.wait(loading).await.unwrap();
        world.update();
        assert!(!world.assets.has(url));
        let font: Rc<BitmapFont> = world.load(url).await;
        assert!(font.pages.iter().all(|page| world.is_alive(page)));
        check(&world, &font, "");
    }

    #[async_test]
    async fn damaged_bitmap_fonts_are_errors() {
        let mut world = world().await;
        for (name, content) in [
            ("page.fnt", as_text(INFO, ["missing.png", "ab.png"])),
            ("cut.xml", XML[..XML.len() - 30].to_owned()),
            ("self.fnt", as_text(INFO, ["self.fnt", "ab.png"])),
        ] {
            world
                .site
                .add(&format!("fonts/{name}"), content.into_bytes());
            let result = world
                .try_load::<Rc<BitmapFont>>(format!("fonts/{name}"))
                .await;
            assert!(result.is_err(), "{name}");
        }
    }

    #[async_test]
    async fn other_kinds_are_not_converted() {
        let mut world = world().await;
        let font: rpixi::assets::Asset = world.load("fonts/text.fnt").await;
        assert!(Rc::<Spritesheet>::from_asset(&font).is_none());
        assert!(Texture::from_asset(&font).is_none());
        assert!(Rc::<BitmapFont>::from_asset(&font).is_some());
    }
}
