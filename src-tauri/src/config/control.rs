//! Id of a physical X-Touch control, serialized as a readable string
//! (`fader.1`, `btn.mute.3`, `vpot.2`, `vpot_push.2`, `fkey.1`, `transport.play`, ...).
//! These strings are the binding keys in the configuration JSON and are used
//! verbatim by the frontend (`src/xtouch/layout.ts`).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::mackie::{ids, MackieEvent};

/// 0-based indices; the text form is 1-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ControlId {
    /// 0-7 are channels, 8 is the master.
    Fader(u8),
    /// V-Pot rotation (0-7). The push is a button (`Button(0x20 + i)`).
    VPot(u8),
    /// Button identified by its Mackie note.
    Button(u8),
    Jog,
}

/// Rows of 8 buttons: (note of channel 1, text prefix).
const ROWS: &[(u8, &str)] = &[
    (ids::REC_BASE, "btn.rec"),
    (ids::SOLO_BASE, "btn.solo"),
    (ids::MUTE_BASE, "btn.mute"),
    (ids::SELECT_BASE, "btn.select"),
    (ids::VPOT_PUSH_BASE, "vpot_push"),
    (ids::FKEY_BASE, "fkey"),
];

const TRANSPORT: &[(u8, &str)] = &[
    (ids::REWIND, "rew"),
    (ids::FAST_FORWARD, "ff"),
    (ids::STOP, "stop"),
    (ids::PLAY, "play"),
    (ids::RECORD, "rec"),
];

/// Other buttons: `btn.<slug>`.
const BUTTONS: &[(u8, &str)] = &[
    (0x28, "track"),
    (0x29, "send"),
    (0x2A, "pan"),
    (0x2B, "plugin"),
    (0x2C, "eq"),
    (0x2D, "inst"),
    (0x2E, "bank_left"),
    (0x2F, "bank_right"),
    (0x30, "channel_left"),
    (0x31, "channel_right"),
    (0x32, "flip"),
    (0x33, "global_view"),
    (0x34, "name_value"),
    (0x35, "smpte_beats"),
    (0x3E, "midi_tracks"),
    (0x3F, "inputs"),
    (0x40, "audio_tracks"),
    (0x41, "audio_inst"),
    (0x42, "aux"),
    (0x43, "buses"),
    (0x44, "outputs"),
    (0x45, "user"),
    (0x46, "shift"),
    (0x47, "option"),
    (0x48, "control"),
    (0x49, "alt"),
    (0x4A, "read"),
    (0x4B, "write"),
    (0x4C, "trim"),
    (0x4D, "touch"),
    (0x4E, "latch"),
    (0x4F, "group"),
    (0x50, "save"),
    (0x51, "undo"),
    (0x52, "cancel"),
    (0x53, "enter"),
    (0x54, "marker"),
    (0x55, "nudge"),
    (0x56, "cycle"),
    (0x57, "drop"),
    (0x58, "replace"),
    (0x59, "click"),
    (0x5A, "global_solo"),
    (0x60, "up"),
    (0x61, "down"),
    (0x62, "left"),
    (0x63, "right"),
    (0x64, "zoom"),
    (0x65, "scrub"),
    (0x66, "user_a"),
    (0x67, "user_b"),
];

impl ControlId {
    /// The control a surface event came from.
    pub fn from_event(event: &MackieEvent) -> Option<ControlId> {
        match *event {
            MackieEvent::Fader { index, .. } | MackieEvent::FaderTouch { index, .. } => Some(ControlId::Fader(index)),
            MackieEvent::Button { button, .. } => Some(ControlId::Button(button.note())),
            MackieEvent::VPot { index, .. } => Some(ControlId::VPot(index)),
            MackieEvent::Jog { .. } => Some(ControlId::Jog),
            MackieEvent::SysEx(_) | MackieEvent::Other(_) => None,
        }
    }
}

impl fmt::Display for ControlId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            ControlId::Fader(i) => write!(f, "fader.{}", i + 1),
            ControlId::VPot(i) => write!(f, "vpot.{}", i + 1),
            ControlId::Jog => f.write_str("jog"),
            ControlId::Button(note) => {
                if let Some((base, prefix)) = ROWS.iter().find(|(base, _)| (*base..*base + 8).contains(&note)) {
                    return write!(f, "{prefix}.{}", note - base + 1);
                }
                if let Some((_, slug)) = TRANSPORT.iter().find(|(n, _)| *n == note) {
                    return write!(f, "transport.{slug}");
                }
                if let Some((_, slug)) = BUTTONS.iter().find(|(n, _)| *n == note) {
                    return write!(f, "btn.{slug}");
                }
                write!(f, "note.{note:02x}")
            }
        }
    }
}

impl FromStr for ControlId {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || format!("unknown control: '{s}'");
        let numbered = |rest: &str, max: u8| -> Result<u8, String> {
            match rest.parse::<u8>() {
                Ok(n) if (1..=max).contains(&n) => Ok(n - 1),
                _ => Err(invalid()),
            }
        };

        if s == "jog" {
            return Ok(ControlId::Jog);
        }
        if let Some(rest) = s.strip_prefix("fader.") {
            return numbered(rest, ids::NUM_FADERS).map(ControlId::Fader);
        }
        if let Some(rest) = s.strip_prefix("vpot.") {
            return numbered(rest, ids::NUM_STRIPS).map(ControlId::VPot);
        }
        for (base, prefix) in ROWS {
            if let Some(rest) = s.strip_prefix(prefix).and_then(|r| r.strip_prefix('.')) {
                return numbered(rest, 8).map(|i| ControlId::Button(base + i));
            }
        }
        if let Some(slug) = s.strip_prefix("transport.") {
            return TRANSPORT.iter().find(|(_, t)| *t == slug).map(|(n, _)| ControlId::Button(*n)).ok_or_else(invalid);
        }
        if let Some(slug) = s.strip_prefix("btn.") {
            return BUTTONS.iter().find(|(_, b)| *b == slug).map(|(n, _)| ControlId::Button(*n)).ok_or_else(invalid);
        }
        if let Some(hex) = s.strip_prefix("note.") {
            return u8::from_str_radix(hex, 16)
                .ok()
                .filter(|n| *n < 0x80)
                .map(ControlId::Button)
                .ok_or_else(invalid);
        }
        Err(invalid())
    }
}

impl Serialize for ControlId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ControlId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_examples() {
        assert_eq!(ControlId::Fader(0).to_string(), "fader.1");
        assert_eq!(ControlId::Fader(8).to_string(), "fader.9");
        assert_eq!(ControlId::Button(0x00).to_string(), "btn.rec.1");
        assert_eq!(ControlId::Button(0x08).to_string(), "btn.solo.1");
        assert_eq!(ControlId::Button(0x12).to_string(), "btn.mute.3");
        assert_eq!(ControlId::Button(0x18).to_string(), "btn.select.1");
        assert_eq!(ControlId::VPot(1).to_string(), "vpot.2");
        assert_eq!(ControlId::Button(0x21).to_string(), "vpot_push.2");
        assert_eq!(ControlId::Button(0x36).to_string(), "fkey.1");
        assert_eq!(ControlId::Button(0x3D).to_string(), "fkey.8");
        assert_eq!(ControlId::Button(0x5E).to_string(), "transport.play");
        assert_eq!(ControlId::Button(0x2F).to_string(), "btn.bank_right");
        assert_eq!(ControlId::Jog.to_string(), "jog");
    }

    #[test]
    fn every_control_round_trips() {
        let mut all: Vec<ControlId> = (0..=0x7F).map(ControlId::Button).collect();
        all.extend((0..9).map(ControlId::Fader));
        all.extend((0..8).map(ControlId::VPot));
        all.push(ControlId::Jog);
        for id in all {
            let text = id.to_string();
            assert_eq!(text.parse::<ControlId>(), Ok(id), "{text}");
        }
    }

    #[test]
    fn rejects_out_of_range() {
        assert!("fader.0".parse::<ControlId>().is_err());
        assert!("fader.10".parse::<ControlId>().is_err());
        assert!("btn.mute.9".parse::<ControlId>().is_err());
        assert!("btn.unknown".parse::<ControlId>().is_err());
        assert!("vpot.9".parse::<ControlId>().is_err());
    }

    #[test]
    fn serde_as_map_key() {
        let mut map = std::collections::BTreeMap::new();
        map.insert(ControlId::Fader(2), 1);
        map.insert(ControlId::Button(0x10), 2);
        let json = serde_json::to_string(&map).unwrap();
        assert_eq!(json, r#"{"fader.3":1,"btn.mute.1":2}"#);
        let back: std::collections::BTreeMap<ControlId, i32> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, map);
    }
}
