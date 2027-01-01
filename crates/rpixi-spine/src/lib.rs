//! Optional Spine 4.3 integration.
//!
//! Using it requires a Spine Editor license, see the README.
//!
//! Everything is in rpixi's coordinates: y points down and angles grow clockwise.
//!
//! ```
//! # use rpixi_core::interface::TextureId;
//! # use rpixi_core::scene::Scene;
//! # fn run(scene: &mut Scene, atlas: &str, textures: Vec<TextureId>, skeleton: &[u8])
//! # -> Result<(), Box<dyn std::error::Error>> {
//! use rpixi_spine::{Spine, SpineAtlas, SpineData};
//!
//! let atlas = SpineAtlas::parse(atlas)?.with_textures(textures)?;
//! let data = SpineData::from_skel(skeleton, &atlas)?;
//! let mut spine = Spine::new(&data);
//! spine.play(0, "walk", true)?;
//! let node = scene.create_view(spine);
//!
//! // In every frame:
//! if let Some(spine) = scene.view_mut::<Spine>(node) {
//!     spine.update(1.0 / 60.0);
//! }
//! # Ok(())
//! # }
//! ```
//!
//! Skeletons with two-color tinting need [`register`] once for each renderer.

mod app;
mod assets;
mod bounds;
mod data;
mod error;
mod meshes;
mod movement;
mod slot_objects;
mod spine;
mod two_color;
mod view;

pub use app::{auto_update, install};
pub use assets::{SpineAtlasOptions, SpineImage, add_parsers};
pub use bounds::BoundsOptions;
pub use data::{AtlasPage, SpineAtlas, SpineData, SpineSkeleton};
pub use error::SpineError;
pub use meshes::SlotMesh;
pub use slot_objects::SlotObjectOptions;
pub use spine::{KeyedEvent, Spine, SpineEvent, SpineEventKind};
pub use two_color::{TwoColorMaterial, register};
