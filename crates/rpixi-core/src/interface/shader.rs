use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::rc::{Rc, Weak};

use super::{Buffer, ContentId, Revision, SamplerStyle, TextureFormat, TextureId};
use crate::math::Matrix;

macro_rules! uniform_values {
    ($($(#[$doc:meta])* $name:ident($type:ty)),* $(,)?) => {
        /// The value of a uniform. Matrices are given column by column. The renderer lays them out as WGSL
        /// demands.
        #[derive(Clone, Debug, PartialEq)]
        #[non_exhaustive]
        pub enum UniformValue {
            $($(#[$doc])* $name($type),)*
        }

        $(impl From<$type> for UniformValue {
            fn from(value: $type) -> Self {
                Self::$name(value)
            }
        })*
    };
}

uniform_values! {
    F32(f32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    I32(i32),
    IVec2([i32; 2]),
    IVec3([i32; 3]),
    IVec4([i32; 4]),
    U32(u32),
    UVec2([u32; 2]),
    UVec3([u32; 3]),
    UVec4([u32; 4]),
    Mat2x2([[f32; 2]; 2]),
    Mat2x3([[f32; 3]; 2]),
    Mat2x4([[f32; 4]; 2]),
    Mat3x2([[f32; 2]; 3]),
    Mat3x3([[f32; 3]; 3]),
    Mat3x4([[f32; 4]; 3]),
    Mat4x2([[f32; 2]; 4]),
    Mat4x3([[f32; 3]; 4]),
    Mat4x4([[f32; 4]; 4]),
    F32Array(Vec<f32>),
    Vec2Array(Vec<[f32; 2]>),
    Vec3Array(Vec<[f32; 3]>),
    Vec4Array(Vec<[f32; 4]>),
    I32Array(Vec<i32>),
    U32Array(Vec<u32>),
    Mat3x3Array(Vec<[[f32; 3]; 3]>),
    Mat4x4Array(Vec<[[f32; 4]; 4]>),
}

impl From<Matrix> for UniformValue {
    fn from(matrix: Matrix) -> Self {
        Self::Mat3x3([
            [matrix.a, matrix.b, 0.0],
            [matrix.c, matrix.d, 0.0],
            [matrix.tx, matrix.ty, 1.0],
        ])
    }
}

impl UniformValue {
    /// Same type, and the same length if it is an array.
    fn same_layout(&self, other: &Self) -> bool {
        let length = |value: &Self| match value {
            Self::F32Array(array) => array.len(),
            Self::Vec2Array(array) => array.len(),
            Self::Vec3Array(array) => array.len(),
            Self::Vec4Array(array) => array.len(),
            Self::I32Array(array) => array.len(),
            Self::U32Array(array) => array.len(),
            Self::Mat3x3Array(array) => array.len(),
            Self::Mat4x4Array(array) => array.len(),
            _ => 0,
        };
        std::mem::discriminant(self) == std::mem::discriminant(other)
            && length(self) == length(other)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum UniformError {
    #[error("there is no uniform `{0}`")]
    Unknown(String),
    #[error("uniform `{0}` has another type or length")]
    Type(String),
    #[error("the uniforms are being read")]
    InUse,
}

#[derive(Debug)]
struct Uniforms {
    values: Vec<(String, UniformValue)>,
    revision: Revision,
}

#[derive(Debug)]
struct Inner {
    id: ContentId,
    uniforms: RefCell<Uniforms>,
}

/// Uniforms that are uploaded together. They have to be in the order of the struct in the shader. Clones share
/// them.
#[derive(Clone, Debug)]
pub struct UniformGroup(Rc<Inner>);

/// Tells whether a [`UniformGroup`] still exists, without keeping it.
#[derive(Clone, Debug)]
pub struct WeakUniformGroup(Weak<Inner>);

impl WeakUniformGroup {
    pub fn is_alive(&self) -> bool {
        self.0.strong_count() > 0
    }
}

impl UniformGroup {
    pub fn new<N: Into<String>>(uniforms: impl IntoIterator<Item = (N, UniformValue)>) -> Self {
        let values = uniforms
            .into_iter()
            .map(|(name, value)| (name.into(), value));
        Self(Rc::new(Inner {
            id: ContentId::next(),
            uniforms: RefCell::new(Uniforms {
                values: values.collect(),
                revision: Revision::next(),
            }),
        }))
    }

    pub fn id(&self) -> ContentId {
        self.0.id
    }

    pub fn downgrade(&self) -> WeakUniformGroup {
        WeakUniformGroup(Rc::downgrade(&self.0))
    }

    pub fn get(&self, name: &str) -> Option<UniformValue> {
        let uniforms = self.0.uniforms.borrow();
        let (_, value) = uniforms.values.iter().find(|(other, _)| other == name)?;
        Some(value.clone())
    }

    /// Changes a uniform, but neither its type nor its length.
    pub fn set(&self, name: &str, value: impl Into<UniformValue>) -> Result<(), UniformError> {
        let value = value.into();
        let uniforms = self.0.uniforms.try_borrow_mut();
        let mut uniforms = uniforms.map_err(|_| UniformError::InUse)?;
        let current = uniforms.values.iter_mut().find(|(other, _)| other == name);
        let Some((_, current)) = current else {
            return Err(UniformError::Unknown(name.to_owned()));
        };
        if !current.same_layout(&value) {
            return Err(UniformError::Type(name.to_owned()));
        }
        if *current != value {
            *current = value;
            uniforms.revision = Revision::next();
        }
        Ok(())
    }

    /// Changes with every uniform. Renderers compare it when they draw, so views need not notice.
    pub fn revision(&self) -> Revision {
        self.0.uniforms.borrow().revision
    }

    /// Lends the uniforms in order.
    pub fn read<R>(&self, read: impl FnOnce(&[(String, UniformValue)]) -> R) -> R {
        read(&self.0.uniforms.borrow().values)
    }
}

/// Shader-visible shape, independent of the number of layers covered by a view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureViewDimension {
    D2,
    D2Array,
    Cube,
    D3,
}

/// Which part of a depth-stencil texture to sample.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextureAspect {
    #[default]
    All,
    DepthOnly,
    StencilOnly,
}

/// A view into a texture, for use with [`ShaderResource::TextureView`]. Defaults to the whole
/// texture with its original shape and format. A view follows the source when it is recreated.
/// WebGL2 can sample only one mip range of each texture per draw, and cannot sample stencil.
///
/// For WebGL2 depth, use [`TextureAspect::DepthOnly`], a `texture_2d<f32>` named
/// e.g. `image`, and its automatically bound `imageSampler: sampler`. Read the
/// red channel with `textureSampleLevel(image, imageSampler, uv, 0.).r` at a
/// pixel center. Use the image directly in the sampling call. WebGL2 cannot
/// reliably read these depth values with `textureLoad`. On Metal and WebGPU
/// use `textureLoad` with `texture_depth_2d`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextureViewDescriptor {
    /// Use a compatible linear or sRGB variant on devices supporting alternate view formats.
    pub format: Option<TextureFormat>,
    /// A cube face or an array layer can be viewed as 2D on devices allowing a change of shape.
    /// WebGL2 binds all layers using the original dimension.
    pub dimension: Option<TextureViewDimension>,
    pub aspect: TextureAspect,
    pub base_mip_level: u32,
    /// `None` includes every remaining level.
    pub mip_level_count: Option<u32>,
    /// Array layer or cube face. A 3D view always covers the full depth.
    pub base_array_layer: u32,
    /// Defaults to one for a 2D or 3D view, six for a cube and the remaining layers for an array.
    pub array_layer_count: Option<u32>,
}

/// Something a shader reads.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum ShaderResource {
    Uniforms(UniformGroup),
    /// Uniforms in a layout that the application computed.
    Buffer(Buffer),
    /// A part of such a buffer. Several resources can show parts of the same one.
    BufferRange {
        buffer: Buffer,
        /// In bytes. A multiple of 256 is possible with every GPU, and many allow less.
        offset: usize,
        /// In bytes. `None` for everything after `offset`.
        size: Option<usize>,
    },
    /// The renderer also binds the sampler of the texture, under the name with `Sampler` appended.
    Texture(TextureId),
    /// Like [`Self::Texture`], sampling only the specified view. The view borrows its source.
    TextureView {
        id: TextureId,
        view: TextureViewDescriptor,
    },
    /// A sampler for a texture that needs another one than its own.
    Sampler(SamplerStyle),
}

/// WGSL source. It has to stay within the limits of WebGL2: 16 textures, each with one sampler, and neither
/// storage buffers nor compute. Clones share the compiled program.
#[derive(Clone, Debug)]
pub struct ShaderSource(Rc<SourceInner>);

#[derive(Debug)]
struct SourceInner {
    id: ContentId,
    label: String,
    wgsl: String,
    vertex_entry: String,
    fragment_entry: String,
}

impl ShaderSource {
    /// Uses the entry points `vs_main` and `fs_main`.
    pub fn new(label: impl Into<String>, wgsl: impl Into<String>) -> Self {
        Self::with_entry_points(label, wgsl, "vs_main", "fs_main")
    }

    pub fn with_entry_points(
        label: impl Into<String>,
        wgsl: impl Into<String>,
        vertex: impl Into<String>,
        fragment: impl Into<String>,
    ) -> Self {
        Self(Rc::new(SourceInner {
            id: ContentId::next(),
            label: label.into(),
            wgsl: wgsl.into(),
            vertex_entry: vertex.into(),
            fragment_entry: fragment.into(),
        }))
    }

    pub fn id(&self) -> ContentId {
        self.0.id
    }

    pub fn label(&self) -> &str {
        &self.0.label
    }

    pub fn wgsl(&self) -> &str {
        &self.0.wgsl
    }

    pub fn vertex_entry(&self) -> &str {
        &self.0.vertex_entry
    }

    pub fn fragment_entry(&self) -> &str {
        &self.0.fragment_entry
    }
}

/// Values for the `override` constants of a shader, by name. Every set of values makes a pipeline of its own, so what
/// changes often belongs into uniforms.
#[derive(Clone, Debug, Default)]
pub struct ShaderOverrides(Option<Rc<[(String, f64)]>>);

impl ShaderOverrides {
    /// Leaves all constants as they are.
    pub const NONE: Self = Self(None);

    /// If a name is there twice, the first value counts. Booleans are 0 or 1.
    pub fn new<N: Into<String>>(values: impl IntoIterator<Item = (N, f64)>) -> Self {
        let values = values.into_iter().map(|(name, value)| (name.into(), value));
        let mut values: Vec<_> = values.collect();
        values.sort_by(|(a, _), (b, _)| a.cmp(b));
        values.dedup_by(|(a, _), (b, _)| a == b);
        Self((!values.is_empty()).then(|| values.into()))
    }

    /// Sorted by name.
    pub fn values(&self) -> &[(String, f64)] {
        self.0.as_deref().unwrap_or_default()
    }

    fn bits(&self) -> impl Iterator<Item = (&str, u64)> {
        let values = self.values().iter();
        values.map(|(name, value)| (name.as_str(), value.to_bits()))
    }
}

/// Compares the bits of the values, so that this can be a part of keys.
impl PartialEq for ShaderOverrides {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b) || self.bits().eq(other.bits()),
            (None, None) => true,
            _ => false,
        }
    }
}

impl Eq for ShaderOverrides {}

impl Hash for ShaderOverrides {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for value in self.bits() {
            value.hash(state);
        }
    }
}

/// A shader with what it reads, matched by the names in the WGSL source.
#[derive(Clone, Debug)]
pub struct Shader {
    pub source: ShaderSource,
    pub resources: Vec<(String, ShaderResource)>,
    pub overrides: ShaderOverrides,
}

impl Shader {
    pub const fn new(source: ShaderSource) -> Self {
        Self {
            source,
            resources: Vec::new(),
            overrides: ShaderOverrides::NONE,
        }
    }

    #[must_use]
    pub fn with(mut self, name: impl Into<String>, resource: ShaderResource) -> Self {
        self.set(name, resource);
        self
    }

    #[must_use]
    pub fn with_overrides(mut self, overrides: ShaderOverrides) -> Self {
        self.overrides = overrides;
        self
    }

    /// Adds or replaces a resource.
    pub fn set(&mut self, name: impl Into<String>, resource: ShaderResource) {
        let name = name.into();
        match self.resources.iter_mut().find(|(other, _)| *other == name) {
            Some((_, current)) => *current = resource,
            None => self.resources.push((name, resource)),
        }
    }

    pub fn get(&self, name: &str) -> Option<&ShaderResource> {
        let (_, resource) = self.resources.iter().find(|(other, _)| other == name)?;
        Some(resource)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn overrides_are_the_same_in_any_order() {
        let overrides = ShaderOverrides::new([("b", 1.0), ("a", 2.0), ("b", 3.0)]);
        assert_eq!(overrides, ShaderOverrides::new([("a", 2.0), ("b", 1.0)]));
        assert_eq!(overrides.values().len(), 2);
        assert_ne!(overrides, ShaderOverrides::new([("a", 2.0)]));
        assert_eq!(ShaderOverrides::new([("a", 0.0); 0]), ShaderOverrides::NONE);
        let nan = ShaderOverrides::new([("a", f64::NAN)]);
        assert_eq!(nan, ShaderOverrides::new([("a", f64::NAN)]));
    }

    #[test]
    fn weak_uniforms_follow_the_last_owner_not_the_latest_revision() {
        let first = UniformGroup::new([("x", 1.0.into())]);
        let weak = first.downgrade();
        let last = first.clone();
        drop(first);
        last.set("x", 0.5).unwrap();
        assert!(weak.is_alive());
        let replacement = UniformGroup::new([("x", 0.5.into())]);
        assert_ne!(last.id(), replacement.id());
        drop(last);
        assert!(!weak.is_alive());
        assert!(replacement.downgrade().is_alive());
    }

    #[test]
    fn uniforms_keep_their_type_and_count_changes() {
        let group = UniformGroup::new([
            ("uAlpha", UniformValue::from(1.0)),
            ("uWeights", vec![0.5, 0.5].into()),
        ]);
        let first = group.revision();
        group.set("uAlpha", 1.0).unwrap();
        assert_eq!(group.revision(), first);
        group.clone().set("uAlpha", 0.5).unwrap();
        assert!(group.revision() > first);
        assert_eq!(group.get("uAlpha"), Some(UniformValue::F32(0.5)));

        assert_eq!(
            group.set("uBeta", 1.0),
            Err(UniformError::Unknown("uBeta".into()))
        );
        assert_eq!(
            group.set("uAlpha", [1.0, 2.0]),
            Err(UniformError::Type("uAlpha".into()))
        );
        group.read(|_| assert_eq!(group.set("uAlpha", 1.0), Err(UniformError::InUse)));
        assert_eq!(
            group.set("uWeights", vec![1.0]),
            Err(UniformError::Type("uWeights".into()))
        );
    }
}
