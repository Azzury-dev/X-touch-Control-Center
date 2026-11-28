//! Mackie Control (MC) protocol as spoken by the Behringer X-Touch.
//!
//! Everything runs on MIDI channel 1, except faders (Pitch Bend, channels 1 to 9).
//!
//! - [`ids`]      : note / CC numbers and button ids
//! - [`decode`]   : messages received from the X-Touch -> [`MackieEvent`]
//! - [`encode`]   : feedback to the X-Touch (motors, LEDs, LCDs, meters, rings)
//! - [`describe`] : human-readable descriptions for the MIDI log
//!
//! Index convention: every index is **0-based** in the code (channel 0 is channel 1
//! on the surface, fader 8 is the master). The UI adds 1.

pub mod decode;
pub mod describe;
pub mod encode;
pub mod ids;

pub use decode::{decode, MackieEvent};
pub use encode::{LcdColor, LcdLine, LedState, RingMode};
pub use ids::Button;
