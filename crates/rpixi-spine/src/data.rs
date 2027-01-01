use std::sync::Arc;

use rpixi_core::interface::{AlphaMode, SamplerStyle, ScaleMode, Texture, TextureId, WrapMode};
use spine2d::{Atlas, AtlasWrap, AttachmentData, Error, SkeletonData};

use crate::SpineError;

/// The `major.minor` version whose exports can be loaded.
const SPINE_VERSION: &str = "4.3";

/// A texture page the host has to load. [`SlotMesh::page`](crate::SlotMesh::page) indexes these.
#[derive(Clone, Debug, PartialEq)]
pub struct AtlasPage {
    /// Image path relative to the atlas file.
    pub path: String,
    pub width: u32,
    pub height: u32,
    /// Whether the image file already holds premultiplied colors.
    pub premultiplied_alpha: bool,
    /// Whether the texture needs mipmaps.
    pub mipmaps: bool,
    /// Filters and wrapping.
    pub style: SamplerStyle,
}

impl AtlasPage {
    /// For the texture that gets the pixels of the image file.
    pub const fn alpha_mode(&self) -> AlphaMode {
        if self.premultiplied_alpha {
            AlphaMode::Premultiplied
        } else {
            AlphaMode::PremultiplyOnUpload
        }
    }
}

const fn filter(linear: bool) -> ScaleMode {
    if linear {
        ScaleMode::Linear
    } else {
        ScaleMode::Nearest
    }
}

const fn wrap(wrap: AtlasWrap) -> WrapMode {
    match wrap {
        AtlasWrap::ClampToEdge => WrapMode::ClampToEdge,
        AtlasWrap::Repeat => WrapMode::Repeat,
        AtlasWrap::MirroredRepeat => WrapMode::MirrorRepeat,
    }
}

/// A parsed `.atlas` file.
#[derive(Clone, Debug)]
pub struct SpineAtlas {
    pub(crate) inner: Arc<Atlas>,
    pages: Vec<AtlasPage>,
    textures: Vec<TextureId>,
    /// Textures that go away with the asset.
    pub(crate) owned: Vec<Texture>,
}

impl SpineAtlas {
    pub fn parse(text: &str) -> Result<Self, SpineError> {
        let inner = Atlas::parse(text).map_err(|e| SpineError::InvalidAtlas(e.to_string()))?;
        let pages = inner
            .pages()
            .iter()
            .map(|page| AtlasPage {
                path: page.texture_path.clone(),
                width: page.width,
                height: page.height,
                premultiplied_alpha: page.pma,
                mipmaps: page.min_filter.uses_mipmaps(),
                style: SamplerStyle {
                    wrap: [wrap(page.wrap_u), wrap(page.wrap_v), WrapMode::ClampToEdge],
                    min_filter: filter(page.min_filter.is_texel_linear()),
                    mag_filter: filter(page.mag_filter.is_texel_linear()),
                    mipmap_filter: filter(page.min_filter.mipmap_is_linear()),
                    ..SamplerStyle::default()
                },
            })
            .collect();
        Ok(Self {
            inner: Arc::new(inner),
            pages,
            textures: Vec::new(),
            owned: Vec::new(),
        })
    }

    pub fn pages(&self) -> &[AtlasPage] {
        &self.pages
    }

    /// Says what skeletons draw that are loaded with this atlas from now on: one texture for each page, in the same order.
    /// Make them with [`AtlasPage::alpha_mode`] and [`AtlasPage::style`].
    pub fn with_textures(mut self, textures: Vec<TextureId>) -> Result<Self, SpineError> {
        if textures.len() != self.pages.len() {
            let (pages, count) = (self.pages.len(), textures.len());
            let message = format!("{count} textures for the {pages} pages of the atlas");
            return Err(SpineError::InvalidArgument(message));
        }
        self.textures = textures;
        Ok(self)
    }

    /// Empty until [`SpineAtlas::with_textures`] sets them.
    pub fn textures(&self) -> &[TextureId] {
        &self.textures
    }
}

/// A skeleton export that has not been connected with its atlas yet. Cheap to clone.
#[derive(Clone, Debug)]
pub struct SpineSkeleton(Arc<SkeletonData>);

impl SpineSkeleton {
    /// Loads a binary `.skel` export. `scale` applies to all lengths.
    pub fn from_skel(bytes: &[u8], scale: f32) -> Result<Self, SpineError> {
        let loaded = SkeletonData::from_skel_bytes_with_scale(bytes, scale);
        if let (Err(_), Some(found)) = (&loaded, legacy_version(bytes)) {
            return Err(unsupported(found));
        }
        Self::checked(loaded)
    }

    /// Loads a `.json` export. `scale` applies to all lengths.
    pub fn from_json(text: &str, scale: f32) -> Result<Self, SpineError> {
        Self::checked(SkeletonData::from_json_str_with_scale(text, scale))
    }

    fn checked(loaded: Result<Arc<SkeletonData>, Error>) -> Result<Self, SpineError> {
        let skeleton = loaded.map_err(|error| match error {
            Error::JsonSpineVersion { value } | Error::BinarySpineVersion { value } => {
                unsupported(&value)
            }
            error => SpineError::InvalidSkeleton(error.to_string()),
        })?;
        // The runtime only compares the prefix, which lets a version like 4.30 through.
        let version = skeleton.version().unwrap_or_default();
        if !version
            .strip_prefix(SPINE_VERSION)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '-']))
        {
            return Err(unsupported(version));
        }
        Ok(Self(skeleton))
    }
}

/// A skeleton with its images. Cheap to clone and shared by any number of [`Spine`](crate::Spine)s.
#[derive(Clone, Debug)]
pub struct SpineData {
    pub(crate) skeleton: Arc<SkeletonData>,
    pub(crate) atlas: SpineAtlas,
}

impl SpineData {
    /// Fails if the atlas does not have all images that the skeleton needs.
    pub fn new(skeleton: &SpineSkeleton, atlas: &SpineAtlas) -> Result<Self, SpineError> {
        let data = Self {
            skeleton: Arc::clone(&skeleton.0),
            atlas: atlas.clone(),
        };
        data.check_regions()?;
        Ok(data)
    }

    /// Loads a binary `.skel` export.
    pub fn from_skel(bytes: &[u8], atlas: &SpineAtlas) -> Result<Self, SpineError> {
        Self::new(&SpineSkeleton::from_skel(bytes, 1.0)?, atlas)
    }

    /// Loads a `.json` export.
    pub fn from_json(text: &str, atlas: &SpineAtlas) -> Result<Self, SpineError> {
        Self::new(&SpineSkeleton::from_json(text, 1.0)?, atlas)
    }

    /// The runtime would silently leave out attachments without a region.
    fn check_regions(&self) -> Result<(), SpineError> {
        let mut path = String::new();
        for entry in self
            .skeleton
            .skins()
            .iter()
            .flat_map(|skin| skin.attachments())
        {
            let attachment = entry.attachment();
            let (base, sequence) = match attachment {
                AttachmentData::Region(region) => (region.path(), region.sequence()),
                AttachmentData::Mesh(mesh) => (mesh.path(), mesh.sequence()),
                _ => continue,
            };
            for index in 0..sequence.count().max(1) {
                let region = sequence.resolve_path(base, index as i32, &mut path);
                if self.atlas.inner.find_region(region).is_none() {
                    return Err(SpineError::MissingRegion {
                        attachment: attachment.name().to_owned(),
                        region: region.to_owned(),
                    });
                }
            }
        }
        Ok(())
    }

    /// Animation names and durations in seconds.
    pub fn animations(&self) -> impl Iterator<Item = (&str, f32)> {
        self.skeleton
            .animations()
            .iter()
            .map(|animation| (animation.name(), animation.duration()))
    }

    pub fn skins(&self) -> impl Iterator<Item = &str> {
        self.skeleton.skins().iter().map(|skin| skin.name())
    }

    /// Bone names. Their positions are the bone indices used by [`Spine`](crate::Spine).
    pub fn bones(&self) -> impl Iterator<Item = &str> {
        self.skeleton.bones().iter().map(|bone| bone.name())
    }

    /// Slot names with the index of the bone each follows. Their positions are the slot indices.
    pub fn slots(&self) -> impl Iterator<Item = (&str, usize)> {
        self.skeleton
            .slots()
            .iter()
            .map(|slot| (slot.name(), slot.bone_index()))
    }

    /// The index of a slot.
    pub fn slot(&self, name: &str) -> Result<usize, SpineError> {
        let index = self.slots().position(|(slot, _)| slot == name);
        index.ok_or_else(|| SpineError::UnknownSlot(name.to_owned()))
    }

    /// The index of a bone.
    pub fn bone(&self, name: &str) -> Result<usize, SpineError> {
        let index = self.bones().position(|bone| bone == name);
        index.ok_or_else(|| SpineError::UnknownBone(name.to_owned()))
    }

    /// Whether any slot uses two-color tinting, which needs a second color per vertex.
    pub fn has_dark_tint(&self) -> bool {
        self.skeleton
            .slots()
            .iter()
            .any(|slot| slot.has_dark_color())
    }
}

fn unsupported(found: &str) -> SpineError {
    SpineError::UnsupportedVersion {
        found: found.to_owned(),
        expected: SPINE_VERSION,
    }
}

/// The version of a binary export from before Spine 4.0. Those start with the hash as a string instead of 8 bytes, so
/// the runtime looks for the version in the wrong place and reports something unrelated.
fn legacy_version(bytes: &[u8]) -> Option<&str> {
    fn string(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
        // Strings start with their length plus one, and 0 stands for none. These two are too short for a longer prefix.
        let (&size, rest) = bytes.split_first().filter(|(size, _)| **size < 0x80)?;
        rest.split_at_checked(usize::from(size).saturating_sub(1))
    }
    let (_, rest) = string(bytes)?;
    let (version, _) = string(rest)?;
    let is_old = matches!(version, [b'1'..=b'3', b'.', b'0'..=b'9', ..]);
    let version = std::str::from_utf8(version).ok()?;
    (is_old && version.bytes().all(|b| b.is_ascii_graphic())).then_some(version)
}
