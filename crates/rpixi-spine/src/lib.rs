//! Optional Spine 4.3 integration.
//!
//! This crate poses skeletons and hands out their geometry slot by slot. It draws nothing itself. Using it requires a
//! Spine Editor license, see the README.
//!
//! Everything is in rpixi's coordinates: y points down and angles grow clockwise.
//!
//! ```
//! # fn run(atlas: &str, skeleton: &[u8]) -> Result<(), rpixi_spine::SpineError> {
//! use rpixi_spine::{Spine, SpineAtlas, SpineData};
//!
//! let atlas = SpineAtlas::parse(atlas)?;
//! let data = SpineData::from_skel(skeleton, &atlas)?;
//! let mut spine = Spine::new(&data);
//! spine.play(0, "walk", true)?;
//! spine.update(1.0 / 60.0);
//! spine.for_each_slot(|mesh| println!("slot {} has {} vertices", mesh.slot, mesh.positions.len()));
//! # Ok(())
//! # }
//! ```

mod data;
mod error;
mod spine;

pub use data::{AtlasPage, SpineAtlas, SpineData, TextureFilter, TextureWrap};
pub use error::SpineError;
pub use spine::{BlendMode, KeyedEvent, SlotMesh, Spine, SpineEvent, SpineEventKind};
