//! Binding profile: every control triggers an action (Voicemeeter, OBS, Windows, a
//! macro, ...) and the surface shows the matching state (motors, LEDs, rings, LCDs,
//! meters).
//!
//! Rendering is declarative: [`BindingRuntime::sync_surface`] recomputes the whole
//! display from the applications' state, and [`Surface`] only sends what changed.
//! A feedback loop is impossible: a value received from the surface is applied to
//! the application, then displayed again like any other change (and the motor of a
//! touched fader stays put).
//!
//! Holding a modifier key (SHIFT, OPTION, CONTROL, ALT) overlays its slot of
//! bindings on the layer: controls with nothing bound there keep their usual action.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use super::actions::{self, Apps, Led, MacroQueue};
use super::gestures::{Choices, Gestures};
use super::{centered, scale, Ctx, Outcome, ProfileRuntime};
use crate::config::{Action, AppKind, ControlId, Gesture, Layer, Modifier, ObsRef, Profile, Slot};
use crate::integrations::obs::{self, Obs};
use crate::integrations::voicemeeter::{VmKind, Voicemeeter, PAN_MAX, PAN_MIN};
use crate::integrations::winaudio::display_name;
use crate::mackie::encode::{FADER_MAX, RING_POSITIONS};
use crate::mackie::{ids, LcdLine, LedState, MackieEvent, RingMode};
use crate::surface::Surface;

const METER_INTERVAL: Duration = Duration::from_millis(70);
/// How long a value stays on the timecode display after a move.
const OVERLAY_DURATION: Duration = Duration::from_millis(1500);
/// How long the profile's name stays on the LCDs after a switch.
const BANNER_DURATION: Duration = Duration::from_millis(1100);
/// Minimum time the LED of a stateless action stays lit (next track, ...).
const PRESS_FLASH: Duration = Duration::from_millis(180);
/// Size of one V-Pot step.
const VPOT_GAIN_STEP: f32 = 0.5;
const VPOT_PAN_STEP: f32 = 0.02;
const VPOT_FADER_STEP: f32 = 0.02;

static EMPTY_LAYER: Layer = Layer {
    name: String::new(),
    bindings: BTreeMap::new(),
    slots: BTreeMap::new(),
    lcd_labels: BTreeMap::new(),
    lcd_colors: BTreeMap::new(),
};

pub struct BindingRuntime {
    profile: Profile,
    /// Global shortcuts, taking priority over the layer's bindings.
    globals: BTreeMap<ControlId, Action>,
    layer: usize,
    /// Modifier keys currently held (in [`Modifier::ALL`] order).
    held: [bool; 4],
    gestures: Gestures,
    /// Buttons currently down, and when their LED flash ends (stateless actions).
    pressed: BTreeSet<u8>,
    flash_until: BTreeMap<u8, Instant>,
    /// Temporary text on the timecode (value of the last control moved).
    overlay: Option<(String, Instant)>,
    /// The profile's name, shown large on the LCDs right after a switch.
    banner: Option<Instant>,
    next_meters: Instant,
}

impl BindingRuntime {
    pub fn new(profile: Profile, globals: BTreeMap<ControlId, Action>, layer: usize) -> Self {
        let mut runtime = BindingRuntime {
            profile,
            globals,
            layer: 0,
            held: [false; 4],
            gestures: Gestures::default(),
            pressed: BTreeSet::new(),
            flash_until: BTreeMap::new(),
            overlay: None,
            banner: None,
            next_meters: Instant::now(),
        };
        runtime.set_layer(layer);
        runtime
    }

    fn current(&self) -> &Layer {
        self.profile.layers.get(self.layer).unwrap_or(&EMPTY_LAYER)
    }

    /// Active modifier (the first one held, in priority order).
    fn modifier(&self) -> Option<Modifier> {
        Modifier::ALL.into_iter().find(|m| self.held[*m as usize])
    }

    /// A control's action for a given modifier and gesture: the modifier's slot
    /// first, then the global shortcut (single press only), then the layer.
    fn lookup(&self, modifier: Option<Modifier>, gesture: Gesture, control: ControlId) -> Option<&Action> {
        let layer = self.current();
        let in_slot = |m: Option<Modifier>| layer.slot(Slot::new(m, gesture)).and_then(|b| b.get(&control));
        modifier
            .and_then(|m| in_slot(Some(m)))
            .or_else(|| self.globals.get(&control).filter(|_| gesture == Gesture::Press))
            .or_else(|| in_slot(None))
    }

    /// A control's action in the current state (held modifier included).
    fn binding(&self, control: ControlId) -> Option<&Action> {
        self.lookup(self.modifier(), Gesture::Press, control)
    }

    /// A button's actions for its three gestures.
    fn choices(&self, control: ControlId) -> Choices {
        let modifier = self.modifier();
        let get = |gesture| self.lookup(modifier, gesture, control).filter(|a| **a != Action::None).cloned();
        Choices { press: get(Gesture::Press), long: get(Gesture::Long), double: get(Gesture::Double) }
    }

    fn apply_absolute(&mut self, ctx: &mut Ctx, action: &Action, x: f32) {
        match action {
            Action::VmStripGain { strip } => ctx.vm.set_strip_gain(*strip, scale::fader_to_db(x)),
            Action::VmBusGain { bus } => ctx.vm.set_bus_gain(*bus, scale::fader_to_db(x)),
            Action::VmStripPan { strip } => ctx.vm.set_strip_pan(*strip, PAN_MIN + x * (PAN_MAX - PAN_MIN)),
            Action::ObsSourceVolume { source } => ctx.obs.set_volume(source, obs::fader_to_mul(x)),
            Action::WinAppVolume { app } => ctx.win.set_app_volume(app, x),
            Action::WinMasterVolume => ctx.win.set_master_volume(x),
            _ => return,
        }
        self.show_value(ctx, action);
    }

    fn apply_relative(&mut self, ctx: &mut Ctx, action: &Action, delta: i8) {
        let steps = f32::from(delta);
        match action {
            Action::VmStripGain { strip } => {
                if let Some(gain) = ctx.vm.state().and_then(|s| s.strip(*strip)).map(|s| s.gain) {
                    ctx.vm.set_strip_gain(*strip, gain + steps * VPOT_GAIN_STEP);
                }
            }
            Action::VmBusGain { bus } => {
                if let Some(gain) = ctx.vm.state().and_then(|s| s.bus(*bus)).map(|b| b.gain) {
                    ctx.vm.set_bus_gain(*bus, gain + steps * VPOT_GAIN_STEP);
                }
            }
            Action::VmStripPan { strip } => {
                if let Some(pan) = ctx.vm.state().and_then(|s| s.strip(*strip)).map(|s| s.pan) {
                    ctx.vm.set_strip_pan(*strip, pan + steps * VPOT_PAN_STEP);
                }
            }
            Action::ObsSourceVolume { source } => {
                if let Some(mul) = ctx.obs.state().and_then(|s| s.input(source)).map(|i| i.volume) {
                    let x = (obs::mul_to_fader(mul) + steps * VPOT_FADER_STEP).clamp(0.0, 1.0);
                    ctx.obs.set_volume(source, obs::fader_to_mul(x));
                }
            }
            Action::WinAppVolume { app } => {
                if let Some(volume) = ctx.win.state().app(app).map(|a| a.volume) {
                    ctx.win.set_app_volume(app, volume + steps * VPOT_FADER_STEP);
                }
            }
            Action::WinMasterVolume => {
                let volume = ctx.win.state().master_volume;
                ctx.win.set_master_volume(volume + steps * VPOT_FADER_STEP);
            }
            _ => return,
        }
        self.show_value(ctx, action);
    }

    /// Runs a one-shot action (a press, a gesture, a macro step). `origin` is the
    /// note of the button that triggers it (its LED stays lit during a macro).
    fn run_action(&mut self, ctx: &mut Ctx, action: &Action, origin: Option<u8>) -> Outcome {
        match action {
            Action::LayerNext => {
                if self.set_layer(self.layer + 1) {
                    ctx.surface.mark_changed();
                }
            }
            Action::LayerPrev => {
                if self.set_layer(self.layer.saturating_sub(1)) {
                    ctx.surface.mark_changed();
                }
            }
            Action::Macro { steps, .. } => {
                ctx.macros.start(steps, ctx.now, origin);
                return self.run_macros(ctx).0;
            }
            _ => {
                let outcome = actions::execute(ctx, action);
                // Reset to 0 dB: the new value is shown as it would be after a move.
                match action {
                    Action::VmStripGainReset { strip } => self.show_value(ctx, &Action::VmStripGain { strip: *strip }),
                    Action::VmBusGainReset { bus } => self.show_value(ctx, &Action::VmBusGain { bus: *bus }),
                    _ => {}
                }
                return outcome;
            }
        }
        Outcome::None
    }

    /// Macro steps that are due. Also reports whether anything ran.
    fn run_macros(&mut self, ctx: &mut Ctx) -> (Outcome, bool) {
        let mut ran = false;
        while let Some(step) = ctx.macros.next_due(ctx.now) {
            ran = true;
            let outcome = self.run_action(ctx, &step, None);
            if outcome != Outcome::None {
                // Profile switch: the rest of the macro runs under the new one.
                return (outcome, true);
            }
        }
        (Outcome::None, ran)
    }

    /// Shows the new value on the timecode (handy for the master, which has no LCD).
    fn show_value(&mut self, ctx: &Ctx, action: &Action) {
        let apps = Apps::of(ctx.vm, ctx.obs, ctx.win, ctx.desktop);
        let text = match action {
            Action::VmStripGain { strip } => apps.vm.and_then(|v| v.strip(*strip)).map(|s| format!("S{} {:.1}", strip + 1, s.gain)),
            Action::VmBusGain { bus } => apps.vm.and_then(|v| v.bus(*bus)).map(|b| format!("{} {:.1}", bus.name(), b.gain)),
            Action::VmStripPan { strip } => apps
                .vm
                .and_then(|v| v.strip(*strip))
                .map(|s| format!("S{} P{}", strip + 1, scale::format_pan(s.pan))),
            Action::ObsSourceVolume { source } => apps.obs.and_then(|o| o.input(source)).map(|i| {
                let db = if i.volume > 0.0 { format!("{:.1}", 20.0 * i.volume.log10()) } else { "-inf".into() };
                format!("{:.3} {db}", i.name)
            }),
            Action::WinAppVolume { app } => {
                apps.win.app(app).map(|a| format!("{:.5} {:.0}", a.name, a.volume * 100.0))
            }
            Action::WinMasterVolume => Some(format!("WIN {:.0}", apps.win.master_volume * 100.0)),
            _ => None,
        };
        if let Some(text) = text {
            self.overlay = Some((text, ctx.now + OVERLAY_DURATION));
        }
    }

    /// A button's LED: its action's state, otherwise lit while pressed (and as long
    /// as a macro started by that button keeps running).
    fn led_state(&self, action: &Action, apps: Apps, macros: &MacroQueue, note: u8, now: Instant) -> LedState {
        let on = match actions::led_of(action, apps, &self.profile.id) {
            Led::State(on) => on,
            Led::Momentary => {
                macros.running_from(note)
                    || self.pressed.contains(&note)
                    || self.flash_until.get(&note).is_some_and(|until| now < *until)
            }
            Led::Runtime => match action {
                Action::LayerPrev => self.layer > 0,
                Action::LayerNext => self.layer + 1 < self.profile.layers.len(),
                _ => false,
            },
        };
        LedState::from(on)
    }

    /// The continuous action that owns the column (LCD, meter): the fader's, or the
    /// V-Pot's if the fader has none.
    fn column_action(&self, ch: u8) -> Option<&Action> {
        [ControlId::Fader(ch), ControlId::VPot(ch)]
            .into_iter()
            .filter_map(|c| self.binding(c))
            .find(|a| a.is_continuous())
    }

    /// A channel's LCD: the target's name on top, its value below (`--` when the
    /// application is absent).
    fn column_text(&self, ch: u8, apps: Apps) -> (String, String) {
        let action = self.column_action(ch);
        let top = self
            .current()
            .lcd_labels
            .get(&(ch + 1))
            .cloned()
            .or_else(|| action.map(|a| target_name(a, apps)))
            .unwrap_or_default();
        let bottom = match action {
            Some(a) => value_text(a, apps).unwrap_or_else(|| "--".into()),
            None => String::new(),
        };
        (top, bottom)
    }

    /// Idle timecode text: the OBS scene, or Voicemeeter's edition.
    fn status_text(&self, vm: &Voicemeeter, obs: &Obs) -> String {
        if self.profile.app == AppKind::Obs {
            return match obs.state() {
                Some(state) => state.current_scene.to_uppercase(),
                None => "OBS OFF".into(),
            };
        }
        match vm.state().map(|s| s.kind) {
            Some(VmKind::Standard) => "VM STD".into(),
            Some(VmKind::Banana) => "BANANA".into(),
            Some(VmKind::Potato) => "POTATO".into(),
            None if vm.available() => "VM OFF".into(),
            None => "NO VM".into(),
        }
    }

    /// Timecode: a pending confirmation, else the value just moved, else the held
    /// modifier, else the status.
    fn timecode_text(&self, ctx: &Ctx) -> String {
        if self.gestures.any_confirming() {
            return "HOLD".into();
        }
        match (&self.overlay, self.modifier()) {
            (Some((text, until)), _) if ctx.now < *until => text.clone(),
            (_, Some(modifier)) => modifier.name().to_uppercase(),
            _ => self.status_text(ctx.vm, ctx.obs),
        }
    }
}

impl ProfileRuntime for BindingRuntime {
    fn profile_id(&self) -> &str {
        &self.profile.id
    }

    fn app(&self) -> AppKind {
        self.profile.app
    }

    /// Configuration changed: the current layer is kept if it still exists.
    fn update(&mut self, profile: Profile, globals: BTreeMap<ControlId, Action>) {
        self.profile = profile;
        self.globals = globals;
        self.set_layer(self.layer);
    }

    fn announce(&mut self) {
        self.banner = Some(Instant::now() + BANNER_DURATION);
    }

    fn layer(&self) -> usize {
        self.layer
    }

    fn set_layer(&mut self, layer: usize) -> bool {
        let layer = layer.min(self.profile.layers.len().saturating_sub(1));
        let changed = layer != self.layer;
        self.layer = layer;
        if changed {
            let name = self.current().name.clone();
            self.overlay = Some((name, Instant::now() + OVERLAY_DURATION));
        }
        changed
    }

    fn intercepts(&self, control: ControlId) -> bool {
        self.globals.contains_key(&control)
    }

    fn on_control_event(&mut self, ctx: &mut Ctx, event: &MackieEvent, _raw: &[u8]) -> Outcome {
        let Some(control) = ControlId::from_event(event) else {
            return Outcome::None;
        };
        let outcome = match (event, control) {
            // A modifier key: it changes the bindings as long as it is held.
            (&MackieEvent::Button { pressed, .. }, ControlId::Button(note)) if Modifier::from_note(note).is_some() => {
                if let Some(modifier) = Modifier::from_note(note) {
                    self.held[modifier as usize] = pressed;
                }
                Outcome::None
            }
            (&MackieEvent::Button { pressed: true, .. }, ControlId::Button(note)) => {
                self.pressed.insert(note);
                self.flash_until.insert(note, ctx.now + PRESS_FLASH);
                let choices = self.choices(control);
                match self.gestures.press(note, choices, ctx.protect_critical, ctx.now) {
                    Some(action) => self.run_action(ctx, &action, Some(note)),
                    None => Outcome::None,
                }
            }
            (&MackieEvent::Button { pressed: false, .. }, ControlId::Button(note)) => {
                self.pressed.remove(&note);
                match self.gestures.release(note, ctx.now) {
                    Some(action) => self.run_action(ctx, &action, Some(note)),
                    None => Outcome::None,
                }
            }
            (&MackieEvent::Fader { value, .. }, _) => {
                let Some(action) = self.binding(control).cloned() else {
                    return Outcome::None;
                };
                self.apply_absolute(ctx, &action, f32::from(value) / f32::from(FADER_MAX));
                Outcome::None
            }
            (&MackieEvent::VPot { delta, .. } | &MackieEvent::Jog { delta }, _) => {
                let Some(action) = self.binding(control).cloned() else {
                    return Outcome::None;
                };
                self.apply_relative(ctx, &action, delta);
                Outcome::None
            }
            _ => return Outcome::None,
        };
        self.sync_surface(ctx);
        outcome
    }

    fn sync_surface(&mut self, ctx: &mut Ctx) {
        let apps = Apps::of(ctx.vm, ctx.obs, ctx.win, ctx.desktop);
        let macros: &MacroQueue = ctx.macros;
        let now = ctx.now;
        let timecode = self.timecode_text(ctx);
        let surface: &mut Surface = ctx.surface;

        // LEDs, including the F key of the active profile (a global shortcut).
        for note in ids::led_notes() {
            let state = if let Some(modifier) = Modifier::from_note(note) {
                LedState::from(self.held[modifier as usize])
            } else if self.gestures.confirming(note) {
                LedState::Blink
            } else {
                self.binding(ControlId::Button(note)).map_or(LedState::Off, |a| self.led_state(a, apps, macros, note, now))
            };
            surface.set_led(note, state);
        }

        // Unbound faders are left where they are.
        for i in 0..ids::NUM_FADERS {
            if let Some(x) = self.binding(ControlId::Fader(i)).and_then(|a| continuous_value(a, apps)) {
                surface.set_fader(i, (x * f32::from(FADER_MAX)).round() as u16);
            }
        }

        for ch in 0..ids::NUM_STRIPS {
            let (mode, position) =
                self.binding(ControlId::VPot(ch)).and_then(|a| ring(a, apps)).unwrap_or((RingMode::Dot, 0));
            surface.set_ring(ch, mode, position, false);
        }
        surface.set_lcd_colors(self.current().lcd_color_codes());

        if self.banner.is_some_and(|until| ctx.now < until) {
            // The profile's name, large, across the full width of the LCDs.
            let subtitle = if self.profile.layers.len() > 1 { self.current().name.as_str() } else { "" };
            surface.set_lcd_line(LcdLine::Top, &centered(&self.profile.name));
            surface.set_lcd_line(LcdLine::Bottom, &centered(subtitle));
        } else {
            for ch in 0..ids::NUM_STRIPS {
                let (top, bottom) = self.column_text(ch, apps);
                surface.set_lcd(ch, LcdLine::Top, &top);
                surface.set_lcd(ch, LcdLine::Bottom, &bottom);
            }
        }

        let assignment = if self.profile.layers.len() > 1 { format!("{:>2}", self.layer + 1) } else { String::new() };
        surface.set_assignment(&assignment, false);
        surface.set_timecode(&timecode, false);
    }

    fn poll(&mut self, ctx: &mut Ctx) -> Outcome {
        // Gestures that are due (long press, confirmation, end of a double press).
        if !self.gestures.is_idle() {
            let confirming = self.gestures.any_confirming();
            let due = self.gestures.poll(ctx.now);
            let mut dirty = confirming != self.gestures.any_confirming();
            for (note, action) in due {
                dirty = true;
                let outcome = self.run_action(ctx, &action, Some(note));
                if outcome != Outcome::None {
                    return outcome;
                }
            }
            if dirty {
                self.sync_surface(ctx);
            }
        }
        if !ctx.macros.is_empty() {
            let (outcome, ran) = self.run_macros(ctx);
            if outcome != Outcome::None {
                return outcome;
            }
            if ran {
                self.sync_surface(ctx);
            }
        }
        // End of a stateless action's LED flash (the button was released meanwhile).
        let now = ctx.now;
        if self.flash_until.values().any(|until| now >= *until) {
            self.flash_until.retain(|_, until| now < *until);
            self.sync_surface(ctx);
        }

        if let Some((_, until)) = &self.overlay {
            if ctx.now >= *until {
                self.overlay = None;
                let text = self.timecode_text(ctx);
                ctx.surface.set_timecode(&text, false);
            }
        }
        if self.banner.is_some_and(|until| ctx.now >= until) {
            self.banner = None;
            self.sync_surface(ctx);
        }

        if ctx.now < self.next_meters {
            return Outcome::None;
        }
        self.next_meters = ctx.now + METER_INTERVAL;
        for ch in 0..ids::NUM_STRIPS {
            let peak = match self.column_action(ch) {
                Some(Action::VmStripGain { strip } | Action::VmStripPan { strip }) => ctx.vm.strip_level(*strip),
                Some(Action::VmBusGain { bus }) => ctx.vm.bus_level(*bus),
                Some(Action::ObsSourceVolume { source }) => {
                    ctx.obs.state().and_then(|s| s.input(source)).map_or(0.0, |i| i.level)
                }
                Some(Action::WinAppVolume { app }) => ctx.win.app_level(app),
                Some(Action::WinMasterVolume) => ctx.win.master_level(),
                _ => 0.0,
            };
            ctx.surface.set_meter(ch, scale::meter_level(peak));
        }
        Outcome::None
    }
}

/// Value (0-1) of a continuous action, for a fader motor.
fn continuous_value(action: &Action, apps: Apps) -> Option<f32> {
    match action {
        Action::VmStripGain { strip } => apps.vm?.strip(*strip).map(|s| scale::db_to_fader(s.gain)),
        Action::VmBusGain { bus } => apps.vm?.bus(*bus).map(|b| scale::db_to_fader(b.gain)),
        Action::VmStripPan { strip } => apps.vm?.strip(*strip).map(|s| (s.pan - PAN_MIN) / (PAN_MAX - PAN_MIN)),
        Action::ObsSourceVolume { source } => apps.obs?.input(source).map(|i| obs::mul_to_fader(i.volume)),
        Action::WinAppVolume { app } => apps.win.app(app).map(|a| a.volume),
        Action::WinMasterVolume => Some(apps.win.master_volume),
        _ => None,
    }
}

/// A V-Pot's ring: a dot for a pan, a bar for a gain or volume.
fn ring(action: &Action, apps: Apps) -> Option<(RingMode, u8)> {
    let x = continuous_value(action, apps)?;
    let positions = f32::from(RING_POSITIONS);
    match action {
        Action::VmStripPan { .. } => Some((RingMode::Dot, 1 + (x * (positions - 1.0)).round() as u8)),
        _ => Some((RingMode::Wrap, (x * positions).round() as u8)),
    }
}

fn target_name(action: &Action, apps: Apps) -> String {
    match action {
        Action::VmStripGain { strip } | Action::VmStripPan { strip } => {
            apps.vm.map(|v| v.strip_name(*strip)).unwrap_or_else(|| format!("Strip{}", strip + 1))
        }
        Action::VmBusGain { bus } => apps.vm.map(|v| v.bus_name(*bus)).unwrap_or_else(|| bus.name().to_string()),
        Action::ObsSourceVolume { source } => match (apps.obs.and_then(|o| o.input(source)), source) {
            (Some(input), _) => input.name.clone(),
            (None, ObsRef::Slot(n)) => format!("Src {n}"),
            (None, ObsRef::Name(name)) => name.clone(),
        },
        Action::WinAppVolume { app } => apps.win.app(app).map_or_else(|| display_name(app), |a| a.name.clone()),
        Action::WinMasterVolume => "Windows".into(),
        _ => String::new(),
    }
}

/// The value shown on the LCD's bottom line; `None` when the application is absent.
fn value_text(action: &Action, apps: Apps) -> Option<String> {
    let percent = |volume: f32, muted: bool| if muted { "MUTE".into() } else { format!("{:.0}%", volume * 100.0) };
    match action {
        Action::VmStripGain { strip } => apps.vm?.strip(*strip).map(|s| scale::format_db(s.gain)),
        Action::VmBusGain { bus } => apps.vm?.bus(*bus).map(|b| scale::format_db(b.gain)),
        Action::VmStripPan { strip } => apps.vm?.strip(*strip).map(|s| scale::format_pan(s.pan)),
        Action::ObsSourceVolume { source } => apps.obs?.input(source).map(|i| {
            if i.muted {
                "MUTE".into()
            } else {
                obs::format_volume(i.volume)
            }
        }),
        Action::WinAppVolume { app } => apps.win.app(app).map(|a| percent(a.volume, a.muted)),
        Action::WinMasterVolume => Some(percent(apps.win.master_volume, apps.win.master_muted)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{presets, AbletonSettings, VmRecorderCommand};
    use crate::integrations::ableton::AbletonLink;
    use crate::integrations::obs::{ObsInput, ObsState};
    use crate::integrations::voicemeeter::{BusState, RecorderState, StripState, VmState};
    use crate::integrations::desktop::Desktop;
    use crate::integrations::winaudio::{WinApp, WinAudio, WinAudioState};
    use crate::mackie::Button;
    use crate::midi::device::MidiOut;
    use crate::profiles::gestures::{LONG_PRESS, PROTECT_HOLD};
    use crate::profiles::MacroQueue;

    /// Surface plus fake applications.
    struct Env {
        surface: Surface,
        vm: Voicemeeter,
        obs: Obs,
        ableton: AbletonLink,
        win: WinAudio,
        desktop: Desktop,
        macros: MacroQueue,
        now: Instant,
    }

    impl Env {
        fn new(vm: Option<VmState>, obs: Option<ObsState>) -> Self {
            Env {
                surface: Surface::new(MidiOut::detached()),
                vm: Voicemeeter::offline(vm),
                obs: Obs::offline(obs),
                ableton: AbletonLink::new(AbletonSettings::default(), |_| {}),
                win: WinAudio::offline(win_state()),
                desktop: Desktop::offline(true, &["discord"]),
                macros: MacroQueue::default(),
                now: Instant::now(),
            }
        }

        fn ctx(&mut self) -> Ctx<'_> {
            Ctx {
                surface: &mut self.surface,
                vm: &mut self.vm,
                obs: &mut self.obs,
                ableton: &mut self.ableton,
                win: &mut self.win,
                desktop: &mut self.desktop,
                macros: &mut self.macros,
                protect_critical: true,
                now: self.now,
            }
        }

        fn press(&mut self, rt: &mut BindingRuntime, button: Button) -> Outcome {
            rt.on_control_event(&mut self.ctx(), &MackieEvent::Button { button, pressed: true }, &[])
        }

        fn release(&mut self, rt: &mut BindingRuntime, button: Button) -> Outcome {
            rt.on_control_event(&mut self.ctx(), &MackieEvent::Button { button, pressed: false }, &[])
        }

        /// Advances the clock, then runs the runtime.
        fn advance(&mut self, rt: &mut BindingRuntime, by: Duration) -> Outcome {
            self.now += by;
            rt.poll(&mut self.ctx())
        }

        fn snapshot(&self) -> crate::surface::SurfaceSnapshot {
            self.surface.snapshot("p", 0)
        }
    }

    fn banana_state() -> VmState {
        let kind = VmKind::Banana;
        let mut strips: Vec<StripState> = (0..kind.strip_count())
            .map(|_| StripState { routes: vec![false; kind.buses().len()], ..Default::default() })
            .collect();
        strips[0].mute = true;
        strips[0].routes[0] = true; // In 1 -> A1
        strips[1].gain = -60.0;
        strips[2].label = "Mic".into();
        strips[3].pan = 0.5;
        let mut buses: Vec<BusState> = (0..kind.buses().len()).map(|_| BusState::default()).collect();
        buses[4].mute = true; // B2
        VmState { kind, strips, buses, recorder: RecorderState { playing: true, ..Default::default() } }
    }

    fn obs_state() -> ObsState {
        ObsState {
            scenes: vec!["Game".into(), "Break".into()],
            current_scene: "Break".into(),
            inputs: vec![
                ObsInput { name: "Mic".into(), volume: 0.125, ..Default::default() },
                ObsInput { name: "Desktop".into(), volume: 1.0, muted: true, ..Default::default() },
            ],
            recording: true,
            ..Default::default()
        }
    }

    fn win_state() -> WinAudioState {
        WinAudioState {
            master_volume: 0.5,
            master_muted: false,
            apps: vec![WinApp { id: "discord".into(), name: "Discord".into(), volume: 0.8, muted: true }],
        }
    }

    fn runtime(app: AppKind, layers: Vec<Layer>) -> BindingRuntime {
        let profile = Profile { id: "p".into(), name: "VM".into(), app, layers };
        BindingRuntime::new(profile, BTreeMap::new(), 0)
    }

    fn switch_to(id: &str) -> Action {
        Action::SwitchProfile { profile_id: id.into() }
    }

    fn control(text: &str) -> ControlId {
        text.parse().unwrap()
    }

    /// An empty layer with a few bindings spread across its slots.
    fn layer_with(slots: &[(Slot, &str, Action)]) -> Layer {
        let mut layer = Layer::new("B");
        for (slot, id, action) in slots {
            layer.slot_mut(*slot).insert(control(id), action.clone());
        }
        layer
    }

    fn scene(n: u8) -> Action {
        Action::ObsSwitchScene { scene: ObsRef::Slot(n) }
    }

    fn current_scene(env: &Env) -> String {
        env.obs.state().unwrap().current_scene.clone()
    }

    #[test]
    fn global_shortcuts_override_layer_and_light_active_profile() {
        let mut layer = presets::voicemeeter_banana().remove(0);
        layer.bindings.insert("fkey.2".parse().unwrap(), Action::LayerNext);
        let profile = Profile { id: "vm".into(), name: "VM".into(), app: AppKind::Voicemeeter, layers: vec![layer] };
        let globals: BTreeMap<ControlId, Action> = [
            ("fkey.1".parse().unwrap(), switch_to("vm")),
            ("fkey.2".parse().unwrap(), switch_to("obs")),
        ]
        .into();
        let mut rt = BindingRuntime::new(profile, globals, 0);
        let mut env = Env::new(None, None);
        let mut ctx = env.ctx();
        rt.sync_surface(&mut ctx);
        let snap = ctx.surface.snapshot("vm", 0);
        assert_eq!(snap.leds[ids::FKEY_BASE as usize], 1, "F1 is the active profile");
        assert_eq!(snap.leds[ids::FKEY_BASE as usize + 1], 0, "F2 is another profile");

        let press = MackieEvent::Button { button: crate::mackie::Button::FKey(1), pressed: true };
        assert_eq!(rt.on_control_event(&mut ctx, &press, &[]), Outcome::SwitchProfile("obs".into()), "the global shortcut wins");
    }

    #[test]
    fn profile_name_banner_then_normal_screens() {
        let mut env = Env::new(None, None);
        let mut rt = runtime(AppKind::Voicemeeter, presets::voicemeeter_banana());
        rt.announce();
        let mut ctx = env.ctx();
        rt.sync_surface(&mut ctx);
        assert_eq!(ctx.surface.snapshot("p", 0).lcd[0].trim(), "VM");

        ctx.now += BANNER_DURATION * 2;
        rt.poll(&mut ctx);
        assert_eq!(&ctx.surface.snapshot("p", 0).lcd[0][0..7], "Strip1 ");
    }

    #[test]
    fn banana_preset_renders_voicemeeter_state() {
        let mut env = Env::new(Some(banana_state()), None);
        let mut rt = runtime(AppKind::Voicemeeter, presets::voicemeeter_banana());
        rt.sync_surface(&mut env.ctx());

        let snap = env.snapshot();
        assert_eq!(snap.leds[0x10], 1, "MUTE 1 lit (the strip is muted)");
        assert_eq!(snap.leds[0x11], 0, "MUTE 2 off");
        assert_eq!(snap.leds[0x00], 1, "REC 1 is In 1 -> A1");
        assert_eq!(snap.leds[0x08 + 7], 1, "SOLO 8 is the B2 bus mute");
        assert_eq!(snap.leds[ids::PLAY as usize], 1, "the Voicemeeter player is playing");
        assert_eq!(snap.leds[ids::RECORD as usize], 0, "not recording");
        assert_eq!(snap.faders[0], (0.75 * f32::from(FADER_MAX)).round() as u16, "0 dB at 75 %");
        assert_eq!(snap.faders[1], 0, "-60 dB is all the way down");
        assert_eq!(&snap.lcd[0][0..7], "In 1   ");
        assert_eq!(&snap.lcd[1][0..7], "0.0dB  ");
        assert_eq!(&snap.lcd[0][14..21], "Mic    ", "the Voicemeeter label");
        assert_eq!(&snap.lcd[0][35..42], "A1     ", "fader 6 drives bus A1");
        assert_eq!(snap.rings[3], 0x0B, "pan hard right is the last dot");
        assert!(snap.timecode.starts_with("BANANA"));
        assert_eq!(snap.assignment, "  ", "a single layer");
    }

    #[test]
    fn potato_layer_buttons_switch_layers() {
        let mut env = Env::new(None, None);
        let mut rt = runtime(AppKind::Voicemeeter, presets::voicemeeter_potato());
        let mut ctx = env.ctx();
        rt.sync_surface(&mut ctx);
        assert_eq!(ctx.surface.snapshot("p", 0).leds[ids::BANK_RIGHT as usize], 1);

        let press = |b| MackieEvent::Button { button: b, pressed: true };
        rt.on_control_event(&mut ctx, &press(crate::mackie::Button::BankRight), &[]);
        assert_eq!(rt.layer(), 1);
        let snap = ctx.surface.snapshot("p", rt.layer());
        assert_eq!(snap.leds[ids::BANK_RIGHT as usize], 0, "last layer");
        assert_eq!(snap.leds[ids::BANK_LEFT as usize], 1);
        assert_eq!(snap.assignment, " 2");

        rt.on_control_event(&mut ctx, &press(crate::mackie::Button::BankRight), &[]);
        assert_eq!(rt.layer(), 1, "never past the last layer");
        rt.on_control_event(&mut ctx, &press(crate::mackie::Button::BankLeft), &[]);
        assert_eq!(rt.layer(), 0);
    }

    #[test]
    fn lcd_label_override_and_offline_value() {
        let mut layer = presets::voicemeeter_banana().remove(0);
        layer.lcd_labels.insert(1, "Voice".into());
        layer.lcd_colors.insert(1, crate::mackie::LcdColor::Red);
        layer.lcd_colors.insert(6, crate::mackie::LcdColor::Blue);
        let mut env = Env::new(None, None);
        let mut rt = runtime(AppKind::Voicemeeter, vec![layer]);
        rt.sync_surface(&mut env.ctx());
        let snap = env.snapshot();
        assert_eq!(&snap.lcd[0][0..7], "Voice  ");
        assert_eq!(&snap.lcd[1][0..7], "--     ");
        assert_eq!(snap.lcd_colors, [1, 7, 7, 7, 7, 4, 7, 7], "red on channel 1, blue on 6, white elsewhere");
    }

    #[test]
    fn obs_preset_renders_and_controls_obs() {
        let mut env = Env::new(None, Some(obs_state()));
        let mut rt = runtime(AppKind::Obs, presets::obs());
        let mut ctx = env.ctx();
        rt.sync_surface(&mut ctx);
        let snap = ctx.surface.snapshot("p", 0);
        assert_eq!(snap.leds[ids::SELECT_BASE as usize + 1], 1, "SELECT 2 is the active scene 'Break'");
        assert_eq!(snap.leds[ids::SELECT_BASE as usize], 0);
        assert_eq!(snap.leds[ids::MUTE_BASE as usize + 1], 1, "Desktop is muted");
        assert_eq!(snap.leds[ids::RECORD as usize], 1, "recording");
        assert_eq!(snap.leds[ids::PLAY as usize], 0, "not streaming");
        assert_eq!(snap.faders[0], (0.5 * f32::from(FADER_MAX)).round() as u16, "0.125 is mid-travel (cubic)");
        assert_eq!(&snap.lcd[0][0..7], "Mic    ");
        assert_eq!(&snap.lcd[1][7..14], "MUTE   ");
        assert_eq!(&snap.lcd[0][14..21], "Src 3  ", "the 3rd source is absent");
        assert!(snap.timecode.starts_with("BREAK"));

        // SELECT 1 switches to the 'Game' scene, and its LED updates right away.
        let press = MackieEvent::Button { button: crate::mackie::Button::Select(0), pressed: true };
        rt.on_control_event(&mut ctx, &press, &[]);
        assert_eq!(ctx.obs.state().unwrap().current_scene, "Game");
        assert_eq!(ctx.surface.snapshot("p", 0).leds[ids::SELECT_BASE as usize], 1);

        // Fader 1 all the way up means volume 1.0.
        rt.on_control_event(&mut ctx, &MackieEvent::Fader { index: 0, value: FADER_MAX }, &[]);
        assert_eq!(ctx.obs.state().unwrap().input(&ObsRef::Slot(1)).unwrap().volume, 1.0);
    }

    #[test]
    fn modifier_overlays_its_slot_and_falls_back_to_the_layer() {
        let shift_key = Button::Other(Modifier::Shift.note());
        let shift = Slot::new(Some(Modifier::Shift), Gesture::Press);
        let layer = layer_with(&[
            (Slot::BASE, "btn.select.1", scene(1)),
            (Slot::BASE, "btn.select.2", scene(1)),
            (shift, "btn.select.1", scene(2)),
        ]);
        let mut env = Env::new(None, Some(obs_state())); // active scene: 'Break' (2)
        let mut rt = runtime(AppKind::Obs, vec![layer]);

        env.press(&mut rt, shift_key);
        let snap = env.snapshot();
        assert_eq!(snap.leds[Modifier::Shift.note() as usize], 1, "the SHIFT LED is lit");
        assert_eq!(snap.leds[ids::SELECT_BASE as usize], 1, "SELECT 1 shows SHIFT + SELECT 1, scene 2, which is active");
        assert!(snap.timecode.starts_with("SHIFT"));

        env.release(&mut rt, shift_key);
        let snap = env.snapshot();
        assert_eq!(snap.leds[Modifier::Shift.note() as usize], 0);
        assert_eq!(snap.leds[ids::SELECT_BASE as usize], 0, "SELECT 1 alone is scene 1, inactive");
        env.press(&mut rt, Button::Select(0));
        assert_eq!(current_scene(&env), "Game");

        env.press(&mut rt, shift_key);
        env.press(&mut rt, Button::Select(0));
        assert_eq!(current_scene(&env), "Break", "SHIFT + SELECT 1 is scene 2");
        env.press(&mut rt, Button::Select(1));
        assert_eq!(current_scene(&env), "Game", "SELECT 2 has nothing under SHIFT, so its base action runs");
    }

    #[test]
    fn long_and_double_press_through_the_runtime() {
        let long = Slot::new(None, Gesture::Long);
        let double = Slot::new(None, Gesture::Double);
        let layer = layer_with(&[
            (Slot::BASE, "btn.select.1", scene(1)),
            (long, "btn.select.1", scene(2)),
            (double, "btn.select.2", Action::LayerNext),
        ]);
        let mut env = Env::new(None, Some(obs_state()));
        let mut rt = runtime(AppKind::Obs, vec![layer, Layer::new("Two")]);

        env.press(&mut rt, Button::Select(0));
        assert_eq!(current_scene(&env), "Break", "nothing happens until the gesture is known");
        env.advance(&mut rt, Duration::from_millis(100));
        env.release(&mut rt, Button::Select(0));
        assert_eq!(current_scene(&env), "Game", "a short press is scene 1");

        env.press(&mut rt, Button::Select(0));
        env.advance(&mut rt, LONG_PRESS);
        assert_eq!(current_scene(&env), "Break", "a long press is scene 2, without waiting for the release");
        env.release(&mut rt, Button::Select(0));
        assert_eq!(current_scene(&env), "Break");

        // SELECT 2: double press only.
        env.press(&mut rt, Button::Select(1));
        env.release(&mut rt, Button::Select(1));
        env.advance(&mut rt, Duration::from_millis(500));
        assert_eq!(rt.layer(), 0, "a single press does nothing");
        env.press(&mut rt, Button::Select(1));
        env.release(&mut rt, Button::Select(1));
        env.advance(&mut rt, Duration::from_millis(100));
        env.press(&mut rt, Button::Select(1));
        assert_eq!(rt.layer(), 1, "double press");
    }

    #[test]
    fn critical_actions_need_a_hold() {
        // A critical macro (it contains a stream toggle): the scene only changes after
        // a 1 s hold, and the LED blinks meanwhile.
        let live = Action::Macro { name: "Live".into(), steps: vec![scene(1), Action::ObsToggleStream] };
        let layer = layer_with(&[(Slot::BASE, "transport.play", live)]);
        let mut env = Env::new(None, Some(obs_state()));
        let mut rt = runtime(AppKind::Obs, vec![layer]);

        env.press(&mut rt, Button::Play);
        assert_eq!(env.snapshot().leds[ids::PLAY as usize], 2, "blinking");
        assert!(env.snapshot().timecode.starts_with("HOLD"));
        env.advance(&mut rt, Duration::from_millis(300));
        env.release(&mut rt, Button::Play);
        assert_eq!(current_scene(&env), "Break", "released too early: nothing happens");
        assert_eq!(env.snapshot().leds[ids::PLAY as usize], 0);

        env.press(&mut rt, Button::Play);
        env.advance(&mut rt, PROTECT_HOLD);
        assert_eq!(current_scene(&env), "Game", "confirmed");
        env.release(&mut rt, Button::Play);
    }

    #[test]
    fn macros_wait_for_their_delays() {
        let steps = vec![scene(1), Action::Delay { ms: 200 }, Action::LayerNext, scene(2)];
        let mut layer = layer_with(&[(Slot::BASE, "btn.select.1", Action::Macro { name: String::new(), steps })]);
        layer.name = "One".into();
        let mut env = Env::new(None, Some(obs_state()));
        let mut rt = runtime(AppKind::Obs, vec![layer, Layer::new("Two")]);

        env.press(&mut rt, Button::Select(0));
        assert_eq!(current_scene(&env), "Game", "the first step runs at once");
        assert_eq!(rt.layer(), 0);
        env.advance(&mut rt, Duration::from_millis(100));
        assert_eq!(rt.layer(), 0, "the delay is still running");
        env.advance(&mut rt, Duration::from_millis(100));
        assert_eq!(rt.layer(), 1);
        assert_eq!(current_scene(&env), "Break");
    }

    #[test]
    fn macro_switching_profile_hands_over_the_rest() {
        let steps = vec![switch_to("obs"), Action::Delay { ms: 50 }, scene(1)];
        let layer = layer_with(&[(Slot::BASE, "btn.select.1", Action::Macro { name: String::new(), steps })]);
        let mut env = Env::new(None, Some(obs_state()));
        let mut rt = runtime(AppKind::Obs, vec![layer]);
        assert_eq!(env.press(&mut rt, Button::Select(0)), Outcome::SwitchProfile("obs".into()));
        assert!(!env.macros.is_empty(), "the rest waits for the next profile");

        let mut next = runtime(AppKind::Obs, vec![Layer::new("B")]);
        env.advance(&mut next, Duration::from_millis(50));
        assert_eq!(current_scene(&env), "Game");
    }

    #[test]
    fn windows_app_volume_on_a_fader() {
        let layer = layer_with(&[
            (Slot::BASE, "fader.1", Action::WinAppVolume { app: "discord".into() }),
            (Slot::BASE, "fader.2", Action::WinAppVolume { app: "spotify".into() }),
            (Slot::BASE, "fader.9", Action::WinMasterVolume),
            (Slot::BASE, "btn.mute.1", Action::WinAppMute { app: "discord".into() }),
        ]);
        let mut env = Env::new(None, None);
        let mut rt = runtime(AppKind::Generic, vec![layer]);
        rt.sync_surface(&mut env.ctx());
        let snap = env.snapshot();
        assert_eq!(&snap.lcd[0][0..7], "Discord");
        assert_eq!(&snap.lcd[1][0..7], "MUTE   ");
        assert_eq!(&snap.lcd[0][7..14], "Spotify", "a closed app still shows its name");
        assert_eq!(&snap.lcd[1][7..14], "--     ");
        assert_eq!(snap.faders[8], (0.5 * f32::from(FADER_MAX)).round() as u16);
        assert_eq!(snap.leds[ids::MUTE_BASE as usize], 1);

        env.press(&mut rt, Button::Mute(0));
        rt.on_control_event(&mut env.ctx(), &MackieEvent::Fader { index: 0, value: FADER_MAX / 4 }, &[]);
        let discord = env.win.state().app("discord").unwrap().clone();
        assert!(!discord.muted);
        assert!((discord.volume - 0.25).abs() < 0.01);
        assert_eq!(&env.snapshot().lcd[1][0..7], "25%    ");
    }

    #[test]
    fn recorder_record_led_follows_voicemeeter() {
        let layer = layer_with(&[
            (Slot::BASE, "transport.rec", Action::VmRecorder { command: VmRecorderCommand::Record }),
            (Slot::BASE, "transport.play", Action::VmRecorder { command: VmRecorderCommand::Play }),
        ]);
        let mut state = banana_state();
        state.recorder = RecorderState { recording: true, playing: false, paused: false };
        let mut env = Env::new(Some(state), None);
        let mut rt = runtime(AppKind::Voicemeeter, vec![layer]);
        rt.sync_surface(&mut env.ctx());
        assert_eq!(env.snapshot().leds[ids::RECORD as usize], 1);
        assert_eq!(env.snapshot().leds[ids::PLAY as usize], 0);
    }

    fn led(env: &Env, note: u8) -> u8 {
        env.snapshot().leds[note as usize]
    }

    #[test]
    fn system_actions_light_their_leds() {
        let key = |keys: &str| Action::KeyPress { keys: keys.into() };
        let launch = |target: &str| Action::LaunchApp { target: target.into(), args: String::new() };
        let layer = layer_with(&[
            (Slot::BASE, "transport.play", key("playpause")),
            (Slot::BASE, "transport.ff", key("f24")),
            (Slot::BASE, "btn.select.1", launch(r"C:\Apps\Discord.exe")),
            (Slot::BASE, "btn.select.2", launch("spotify.exe")),
            (Slot::BASE, "btn.select.3", launch("https://twitch.tv")),
        ]);
        let mut env = Env::new(None, None); // media playing, Discord running
        let mut rt = runtime(AppKind::Generic, vec![layer]);
        rt.sync_surface(&mut env.ctx());
        assert_eq!(led(&env, ids::PLAY), 1, "play / pause is lit while something plays");
        assert_eq!(led(&env, ids::FAST_FORWARD), 0, "a stateless shortcut is off at rest");
        assert_eq!(led(&env, ids::SELECT_BASE), 1, "Discord is running");
        assert_eq!(led(&env, ids::SELECT_BASE + 1), 0, "Spotify is closed");
        assert_eq!(led(&env, ids::SELECT_BASE + 2), 0, "a web address is off at rest");

        env.desktop = Desktop::offline(false, &[]);
        rt.sync_surface(&mut env.ctx());
        assert_eq!(led(&env, ids::PLAY), 0, "paused");
        assert_eq!(led(&env, ids::SELECT_BASE), 0, "Discord was closed");
    }

    #[test]
    fn stateless_buttons_light_while_pressed() {
        let layer = layer_with(&[(Slot::BASE, "transport.ff", Action::VmRecorder { command: VmRecorderCommand::FastForward })]);
        let mut env = Env::new(None, None);
        let mut rt = runtime(AppKind::Voicemeeter, vec![layer]);

        env.press(&mut rt, Button::FastForward);
        assert_eq!(led(&env, ids::FAST_FORWARD), 1, "lit on press");
        env.advance(&mut rt, Duration::from_millis(500));
        assert_eq!(led(&env, ids::FAST_FORWARD), 1, "as long as the button is held");
        env.release(&mut rt, Button::FastForward);
        assert_eq!(led(&env, ids::FAST_FORWARD), 0, "off on release");

        // A very short press: the LED stays visible for a moment.
        env.press(&mut rt, Button::FastForward);
        env.release(&mut rt, Button::FastForward);
        assert_eq!(led(&env, ids::FAST_FORWARD), 1);
        env.advance(&mut rt, PRESS_FLASH);
        assert_eq!(led(&env, ids::FAST_FORWARD), 0);
    }

    #[test]
    fn macro_led_stays_on_while_it_runs() {
        let steps = vec![scene(1), Action::Delay { ms: 1000 }, scene(2)];
        let layer = layer_with(&[(Slot::BASE, "transport.rec", Action::Macro { name: String::new(), steps })]);
        let mut env = Env::new(None, Some(obs_state()));
        let mut rt = runtime(AppKind::Obs, vec![layer]);

        env.press(&mut rt, Button::Record);
        env.release(&mut rt, Button::Record);
        env.advance(&mut rt, Duration::from_millis(500));
        assert_eq!(led(&env, ids::RECORD), 1, "the macro is running (in its delay)");
        env.advance(&mut rt, Duration::from_millis(500));
        assert_eq!(current_scene(&env), "Break");
        assert_eq!(led(&env, ids::RECORD), 0, "the macro is done");
    }
}
