//! Marquee core data model.
//!
//! Everything a show needs is described here as plain serde types so the
//! project folder (`layout.json`, `devices.json`, `sequences/*.mqseq`) stays
//! human-readable and git-friendly.

pub mod catalog;
pub mod color;
pub mod device;
pub mod layout;
pub mod schedule;
pub mod sequence;
pub mod theme;
pub mod tier;
pub mod timing;

pub use catalog::{Catalog, DeviceRequest, Placement};
pub use color::{Hsv, Rgb};
pub use device::{Capability, Device, DeviceId};
pub use layout::{Fixture, FixtureType, Group, Layout, Point3};
pub use schedule::{Playlist, PlaylistItem, Schedule, Trigger, TriggerSource};
pub use sequence::{
    CurvePoint, EffectInstance, Layer, Palette, Sequence, TimingMark, TimingTrack, ValueCurve,
};
pub use theme::{SceneRef, ThemeCollection, ThemeLibrary};
pub use tier::Tier;
pub use timing::{NativeTransition, TimingProfile};

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("invalid {what}: {why}")]
    Invalid { what: &'static str, why: String },
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, ModelError>;
