//! Profile execution: what a control triggers, and what the surface displays.

pub mod ableton;
pub mod actions;
pub mod bindings;
pub mod gestures;
pub mod scale;

use std::collections::BTreeMap;
use std::time::Instant;

use crate::config::{Action, AppKind, ControlId, Profile};
use crate::integrations::ableton::AbletonLink;
use crate::integrations::desktop::Desktop;
use crate::integrations::obs::Obs;
use crate::integrations::voicemeeter::Voicemeeter;
use crate::integrations::winaudio::WinAudio;
use crate::mackie::MackieEvent;
use crate::surface::Surface;

pub use actions::MacroQueue;

/// What a profile needs in order to act: the surface and the driven applications.
pub struct Ctx<'a> {
    pub surface: &'a mut Surface,
    pub vm: &'a mut Voicemeeter,
    pub obs: &'a mut Obs,
    pub ableton: &'a mut AbletonLink,
    pub win: &'a mut WinAudio,
    /// Media playback and running applications (LEDs of system actions).
    pub desktop: &'a mut Desktop,
    /// Macros in flight (shared across profiles).
    pub macros: &'a mut MacroQueue,
    /// Critical actions require a press-and-hold.
    pub protect_critical: bool,
    pub now: Instant,
}

/// Effect of an event that reaches beyond the profile itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    None,
    SwitchProfile(String),
}

/// Behavior of the active profile:
/// - [`bindings::BindingRuntime`]: every control maps to an action (Voicemeeter, OBS);
/// - [`ableton::AbletonRuntime`]: full Mackie relay to Live.
pub trait ProfileRuntime: Send {
    fn profile_id(&self) -> &str;
    fn app(&self) -> AppKind;
    /// Configuration changed (same profile).
    fn update(&mut self, profile: Profile, globals: BTreeMap<ControlId, Action>);
    /// Profile just activated: show its name on the LCDs for ~1 s.
    fn announce(&mut self);

    fn layer(&self) -> usize {
        0
    }
    /// `true` if the layer changed.
    fn set_layer(&mut self, _layer: usize) -> bool {
        false
    }

    /// Messages from a Mackie host (Live) are forwarded to the surface.
    fn is_relay(&self) -> bool {
        false
    }
    /// Control reserved for a global shortcut (the host does not drive its LED).
    fn intercepts(&self, _control: ControlId) -> bool {
        false
    }

    /// Event coming from the surface; `raw` is the original MIDI message.
    fn on_control_event(&mut self, ctx: &mut Ctx, event: &MackieEvent, raw: &[u8]) -> Outcome;
    /// Re-syncs the whole surface (motors, LEDs, LCDs) with the applications' state.
    fn sync_surface(&mut self, ctx: &mut Ctx);
    /// Called on every tick (~100 Hz): meters, temporary displays, pending gestures
    /// and macros.
    fn poll(&mut self, ctx: &mut Ctx) -> Outcome;
}

/// Runtime matching the profile's kind.
pub fn runtime_for(profile: Profile, globals: BTreeMap<ControlId, Action>, layer: usize) -> Box<dyn ProfileRuntime> {
    match profile.app {
        AppKind::Ableton => Box::new(ableton::AbletonRuntime::new(profile, globals)),
        _ => Box::new(bindings::BindingRuntime::new(profile, globals, layer)),
    }
}

/// Text centered across a whole LCD line (56 characters).
pub(crate) fn centered(text: &str) -> String {
    use crate::mackie::encode;
    String::from_utf8_lossy(&encode::fit_center(text, encode::LCD_LINE_LEN)).into_owned()
}
