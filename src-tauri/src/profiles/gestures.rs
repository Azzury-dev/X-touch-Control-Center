//! Button gestures: single press, long press, double press, and the press-and-hold
//! that confirms a critical action (stream, recording).
//!
//! A button with only a single-press action (the common case) fires it on the press
//! itself, with no latency at all. Otherwise the decision waits for the release
//! (single press), the long-press threshold, or the end of the double-press window.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::config::Action;

/// How long a long press lasts.
pub const LONG_PRESS: Duration = Duration::from_millis(600);
/// Maximum delay between the release and the second press of a double press.
pub const DOUBLE_WINDOW: Duration = Duration::from_millis(300);
/// Press-and-hold that confirms a critical action.
pub const PROTECT_HOLD: Duration = Duration::from_millis(1000);

/// A button's actions, frozen at press time (modifier included).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choices {
    pub press: Option<Action>,
    pub long: Option<Action>,
    pub double: Option<Action>,
}

impl Choices {
    fn is_empty(&self) -> bool {
        self.press.is_none() && self.long.is_none() && self.double.is_none()
    }
}

#[derive(Debug)]
struct Pending {
    choices: Choices,
    down_at: Instant,
    held: bool,
    /// Released, waiting for a possible second press.
    released_at: Option<Instant>,
    /// An action already fired during the press (long, or a confirmed critical one).
    fired: bool,
    /// The single press is critical: it has to be held for [`PROTECT_HOLD`].
    protect_press: bool,
    /// Protection is on (an app setting).
    protect: bool,
}

#[derive(Debug, Default)]
pub struct Gestures {
    pending: BTreeMap<u8, Pending>,
}

impl Gestures {
    /// Button pressed; returns the action to run right away, if any.
    pub fn press(&mut self, note: u8, choices: Choices, protect: bool, now: Instant) -> Option<Action> {
        // Second press of a double press (a deliberate gesture: no extra confirmation).
        if self.pending.get(&note).is_some_and(|p| p.released_at.is_some() && p.choices.double.is_some()) {
            return self.pending.remove(&note).and_then(|p| p.choices.double);
        }
        let protect_press = protect && choices.press.as_ref().is_some_and(Action::is_critical);
        if choices.long.is_none() && choices.double.is_none() && !protect_press {
            self.pending.remove(&note);
            return choices.press;
        }
        if choices.is_empty() {
            return None;
        }
        self.pending.insert(
            note,
            Pending { choices, down_at: now, held: true, released_at: None, fired: false, protect_press, protect },
        );
        None
    }

    /// Button released; returns the action to run right away, if any.
    pub fn release(&mut self, note: u8, now: Instant) -> Option<Action> {
        let pending = self.pending.get_mut(&note).filter(|p| p.held)?;
        pending.held = false;
        if !pending.fired && pending.choices.double.is_some() {
            pending.released_at = Some(now);
            return None;
        }
        let pending = self.pending.remove(&note)?;
        // Released before the confirmation completed: cancelled.
        if pending.fired || pending.protect_press {
            None
        } else {
            pending.choices.press
        }
    }

    /// Actions whose deadline has passed (long press reached, confirmation done, end
    /// of the double-press window), each with its button's note.
    pub fn poll(&mut self, now: Instant) -> Vec<(u8, Action)> {
        let mut due = Vec::new();
        self.pending.retain(|&note, p| {
            if p.held {
                if !p.fired {
                    let held_for = now.duration_since(p.down_at);
                    if let Some(long) = &p.choices.long {
                        let needed = if p.protect && long.is_critical() { PROTECT_HOLD } else { LONG_PRESS };
                        if held_for >= needed {
                            due.push((note, long.clone()));
                            p.fired = true;
                        }
                    } else if p.protect_press && held_for >= PROTECT_HOLD {
                        due.extend(p.choices.press.clone().map(|a| (note, a)));
                        p.fired = true;
                    }
                }
                return true;
            }
            match p.released_at {
                Some(at) if now.duration_since(at) >= DOUBLE_WINDOW => {
                    if !p.protect_press {
                        due.extend(p.choices.press.clone().map(|a| (note, a)));
                    }
                    false
                }
                _ => true,
            }
        });
        due
    }

    /// Button being held to confirm a critical action (its LED blinks).
    pub fn confirming(&self, note: u8) -> bool {
        self.pending.get(&note).is_some_and(|p| p.held && !p.fired && p.protect_press && p.choices.long.is_none())
    }

    pub fn any_confirming(&self) -> bool {
        self.pending.keys().any(|note| self.confirming(*note))
    }

    /// No gesture is waiting on a deadline, so the runtime need not call
    /// [`Gestures::poll`].
    pub fn is_idle(&self) -> bool {
        self.pending.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: u8 = 0x10;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn simple(action: Action) -> Choices {
        Choices { press: Some(action), ..Default::default() }
    }

    #[test]
    fn simple_press_fires_immediately() {
        let mut g = Gestures::default();
        let t = Instant::now();
        assert_eq!(g.press(N, simple(Action::LayerNext), true, t), Some(Action::LayerNext));
        assert_eq!(g.release(N, t), None);
        assert!(g.is_idle());
    }

    #[test]
    fn long_press_or_short_press() {
        let choices = Choices { press: Some(Action::LayerNext), long: Some(Action::LayerPrev), double: None };
        let t = Instant::now();

        let mut g = Gestures::default();
        assert_eq!(g.press(N, choices.clone(), true, t), None);
        assert_eq!(g.release(N, t + ms(200)), Some(Action::LayerNext), "short press");

        assert_eq!(g.press(N, choices, true, t), None);
        assert!(g.poll(t + ms(500)).is_empty());
        assert_eq!(g.poll(t + LONG_PRESS), vec![(N, Action::LayerPrev)], "long press, while still held");
        assert_eq!(g.release(N, t + ms(900)), None, "nothing more on release");
        assert!(g.is_idle());
    }

    #[test]
    fn double_press_or_single_after_window() {
        let choices = Choices { press: Some(Action::LayerNext), long: None, double: Some(Action::LayerPrev) };
        let t = Instant::now();

        let mut g = Gestures::default();
        g.press(N, choices.clone(), true, t);
        g.release(N, t + ms(80));
        assert_eq!(g.press(N, choices.clone(), true, t + ms(200)), Some(Action::LayerPrev), "double press");
        assert_eq!(g.release(N, t + ms(260)), None);
        assert!(g.is_idle());

        g.press(N, choices, true, t);
        g.release(N, t + ms(80));
        assert!(g.poll(t + ms(200)).is_empty(), "waits for a possible second press");
        assert_eq!(g.poll(t + ms(80) + DOUBLE_WINDOW), vec![(N, Action::LayerNext)]);
        assert!(g.is_idle());
    }

    #[test]
    fn critical_press_needs_a_hold() {
        let t = Instant::now();
        let mut g = Gestures::default();
        assert_eq!(g.press(N, simple(Action::ObsToggleStream), true, t), None);
        assert!(g.confirming(N));
        assert_eq!(g.release(N, t + ms(400)), None, "released too early: cancelled");
        assert!(g.poll(t + ms(2000)).is_empty());

        g.press(N, simple(Action::ObsToggleStream), true, t);
        assert!(g.poll(t + ms(900)).is_empty());
        assert_eq!(g.poll(t + PROTECT_HOLD), vec![(N, Action::ObsToggleStream)]);
        assert!(!g.confirming(N));
        assert_eq!(g.release(N, t + ms(1200)), None);

        // Protection off: fires immediately.
        assert_eq!(g.press(N, simple(Action::ObsToggleStream), false, t), Some(Action::ObsToggleStream));
    }

    #[test]
    fn critical_long_press_waits_for_the_protection_delay() {
        let choices = Choices { press: None, long: Some(Action::ObsToggleRecord), double: None };
        let t = Instant::now();
        let mut g = Gestures::default();
        g.press(N, choices, true, t);
        assert!(g.poll(t + LONG_PRESS).is_empty());
        assert_eq!(g.poll(t + PROTECT_HOLD), vec![(N, Action::ObsToggleRecord)]);
    }
}
