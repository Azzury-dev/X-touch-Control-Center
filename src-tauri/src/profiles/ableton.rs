//! Ableton profile: a full Mackie relay between the X-Touch and Live. Only the
//! global shortcuts (the F keys that switch profiles, ...) are intercepted; the
//! modifier keys stay with Live.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use super::actions::{self, Apps, Led};
use super::gestures::{Choices, Gestures};
use super::{centered, Ctx, Outcome, ProfileRuntime};
use crate::config::{Action, AppKind, ControlId, Profile};
use crate::mackie::{LcdLine, LedState, MackieEvent};

const BANNER_DURATION: Duration = Duration::from_millis(1100);

pub struct AbletonRuntime {
    profile: Profile,
    globals: BTreeMap<ControlId, Action>,
    /// Confirmation of critical global shortcuts.
    gestures: Gestures,
    /// Global shortcuts currently pressed (LEDs of stateless actions).
    pressed: BTreeSet<u8>,
    banner: Option<Instant>,
    /// The surface has to be re-synced onto Live's mirror (on activation, on
    /// reconnection, when a message clears). After that it receives the same stream as
    /// the mirror, so copying on every refresh could overwrite a newer state.
    needs_copy: bool,
    /// Port state at the last refresh (a change forces a full copy).
    last_connected: Option<bool>,
}

impl AbletonRuntime {
    pub fn new(profile: Profile, globals: BTreeMap<ControlId, Action>) -> Self {
        AbletonRuntime {
            profile,
            globals,
            gestures: Gestures::default(),
            pressed: BTreeSet::new(),
            banner: None,
            needs_copy: true,
            last_connected: None,
        }
    }

    /// A global shortcut fired (this profile has no layers).
    fn run_action(&mut self, ctx: &mut Ctx, action: &Action, origin: Option<u8>) -> Outcome {
        match action {
            Action::Macro { steps, .. } => {
                ctx.macros.start(steps, ctx.now, origin);
                self.run_macros(ctx)
            }
            Action::LayerNext | Action::LayerPrev => Outcome::None,
            _ => actions::execute(ctx, action),
        }
    }

    fn run_macros(&mut self, ctx: &mut Ctx) -> Outcome {
        while let Some(step) = ctx.macros.next_due(ctx.now) {
            let outcome = self.run_action(ctx, &step, None);
            if outcome != Outcome::None {
                return outcome;
            }
        }
        Outcome::None
    }

    /// LEDs of the global shortcuts (e.g. the active profile's F key).
    fn global_leds(&self, ctx: &mut Ctx) {
        let apps = Apps::of(ctx.vm, ctx.obs, ctx.win, ctx.desktop);
        for (control, action) in &self.globals {
            if let ControlId::Button(note) = control {
                let state = if self.gestures.confirming(*note) {
                    LedState::Blink
                } else {
                    LedState::from(match actions::led_of(action, apps, &self.profile.id) {
                        Led::State(on) => on,
                        Led::Momentary => self.pressed.contains(note) || ctx.macros.running_from(*note),
                        Led::Runtime => false,
                    })
                };
                ctx.surface.set_led(*note, state);
            }
        }
    }
}

impl ProfileRuntime for AbletonRuntime {
    fn profile_id(&self) -> &str {
        &self.profile.id
    }

    fn app(&self) -> AppKind {
        AppKind::Ableton
    }

    fn update(&mut self, profile: Profile, globals: BTreeMap<ControlId, Action>) {
        self.profile = profile;
        self.globals = globals;
    }

    fn announce(&mut self) {
        self.banner = Some(Instant::now() + BANNER_DURATION);
        self.needs_copy = true;
    }

    fn is_relay(&self) -> bool {
        true
    }

    fn intercepts(&self, control: ControlId) -> bool {
        self.globals.contains_key(&control)
    }

    fn on_control_event(&mut self, ctx: &mut Ctx, event: &MackieEvent, raw: &[u8]) -> Outcome {
        let global = ControlId::from_event(event).and_then(|c| Some((c, self.globals.get(&c)?.clone())));
        let Some((control, action)) = global else {
            ctx.ableton.send(raw);
            return Outcome::None;
        };
        // A global shortcut is never relayed to Live.
        let fired = match (event, control) {
            (MackieEvent::Button { pressed: true, .. }, ControlId::Button(note)) => {
                self.pressed.insert(note);
                let choices = Choices { press: Some(action), ..Default::default() };
                self.gestures.press(note, choices, ctx.protect_critical, ctx.now).map(|a| (note, a))
            }
            (MackieEvent::Button { pressed: false, .. }, ControlId::Button(note)) => {
                self.pressed.remove(&note);
                self.gestures.release(note, ctx.now).map(|a| (note, a))
            }
            _ => None,
        };
        let outcome = fired.map_or(Outcome::None, |(note, action)| self.run_action(ctx, &action, Some(note)));
        self.global_leds(ctx);
        outcome
    }

    fn sync_surface(&mut self, ctx: &mut Ctx) {
        let banner = self.banner.is_some_and(|until| ctx.now < until);
        let live = ctx.ableton.status();
        let message = if banner {
            Some((self.profile.name.as_str(), "Mackie relay to Live"))
        } else if !live.configured {
            Some(("Ableton Live", "set the ports in the app"))
        } else if !live.connected {
            Some(("Ableton Live", "waiting for loopMIDI ports"))
        } else {
            None
        };

        if self.last_connected != Some(live.connected) {
            self.last_connected = Some(live.connected);
            self.needs_copy = true;
        }
        if self.needs_copy || message.is_some() {
            let globals = &self.globals;
            let skip_led = |note| globals.contains_key(&ControlId::Button(note));
            ctx.surface.copy_from(&ctx.ableton.shadow, skip_led, message.is_none());
            // The full copy (LCDs included) is done: the surface now follows Live's stream.
            if message.is_none() {
                self.needs_copy = false;
            }
        }
        self.global_leds(ctx);
        if let Some((top, bottom)) = message {
            ctx.surface.set_lcd_line(LcdLine::Top, &centered(top));
            ctx.surface.set_lcd_line(LcdLine::Bottom, &centered(bottom));
        }
    }

    fn poll(&mut self, ctx: &mut Ctx) -> Outcome {
        if !self.gestures.is_idle() {
            for (note, action) in self.gestures.poll(ctx.now) {
                let outcome = self.run_action(ctx, &action, Some(note));
                if outcome != Outcome::None {
                    return outcome;
                }
            }
            self.global_leds(ctx);
        }
        if !ctx.macros.is_empty() {
            let outcome = self.run_macros(ctx);
            if outcome != Outcome::None {
                return outcome;
            }
            self.global_leds(ctx);
        }
        if self.banner.is_some_and(|until| ctx.now >= until) {
            self.banner = None;
            self.needs_copy = true;
            self.sync_surface(ctx);
        }
        Outcome::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppKind, Layer};
    use crate::integrations::ableton::AbletonLink;
    use crate::integrations::obs::Obs;
    use crate::integrations::voicemeeter::Voicemeeter;
    use crate::integrations::desktop::Desktop;
    use crate::integrations::winaudio::WinAudio;
    use crate::midi::device::{MidiOut, PortEvent};
    use crate::profiles::MacroQueue;
    use crate::surface::Surface;

    #[test]
    fn copies_live_state_once_then_follows_the_stream() {
        let profile = Profile { id: "live".into(), name: "Ableton".into(), app: AppKind::Ableton, layers: vec![Layer::new("R")] };
        let mut rt = AbletonRuntime::new(profile, BTreeMap::new());
        let mut surface = Surface::new(MidiOut::detached());
        let mut vm = Voicemeeter::offline(None);
        let mut obs = Obs::offline(None);
        let mut ableton = AbletonLink::connected_stub();
        let mut win = WinAudio::offline(Default::default());
        let mut desktop = Desktop::offline(false, &[]);
        let mut macros = MacroQueue::default();
        ableton.on_port_event(&PortEvent::Message(vec![0x90, 0x10, 0x7F]));

        let mut ctx = Ctx {
            surface: &mut surface,
            vm: &mut vm,
            obs: &mut obs,
            ableton: &mut ableton,
            win: &mut win,
            desktop: &mut desktop,
            macros: &mut macros,
            protect_critical: true,
            now: Instant::now(),
        };
        rt.sync_surface(&mut ctx);
        assert_eq!(ctx.surface.snapshot("live", 0).leds[0x10], 1, "Live's state is copied on activation");

        // The surface received a newer state than the mirror...
        ctx.surface.apply_host(&[0x80, 0x10, 0x00]);
        // ...and a later refresh (a Voicemeeter or OBS change) must not overwrite it.
        rt.sync_surface(&mut ctx);
        assert_eq!(ctx.surface.snapshot("live", 0).leds[0x10], 0);

        // Back on the profile: a full copy again.
        rt.announce();
        ctx.now += BANNER_DURATION * 2;
        rt.poll(&mut ctx);
        assert_eq!(ctx.surface.snapshot("live", 0).leds[0x10], 1);
    }

    #[test]
    fn note_off_from_live_turns_led_off() {
        let mut ableton = AbletonLink::connected_stub();
        ableton.on_port_event(&PortEvent::Message(vec![0x90, 0x10, 0x7F]));
        ableton.on_port_event(&PortEvent::Message(vec![0x80, 0x10, 0x40]));
        assert_eq!(ableton.shadow.snapshot("live", 0).leds[0x10], 0);
    }
}
