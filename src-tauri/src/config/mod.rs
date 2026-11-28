//! Configuration: data model (profiles, layers, bindings), presets and JSON
//! persistence.

pub mod action;
pub mod control;
pub mod model;
pub mod presets;
pub mod store;

pub use action::{Action, ObsRef, VmBus, VmRecorderCommand};
pub use control::ControlId;
pub use model::{AbletonSettings, AppConfig, AppKind, Gesture, Layer, Modifier, ObsSettings, Profile, Slot, UiSettings};
pub use presets::Preset;
pub use store::ConfigStore;
