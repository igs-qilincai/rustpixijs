// Ported from PixiJS v8.24.0 src/assets/loader/parsers/loadWebFont.ts (MIT, see THIRD_PARTY_NOTICES.md).

use std::rc::Rc;

use rpixi_text::TextError;
use rpixi_text::font::{FaceId, FontDescriptor};
use rpixi_text::style::FontStyle;

use crate::assets::url::is_font;
use crate::assets::{
    Asset, AssetData, AssetError, LoadContext, LoaderParser, LocalFuture, ResolvedAsset, path,
};

/// A font file that text can use.
#[derive(Clone, Debug)]
pub struct FontAsset {
    /// The name for text styles.
    pub family: String,
    /// The faces in the font library.
    pub faces: Vec<FaceId>,
    pub url: String,
}

/// The family that a font file gets from its name: `my-font.ttf` becomes `My Font`.
pub fn font_family_name(url: &str) -> String {
    let name = path::basename_without(url, &path::extname(url));
    let words: Vec<_> = name
        .to_lowercase()
        .split(['-', '_', ' '])
        .map(|word| {
            let mut letters = word.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        })
        .collect();
    words.join(" ")
}

/// One descriptor for each weight. Files are taken for regular ones if there are no weights, as in CSS.
fn descriptors(family: &str, data: &AssetData) -> Vec<FontDescriptor> {
    let style = match data.text("style") {
        Some(style) if style.starts_with("oblique") => FontStyle::Oblique,
        Some("italic") => FontStyle::Italic,
        _ => FontStyle::Normal,
    };
    let weight = |name: &str| match name {
        "normal" => Some(400),
        "bold" => Some(700),
        _ => name
            .parse()
            .ok()
            .filter(|weight: &u16| (100..=900).contains(weight) && weight.is_multiple_of(100)),
    };
    let weights: Vec<u16> = match data.get("weights").and_then(|list| list.as_array()) {
        Some(list) => list
            .iter()
            .filter_map(|value| weight(value.as_str()?))
            .collect(),
        None => vec![400],
    };
    weights
        .into_iter()
        .map(|weight| FontDescriptor {
            family: Some(family.to_owned()),
            weight: Some(weight),
            style: Some(style),
        })
        .collect()
}

pub(in crate::assets) struct LoadFont;

impl LoaderParser for LoadFont {
    fn id(&self) -> &str {
        "web-font"
    }

    fn name(&self) -> &str {
        "loadWebFont"
    }

    fn priority(&self) -> i32 {
        0
    }

    fn test(&self, url: &str, _: &ResolvedAsset) -> bool {
        is_font(url)
    }

    fn load(
        &self,
        url: &str,
        asset: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<Asset, AssetError>> {
        let bytes = ctx.fetch(url);
        let family = match asset.data.text("family") {
            Some(family) => family.to_owned(),
            None => font_family_name(url),
        };
        let descriptors = descriptors(&family, &asset.data);
        let (ctx, url) = (ctx.clone(), url.to_owned());
        Box::pin(async move {
            let bytes = bytes.await?.into_vec();
            let loaded = ctx.commit(move |stores| {
                let Some(fonts) = stores.fonts.as_deref_mut() else {
                    return Err(AssetError::Unsupported(
                        "fonts need AssetStores::with_fonts".to_owned(),
                    ));
                };
                let mut faces = Vec::new();
                for descriptor in &descriptors {
                    match fonts.add(bytes.clone(), descriptor) {
                        Ok(added) => faces.extend(added),
                        Err(error) => {
                            for face in faces {
                                fonts.remove(face);
                            }
                            return Err(match error {
                                TextError::CompressedFont(_) => {
                                    AssetError::Unsupported(error.to_string())
                                }
                                _ => AssetError::invalid("font", error),
                            });
                        }
                    }
                }
                Ok(faces)
            });
            Ok(Asset::Font(Rc::new(FontAsset {
                family,
                faces: loaded.await?,
                url,
            })))
        })
    }

    fn unload(
        &self,
        asset: Asset,
        _: &Rc<ResolvedAsset>,
        ctx: &LoadContext,
    ) -> LocalFuture<Result<(), AssetError>> {
        let removed = ctx.commit(move |stores| {
            if let (Asset::Font(font), Some(fonts)) = (asset, stores.fonts.as_deref_mut()) {
                for face in &font.faces {
                    fonts.remove(*face);
                }
            }
            Ok(())
        });
        Box::pin(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    // Ported from src/assets/loader/parsers/__tests__/loadWebFont.test.ts

    #[test]
    fn should_get_font_family_name() {
        assert_eq!(font_family_name("AbCdEf.ttf"), "Abcdef");
        assert_eq!(font_family_name("ABC def-gHi_JkL.otf"), "Abc Def Ghi Jkl");
        assert_eq!(font_family_name("ABC123.woff"), "Abc123");
    }

    #[test]
    fn weights_and_style_come_from_the_data() {
        let read = |data: AssetData| {
            let list = descriptors("A", &data).into_iter();
            list.map(|one| (one.weight.unwrap(), one.style.unwrap()))
                .collect::<Vec<_>>()
        };
        assert_eq!(read(AssetData::new()), [(400, FontStyle::Normal)]);
        let data = AssetData::new()
            .with("weights", vec!["bold", "300", "chicken", "350"])
            .with("style", "italic");
        assert_eq!(
            read(data),
            [(700, FontStyle::Italic), (300, FontStyle::Italic)]
        );
    }
}
