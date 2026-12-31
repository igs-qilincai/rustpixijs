//! Finds the fonts of the system for text, as Chrome does.

use std::sync::{Arc, LazyLock};

use resvg::usvg::fontdb::{Database, FaceInfo, Family, ID, Query, Style};
use resvg::usvg::{Font, FontData, FontKey, FontResolver, FontdbResolver};
use svgtypes::FontFamily;

/// What Chrome in English uses for text that names no font.
pub const DEFAULT: &str = if cfg!(target_os = "macos") {
    "Times"
} else {
    "Times New Roman"
};

/// They are looked for when there is text for the first time.
pub static FONTS: Fonts = Fonts(LazyLock::new(System::load));

pub struct Fonts(LazyLock<System>);

struct System {
    fonts: Arc<Database>,
    resolver: FontdbResolver,
}

impl System {
    fn load() -> Self {
        let mut fonts = Database::new();
        fonts.load_system_fonts();
        // This font of macOS has a box for every character. resvg would take it for the whole text if
        // another one lacks a character.
        let boxes = fonts.faces().filter(|face| {
            let mut names = face.families.iter();
            names.any(|(name, _)| name.trim_start_matches('.') == "LastResort")
        });
        for id in boxes.map(|face| face.id).collect::<Vec<_>>() {
            fonts.remove_face(id);
        }
        if cfg!(target_os = "macos") {
            fonts.set_serif_family(DEFAULT);
            fonts.set_sans_serif_family("Helvetica");
            fonts.set_cursive_family("Apple Chancery");
            fonts.set_fantasy_family("Papyrus");
            fonts.set_monospace_family("Menlo");
        }
        let fonts = Arc::new(fonts);
        let shared = fonts.clone();
        Self {
            fonts,
            resolver: FontdbResolver::new(|| shared),
        }
    }

    /// Ignores upper and lower case. Names that no family has can be those of a single face.
    fn named(&self, name: &str, font: &Font) -> Option<ID> {
        let family = self.fonts.faces().find_map(|face| {
            let mut names = face.families.iter().map(|(name, _)| name);
            names.find(|family| family.eq_ignore_ascii_case(name))
        });
        if let Some(family) = family {
            return self.query(Family::Name(family), font);
        }
        let face = self
            .fonts
            .faces()
            .find(|face| face.post_script_name.eq_ignore_ascii_case(name))?;
        if has_style(face, font) {
            return Some(face.id);
        }
        self.query(Family::Name(&face.families.first()?.0), font)
    }

    fn query(&self, family: Family, font: &Font) -> Option<ID> {
        self.fonts.query(&Query {
            families: &[family],
            weight: resvg::usvg::fontdb::Weight(font.weight()),
            stretch: font.stretch().into(),
            style: font.style().into(),
        })
    }
}

/// Whether a face is bold and italic if it has to be.
fn has_style(face: &FaceInfo, font: &Font) -> bool {
    let is_upright = face.style == Style::Normal;
    (font.weight() < 600 || face.weight.0 >= 600)
        && (!is_upright || Style::from(font.style()) == Style::Normal)
}

impl FontResolver for Fonts {
    fn select_font(&self, font: &Font) -> Option<FontKey> {
        let system = &*self.0;
        let mut families = font.families().iter();
        let id = families
            .find_map(|family| match family {
                FontFamily::Serif => system.query(Family::Serif, font),
                FontFamily::SansSerif => system.query(Family::SansSerif, font),
                FontFamily::Cursive => system.query(Family::Cursive, font),
                FontFamily::Fantasy => system.query(Family::Fantasy, font),
                FontFamily::Monospace => system.query(Family::Monospace, font),
                FontFamily::Named(name) => system.named(name, font),
            })
            .or_else(|| system.query(Family::Serif, font))?;
        // The keys of `FontdbResolver` count the faces.
        let index = system.fonts.faces().position(|face| face.id == id)?;
        Some(FontKey(index as u64))
    }

    fn select_fallback(&self, c: char, font: &Font, used: &[FontKey]) -> Option<FontKey> {
        self.0.resolver.select_fallback(c, font, used)
    }

    fn load(&self, key: FontKey) -> Option<FontData> {
        self.0.resolver.load(key)
    }
}
