//! Configuration model: profiles, layers and bindings.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::action::Action;
use super::control::ControlId;
use crate::mackie::LcdColor;

/// v2: global shortcuts (F keys) to switch profiles.
/// v3: OBS and Ableton profiles, connection settings.
pub const CONFIG_VERSION: u32 = 3;

/// obs-websocket connection (OBS -> Tools -> WebSocket Server Settings).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ObsSettings {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub password: String,
}

impl Default for ObsSettings {
    fn default() -> Self {
        ObsSettings { enabled: true, host: "127.0.0.1".into(), port: 4455, password: String::new() }
    }
}

/// Virtual MIDI ports (loopMIDI) between the app and Ableton's "MackieControl" surface.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AbletonSettings {
    /// Port the app writes to and Ableton reads from (the surface's input in Live).
    pub to_live: String,
    /// Port Ableton writes to and the app reads from (the surface's output in Live).
    pub from_live: String,
}

impl AbletonSettings {
    pub fn is_configured(&self) -> bool {
        !self.to_live.is_empty() && !self.from_live.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppKind {
    Voicemeeter,
    Obs,
    Ableton,
    Generic,
}

/// Settings of the application itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiSettings {
    /// Closing the window minimizes it to the tray (the app keeps running).
    pub minimize_to_tray: bool,
    /// Critical actions (OBS stream, recording) require a ~1 s press-and-hold.
    pub protect_critical: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        UiSettings { minimize_to_tray: true, protect_critical: true }
    }
}

/// An X-Touch modifier key: while held, it gives the controls a different action
/// (like a temporary layer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Modifier {
    Shift,
    Option,
    Control,
    Alt,
}

impl Modifier {
    /// In priority order when several are held at once.
    pub const ALL: [Modifier; 4] = [Modifier::Shift, Modifier::Option, Modifier::Control, Modifier::Alt];

    /// Mackie note of the key (SHIFT 0x46 ... ALT 0x49).
    pub fn note(self) -> u8 {
        0x46 + self as u8
    }

    pub fn from_note(note: u8) -> Option<Modifier> {
        Modifier::ALL.into_iter().find(|m| m.note() == note)
    }

    /// The modifier a control stands for (a modifier key is never assignable itself).
    pub fn of_control(control: ControlId) -> Option<Modifier> {
        match control {
            ControlId::Button(note) => Modifier::from_note(note),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Modifier::Shift => "shift",
            Modifier::Option => "option",
            Modifier::Control => "control",
            Modifier::Alt => "alt",
        }
    }
}

/// Gesture on a button.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Gesture {
    #[default]
    Press,
    /// Held down (~0.6 s).
    Long,
    /// Two presses in quick succession (~0.3 s).
    Double,
}

/// A binding slot: held modifier (or none) x gesture. The base slot (no modifier,
/// single press) is `Layer::bindings`.
/// As text: `""` (base), `"shift"`, `"long"`, `"shift+double"`, ...
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Slot {
    pub modifier: Option<Modifier>,
    pub gesture: Gesture,
}

impl Slot {
    pub const BASE: Slot = Slot { modifier: None, gesture: Gesture::Press };

    pub fn new(modifier: Option<Modifier>, gesture: Gesture) -> Self {
        Slot { modifier, gesture }
    }
}

impl std::fmt::Display for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let gesture = match self.gesture {
            Gesture::Press => None,
            Gesture::Long => Some("long"),
            Gesture::Double => Some("double"),
        };
        let parts: Vec<&str> = self.modifier.map(Modifier::name).into_iter().chain(gesture).collect();
        f.write_str(&parts.join("+"))
    }
}

impl std::str::FromStr for Slot {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut slot = Slot::BASE;
        for part in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part {
                "long" => slot.gesture = Gesture::Long,
                "double" => slot.gesture = Gesture::Double,
                _ => {
                    slot.modifier = Some(
                        Modifier::ALL
                            .into_iter()
                            .find(|m| m.name() == part)
                            .ok_or_else(|| format!("unknown slot: '{s}'"))?,
                    )
                }
            }
        }
        Ok(slot)
    }
}

impl Serialize for Slot {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Slot {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?.parse().map_err(serde::de::Error::custom)
    }
}

/// A layer of bindings. A profile has at least one; BANK < > switches between
/// them (e.g. the Potato preset: an "Inputs" layer then a "Buses" layer).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layer {
    pub name: String,
    /// Base slot: single press, no modifier.
    #[serde(default)]
    pub bindings: BTreeMap<ControlId, Action>,
    /// Other slots (modifiers, long press, double press).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub slots: BTreeMap<Slot, BTreeMap<ControlId, Action>>,
    /// Text forced on the top LCD line (key is the channel, 1-8).
    #[serde(default)]
    pub lcd_labels: BTreeMap<u8, String>,
    /// LCD color (key is the channel, 1-8); missing means white.
    #[serde(default)]
    pub lcd_colors: BTreeMap<u8, LcdColor>,
}

impl Layer {
    pub fn new(name: impl Into<String>) -> Self {
        Layer {
            name: name.into(),
            bindings: BTreeMap::new(),
            slots: BTreeMap::new(),
            lcd_labels: BTreeMap::new(),
            lcd_colors: BTreeMap::new(),
        }
    }

    /// Bindings of a slot (`None` if it does not exist).
    pub fn slot(&self, slot: Slot) -> Option<&BTreeMap<ControlId, Action>> {
        if slot == Slot::BASE {
            Some(&self.bindings)
        } else {
            self.slots.get(&slot)
        }
    }

    pub fn slot_mut(&mut self, slot: Slot) -> &mut BTreeMap<ControlId, Action> {
        if slot == Slot::BASE {
            &mut self.bindings
        } else {
            self.slots.entry(slot).or_default()
        }
    }

    /// Color codes of the 8 LCDs, ready to send.
    pub fn lcd_color_codes(&self) -> [u8; 8] {
        let mut codes = [LcdColor::default().code(); 8];
        for (&channel, color) in &self.lcd_colors {
            if let Some(slot) = codes.get_mut(usize::from(channel).wrapping_sub(1)) {
                *slot = color.code();
            }
        }
        codes
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub app: AppKind,
    pub layers: Vec<Layer>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    pub profiles: Vec<Profile>,
    pub active_profile: String,
    /// Bindings active in every profile, taking priority over the layers'
    /// (by default F1, F2, ... switch profiles).
    #[serde(default)]
    pub global_bindings: BTreeMap<ControlId, Action>,
    #[serde(default)]
    pub obs: ObsSettings,
    #[serde(default)]
    pub ableton: AbletonSettings,
    #[serde(default)]
    pub ui: UiSettings,
}

fn default_version() -> u32 {
    CONFIG_VERSION
}

impl AppConfig {
    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn profile_mut(&mut self, id: &str) -> Result<&mut Profile, String> {
        self.profiles.iter_mut().find(|p| p.id == id).ok_or_else(|| format!("unknown profile: {id}"))
    }

    pub fn active(&self) -> &Profile {
        self.profile(&self.active_profile).unwrap_or(&self.profiles[0])
    }

    pub fn set_active(&mut self, id: &str) -> Result<(), String> {
        self.profile_mut(id)?;
        self.active_profile = id.to_string();
        Ok(())
    }

    /// Free id derived from `base` (`voicemeeter`, `voicemeeter-2`, ...).
    pub fn unique_id(&self, base: &str) -> String {
        let slug: String = base
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .split('-')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let slug = if slug.is_empty() { "profile".to_string() } else { slug };
        if self.profile(&slug).is_none() {
            return slug;
        }
        (2..).map(|n| format!("{slug}-{n}")).find(|id| self.profile(id).is_none()).expect("infinite sequence")
    }

    /// The F key (global shortcut) that activates this profile, if any.
    pub fn fkey_of(&self, profile_id: &str) -> Option<ControlId> {
        self.global_bindings.iter().find_map(|(control, action)| match action {
            Action::SwitchProfile { profile_id: id } if id == profile_id => Some(*control),
            _ => None,
        })
    }

    /// Gives the profile the first free key among F1-F8, unless it already has one.
    pub fn assign_fkey(&mut self, profile_id: &str) {
        if self.fkey_of(profile_id).is_some() {
            return;
        }
        if let Some(fkey) = fkeys().find(|f| !self.global_bindings.contains_key(f)) {
            self.global_bindings.insert(fkey, Action::SwitchProfile { profile_id: profile_id.to_string() });
        }
    }

    /// Repairs an inconsistent configuration (hand-edited file, older version,
    /// deleted profile) and migrates it to [`CONFIG_VERSION`].
    pub fn normalize(&mut self) {
        if self.profiles.is_empty() {
            *self = super::presets::default_config();
            return;
        }
        for profile in &mut self.profiles {
            if profile.layers.is_empty() {
                profile.layers.push(Layer::new("Layer 1"));
            }
            for layer in &mut profile.layers {
                // The base slot lives in `bindings`; empty slots are dropped.
                if let Some(base) = layer.slots.remove(&Slot::BASE) {
                    layer.bindings.extend(base);
                }
                layer.slots.retain(|_, bindings| !bindings.is_empty());
            }
        }
        if self.profile(&self.active_profile).is_none() {
            self.active_profile = self.profiles[0].id.clone();
        }

        if self.version < 2 {
            // v1 -> v2: global shortcuts F1, F2, ... to the existing profiles.
            if self.global_bindings.is_empty() {
                let ids: Vec<String> = self.profiles.iter().map(|p| p.id.clone()).collect();
                for id in ids {
                    self.assign_fkey(&id);
                }
            }
            // v1 -> v2: V-Pot push resets the gain to 0 dB (replaces the old presets' "-> B2").
            for layer in self.profiles.iter_mut().flat_map(|p| p.layers.iter_mut()) {
                upgrade_vpot_push(layer);
            }
        }
        if self.version < 3 {
            // v2 -> v3: OBS and Ableton profiles (next free F keys, usually F2 / F3).
            for preset in [super::presets::Preset::Obs, super::presets::Preset::Ableton] {
                if !self.profiles.iter().any(|p| p.app == preset.app()) {
                    let id = self.unique_id(preset.default_name());
                    self.profiles.push(preset.profile(id.clone()));
                    self.assign_fkey(&id);
                }
            }
        }

        // Drop shortcuts to profiles that no longer exist, and bindings landing on a
        // modifier key.
        let ids: Vec<String> = self.profiles.iter().map(|p| p.id.clone()).collect();
        let keep = |control: &ControlId, action: &mut Action| {
            Modifier::of_control(*control).is_none()
                && !matches!(action, Action::SwitchProfile { profile_id } if !ids.contains(profile_id))
        };
        self.global_bindings.retain(keep);
        for layer in self.profiles.iter_mut().flat_map(|p| p.layers.iter_mut()) {
            layer.bindings.retain(keep);
            for bindings in layer.slots.values_mut() {
                bindings.retain(keep);
            }
            layer.slots.retain(|_, bindings| !bindings.is_empty());
        }

        self.version = CONFIG_VERSION;
    }
}

/// A V-Pot push that is free, or still set the way the v1 presets did (-> B2 of the
/// fader's input), becomes "reset gain to 0 dB" for whatever the channel fader drives.
fn upgrade_vpot_push(layer: &mut Layer) {
    use super::action::VmBus;
    for ch in 0..8u8 {
        let push = ControlId::Button(crate::mackie::ids::VPOT_PUSH_BASE + ch);
        let reset = match layer.bindings.get(&ControlId::Fader(ch)) {
            Some(Action::VmStripGain { strip }) => Action::VmStripGainReset { strip: *strip },
            Some(Action::VmBusGain { bus }) => Action::VmBusGainReset { bus: *bus },
            _ => continue,
        };
        let replaceable = match layer.bindings.get(&push) {
            None => true,
            Some(Action::VmStripBus { strip, bus: VmBus::B2 }) => reset == Action::VmStripGainReset { strip: *strip },
            Some(_) => false,
        };
        if replaceable {
            layer.bindings.insert(push, reset);
        }
    }
}

/// F1 to F8.
fn fkeys() -> impl Iterator<Item = ControlId> {
    (0..8).map(|i| ControlId::Button(crate::mackie::ids::FKEY_BASE + i))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::presets;

    #[test]
    fn default_config_round_trips_through_json() {
        let config = presets::default_config();
        let json = serde_json::to_string_pretty(&config).unwrap();
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back, config);
    }

    #[test]
    fn normalize_repairs() {
        let mut config = presets::default_config();
        config.active_profile = "nope".into();
        config.profiles[0].layers.clear();
        config.normalize();
        assert_eq!(config.active_profile, config.profiles[0].id);
        assert_eq!(config.profiles[0].layers.len(), 1);

        let mut empty = AppConfig {
            version: 0,
            profiles: vec![],
            active_profile: String::new(),
            global_bindings: BTreeMap::new(),
            obs: ObsSettings::default(),
            ableton: AbletonSettings::default(),
            ui: UiSettings::default(),
        };
        empty.normalize();
        assert!(!empty.profiles.is_empty());
    }

    fn profile(id: &str) -> Profile {
        Profile { id: id.into(), name: id.into(), app: AppKind::Voicemeeter, layers: vec![Layer::new("B")] }
    }

    /// A v1 config as users had it: a single Voicemeeter profile.
    fn v1_config() -> AppConfig {
        let mut config = presets::default_config();
        config.version = 1;
        config.global_bindings.clear();
        config.profiles.retain(|p| p.app == AppKind::Voicemeeter);
        config
    }

    #[test]
    fn v1_config_gets_fkeys_for_existing_profiles() {
        let mut config = v1_config();
        config.profiles.push(profile("studio"));
        config.normalize();
        assert_eq!(config.version, CONFIG_VERSION);
        assert_eq!(config.fkey_of("voicemeeter"), Some("fkey.1".parse().unwrap()));
        assert_eq!(config.fkey_of("studio"), Some("fkey.2".parse().unwrap()));
        assert_eq!(config.fkey_of("obs"), Some("fkey.3".parse().unwrap()), "then OBS (v3)");
    }

    #[test]
    fn v2_config_gets_obs_on_f2_and_ableton_on_f3() {
        let mut config = v1_config();
        config.normalize();
        let apps: Vec<AppKind> = config.profiles.iter().map(|p| p.app).collect();
        assert_eq!(apps, [AppKind::Voicemeeter, AppKind::Obs, AppKind::Ableton]);
        assert_eq!(config.fkey_of("voicemeeter"), Some("fkey.1".parse().unwrap()));
        assert_eq!(config.fkey_of("obs"), Some("fkey.2".parse().unwrap()));
        assert_eq!(config.fkey_of("ableton"), Some("fkey.3".parse().unwrap()));

        // Only once: an OBS profile deleted afterwards does not come back.
        config.profiles.retain(|p| p.app != AppKind::Obs);
        config.normalize();
        assert!(!config.profiles.iter().any(|p| p.app == AppKind::Obs));
    }

    #[test]
    fn v1_vpot_push_becomes_gain_reset_unless_customized() {
        use crate::config::VmBus;
        let mut config = presets::default_config();
        config.version = 1;
        let b = &mut config.profiles[0].layers[0].bindings;
        // Old preset: V-Pot push 1-5 routed to B2, channels 6-8 unassigned.
        for strip in 0..5u8 {
            b.insert(ControlId::Button(0x20 + strip), Action::VmStripBus { strip, bus: VmBus::B2 });
        }
        b.remove(&ControlId::Button(0x25));
        b.insert(ControlId::Button(0x21), Action::VmStripMute { strip: 4 }); // customized
        config.normalize();
        let b = &config.profiles[0].layers[0].bindings;
        assert_eq!(b[&ControlId::Button(0x20)], Action::VmStripGainReset { strip: 0 });
        assert_eq!(b[&ControlId::Button(0x21)], Action::VmStripMute { strip: 4 }, "custom choice kept");
        assert_eq!(b[&ControlId::Button(0x25)], Action::VmBusGainReset { bus: VmBus::A1 });
    }

    #[test]
    fn emptied_globals_stay_empty_after_migration() {
        let mut config = presets::default_config();
        config.global_bindings.clear();
        config.normalize();
        assert!(config.global_bindings.is_empty(), "the user's choice is respected");
    }

    #[test]
    fn assign_fkey_takes_first_free_key_once() {
        let mut config = presets::default_config();
        config.profiles.retain(|p| p.app == AppKind::Voicemeeter);
        config.normalize(); // the OBS / Ableton F2 and F3 keys go away with them
        config.profiles.push(profile("b"));
        config.global_bindings.insert("fkey.2".parse().unwrap(), Action::LayerNext);
        config.assign_fkey("b");
        assert_eq!(config.fkey_of("b"), Some("fkey.3".parse().unwrap()));
        config.assign_fkey("b");
        assert_eq!(config.global_bindings.len(), 3, "no duplicate");
    }

    #[test]
    fn deleting_a_profile_removes_its_shortcuts() {
        let mut config = presets::default_config();
        config.profiles.push(profile("b"));
        config.assign_fkey("b");
        config.profiles[0].layers[0]
            .bindings
            .insert("btn.flip".parse().unwrap(), Action::SwitchProfile { profile_id: "b".into() });
        config.profiles.retain(|p| p.id != "b");
        config.normalize();
        assert_eq!(config.fkey_of("b"), None);
        assert!(!config.profiles[0].layers[0].bindings.contains_key(&"btn.flip".parse().unwrap()));
        assert_eq!(config.fkey_of("voicemeeter"), Some("fkey.1".parse().unwrap()));
    }

    #[test]
    fn lcd_colors_default_to_white() {
        let mut layer = Layer::new("B");
        assert_eq!(layer.lcd_color_codes(), [7; 8]);
        layer.lcd_colors.insert(1, LcdColor::Red);
        layer.lcd_colors.insert(8, LcdColor::Cyan);
        layer.lcd_colors.insert(0, LcdColor::Green); // out of range: ignored
        layer.lcd_colors.insert(9, LcdColor::Green);
        assert_eq!(layer.lcd_color_codes(), [1, 7, 7, 7, 7, 7, 7, 6]);
        let json = serde_json::to_string(&layer).unwrap();
        assert!(json.contains(r#""lcdColors":{"0":"green","1":"red","8":"cyan","9":"green"}"#), "{json}");
    }

    #[test]
    fn slots_as_text() {
        for (text, slot) in [
            ("", Slot::BASE),
            ("shift", Slot::new(Some(Modifier::Shift), Gesture::Press)),
            ("long", Slot::new(None, Gesture::Long)),
            ("alt+double", Slot::new(Some(Modifier::Alt), Gesture::Double)),
        ] {
            assert_eq!(slot.to_string(), text);
            assert_eq!(text.parse::<Slot>(), Ok(slot));
        }
        assert!("hyper".parse::<Slot>().is_err());
        assert_eq!(Modifier::from_note(0x46), Some(Modifier::Shift));
        assert_eq!(Modifier::Alt.note(), 0x49);
    }

    #[test]
    fn layer_slots_round_trip_and_cleanup() {
        let mut config = presets::default_config();
        let layer = &mut config.profiles[0].layers[0];
        let shift_long = Slot::new(Some(Modifier::Shift), Gesture::Long);
        layer.slot_mut(shift_long).insert("btn.mute.1".parse().unwrap(), Action::ObsToggleRecord);
        let json = serde_json::to_string(&config).unwrap();
        assert!(json.contains(r#""slots":{"shift+long":{"btn.mute.1":{"type":"obsToggleRecord"}}}"#), "{json}");

        let mut back: AppConfig = serde_json::from_str(&json).unwrap();
        back.profiles[0].layers[0].slot_mut(Slot::new(None, Gesture::Double)); // empty slot: dropped
        back.normalize();
        let layer = &back.profiles[0].layers[0];
        assert_eq!(layer.slots.len(), 1);
        assert_eq!(layer.slot(shift_long).unwrap().len(), 1);
    }

    #[test]
    fn modifier_keys_and_dead_shortcuts_are_unassigned() {
        let mut config = presets::default_config();
        let layer = &mut config.profiles[0].layers[0];
        layer.bindings.insert("btn.shift".parse().unwrap(), Action::LayerNext);
        layer
            .slot_mut(Slot::new(Some(Modifier::Alt), Gesture::Press))
            .insert("btn.flip".parse().unwrap(), Action::SwitchProfile { profile_id: "nope".into() });
        config.global_bindings.insert("btn.alt".parse().unwrap(), Action::LayerNext);
        config.normalize();
        let layer = &config.profiles[0].layers[0];
        assert!(!layer.bindings.contains_key(&"btn.shift".parse().unwrap()));
        assert!(layer.slots.is_empty(), "the ALT slot is emptied then dropped");
        assert!(!config.global_bindings.contains_key(&"btn.alt".parse().unwrap()));
    }

    #[test]
    fn unique_ids() {
        let config = presets::default_config();
        assert_eq!(config.unique_id("Voicemeeter"), "voicemeeter-2");
        assert_eq!(config.unique_id("My OBS profile!"), "my-obs-profile");
        assert_eq!(config.unique_id("???"), "profile");
    }
}
