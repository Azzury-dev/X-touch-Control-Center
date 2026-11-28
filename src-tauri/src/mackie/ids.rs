//! Table of the Mackie Control notes / CCs the X-Touch uses (MIDI channel 1).
//!
//! Every button sends a Note On: velocity 127 on press, 0 on release. A button's
//! LED is driven by sending a Note On back on the same note (see
//! [`super::encode::led`]).

/// Number of channel strips on the X-Touch.
pub const NUM_STRIPS: u8 = 8;
/// Number of motorized faders: 8 channels + master.
pub const NUM_FADERS: u8 = 9;
/// 0-based index of the master fader.
pub const MASTER_FADER: u8 = 8;

// --- Rows of 8 buttons (channel 1 = base, channel 8 = base + 7) ----------------

pub const REC_BASE: u8 = 0x00;
pub const SOLO_BASE: u8 = 0x08;
pub const MUTE_BASE: u8 = 0x10;
pub const SELECT_BASE: u8 = 0x18;
pub const VPOT_PUSH_BASE: u8 = 0x20;
pub const FKEY_BASE: u8 = 0x36;

// --- Navigation ----------------------------------------------------------------

pub const BANK_LEFT: u8 = 0x2E;
pub const BANK_RIGHT: u8 = 0x2F;
pub const CHANNEL_LEFT: u8 = 0x30;
pub const CHANNEL_RIGHT: u8 = 0x31;

// --- Transport -----------------------------------------------------------------

pub const REWIND: u8 = 0x5B;
pub const FAST_FORWARD: u8 = 0x5C;
pub const STOP: u8 = 0x5D;
pub const PLAY: u8 = 0x5E;
pub const RECORD: u8 = 0x5F;

// --- Fader touch ---------------------------------------------------------------

/// Fader 1 touch is 0x68 ... master is 0x70. Velocity 127 means touched, 0 released.
/// These are not buttons: they have no LED.
pub const FADER_TOUCH_BASE: u8 = 0x68;
pub const FADER_TOUCH_LAST: u8 = 0x70;

// --- Control Change ------------------------------------------------------------

/// V-Pot rotation: CC 0x10-0x17, relative value (see `decode::decode_relative`).
pub const CC_VPOT_BASE: u8 = 0x10;
/// V-Pot LED ring: CC 0x30-0x37 (see `encode::vpot_ring`).
pub const CC_VPOT_RING_BASE: u8 = 0x30;
/// Jog wheel: CC 0x3C, same relative encoding as the V-Pots.
pub const CC_JOG: u8 = 0x3C;

// --- Seven-segment main display ------------------------------------------------

/// Timecode (10 digits): CC 0x40 is the rightmost digit ... 0x49 the leftmost.
pub const CC_TIMECODE_BASE: u8 = 0x40;
/// The "assignment" display (2 digits, left of the timecode).
pub const CC_ASSIGNMENT_RIGHT: u8 = 0x4A;
pub const CC_ASSIGNMENT_LEFT: u8 = 0x4B;

// --- Indicator LEDs without a button -------------------------------------------

pub const SMPTE_LED: u8 = 0x71;
pub const BEATS_LED: u8 = 0x72;
pub const RUDE_SOLO_LED: u8 = 0x73;

/// Every note that has an LED: the REC/SOLO/MUTE/SELECT rows, the buttons of the
/// right-hand section and the SMPTE/BEATS/RUDE SOLO indicators.
/// Excluded (verified on the hardware): V-Pot pushes (the ring is driven
/// separately), NAME/VALUE and SMPTE/BEATS (their state goes through the 0x71/0x72
/// indicators), foot switches and fader touch.
pub fn led_notes() -> impl Iterator<Item = u8> {
    (0x00..=0x1F).chain(0x28..=0x33).chain(0x36..=0x65).chain(SMPTE_LED..=RUDE_SOLO_LED)
}

/// SysEx of the Mackie handshake between host and surface: identity request (00),
/// connection (01-04), version (13 / 14). These must keep flowing between Live and
/// the surface even while another profile is active, otherwise Live may consider
/// the surface gone.
pub fn is_handshake(msg: &[u8]) -> bool {
    matches!(msg, [0xF0, 0x00, 0x00, 0x66, 0x14, cmd, ..] if matches!(cmd, 0x00..=0x04 | 0x13 | 0x14))
}

/// SysEx with which a host reconfigures the surface itself: transport button click
/// (0A), screen saver (0B), faders without touch (0C), touch sensitivity (0E),
/// **go offline** (0F, the surface stops sending anything) and reset (63).
/// They would affect the surface for every profile, so they are never relayed from Live.
pub fn is_surface_config(msg: &[u8]) -> bool {
    matches!(msg, [0xF0, 0x00, 0x00, 0x66, 0x14, cmd, ..] if matches!(cmd, 0x0A..=0x0F | 0x63))
}

/// Human-readable name of an [`is_surface_config`] command, for the log.
pub fn surface_config_name(msg: &[u8]) -> &'static str {
    match msg.get(5) {
        Some(0x0A) => "transport button click",
        Some(0x0B) => "screen saver",
        Some(0x0C) => "faders without touch",
        Some(0x0E) => "touch sensitivity",
        Some(0x0F) => "go offline",
        Some(0x63) => "surface reset",
        _ => "surface setting",
    }
}

/// A button on the surface. Channel and F-key indices are 0-based (0-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Rec(u8),
    Solo(u8),
    Mute(u8),
    Select(u8),
    VPotPush(u8),
    FKey(u8),
    BankLeft,
    BankRight,
    ChannelLeft,
    ChannelRight,
    Rewind,
    FastForward,
    Stop,
    Play,
    Record,
    /// Any other Mackie button (assign, automation, cursors, ...), identified by its note.
    Other(u8),
}

impl Button {
    /// The button a note stands for. `None` for fader touch notes (0x68-0x70) and
    /// values outside the MIDI range.
    pub fn from_note(note: u8) -> Option<Button> {
        let button = match note {
            0x00..=0x07 => Button::Rec(note - REC_BASE),
            0x08..=0x0F => Button::Solo(note - SOLO_BASE),
            0x10..=0x17 => Button::Mute(note - MUTE_BASE),
            0x18..=0x1F => Button::Select(note - SELECT_BASE),
            0x20..=0x27 => Button::VPotPush(note - VPOT_PUSH_BASE),
            0x36..=0x3D => Button::FKey(note - FKEY_BASE),
            BANK_LEFT => Button::BankLeft,
            BANK_RIGHT => Button::BankRight,
            CHANNEL_LEFT => Button::ChannelLeft,
            CHANNEL_RIGHT => Button::ChannelRight,
            REWIND => Button::Rewind,
            FAST_FORWARD => Button::FastForward,
            STOP => Button::Stop,
            PLAY => Button::Play,
            RECORD => Button::Record,
            FADER_TOUCH_BASE..=FADER_TOUCH_LAST => return None,
            0x80..=0xFF => return None,
            _ => Button::Other(note),
        };
        Some(button)
    }

    /// MIDI note of the button (also used to drive its LED).
    pub fn note(self) -> u8 {
        match self {
            Button::Rec(i) => REC_BASE + (i & 0x07),
            Button::Solo(i) => SOLO_BASE + (i & 0x07),
            Button::Mute(i) => MUTE_BASE + (i & 0x07),
            Button::Select(i) => SELECT_BASE + (i & 0x07),
            Button::VPotPush(i) => VPOT_PUSH_BASE + (i & 0x07),
            Button::FKey(i) => FKEY_BASE + (i & 0x07),
            Button::BankLeft => BANK_LEFT,
            Button::BankRight => BANK_RIGHT,
            Button::ChannelLeft => CHANNEL_LEFT,
            Button::ChannelRight => CHANNEL_RIGHT,
            Button::Rewind => REWIND,
            Button::FastForward => FAST_FORWARD,
            Button::Stop => STOP,
            Button::Play => PLAY,
            Button::Record => RECORD,
            Button::Other(note) => note & 0x7F,
        }
    }

    /// Human-readable name (indices shown 1-based).
    pub fn label(self) -> String {
        match self {
            Button::Rec(i) => format!("REC {}", i + 1),
            Button::Solo(i) => format!("SOLO {}", i + 1),
            Button::Mute(i) => format!("MUTE {}", i + 1),
            Button::Select(i) => format!("SELECT {}", i + 1),
            Button::VPotPush(i) => format!("V-Pot push {}", i + 1),
            Button::FKey(i) => format!("F{}", i + 1),
            Button::BankLeft => "BANK ◀".into(),
            Button::BankRight => "BANK ▶".into(),
            Button::ChannelLeft => "CHANNEL ◀".into(),
            Button::ChannelRight => "CHANNEL ▶".into(),
            Button::Rewind => "REW".into(),
            Button::FastForward => "FF".into(),
            Button::Stop => "STOP".into(),
            Button::Play => "PLAY".into(),
            Button::Record => "REC (transport)".into(),
            Button::Other(note) => mcu_note_name(note)
                .map(str::to_string)
                .unwrap_or_else(|| format!("Note 0x{note:02X}")),
        }
    }
}

/// Names of the other notes in the Mackie Control spec (for the log).
/// The X-Touch's silkscreen sometimes differs, but the notes are the same.
pub fn mcu_note_name(note: u8) -> Option<&'static str> {
    Some(match note {
        0x28 => "ASSIGN TRACK",
        0x29 => "ASSIGN SEND",
        0x2A => "ASSIGN PAN",
        0x2B => "ASSIGN PLUG-IN",
        0x2C => "ASSIGN EQ",
        0x2D => "ASSIGN INST",
        0x32 => "FLIP",
        0x33 => "GLOBAL VIEW",
        0x34 => "NAME/VALUE",
        0x35 => "SMPTE/BEATS",
        0x3E => "MIDI TRACKS",
        0x3F => "INPUTS",
        0x40 => "AUDIO TRACKS",
        0x41 => "AUDIO INST",
        0x42 => "AUX",
        0x43 => "BUSES",
        0x44 => "OUTPUTS",
        0x45 => "USER",
        0x46 => "SHIFT",
        0x47 => "OPTION",
        0x48 => "CONTROL",
        0x49 => "ALT",
        0x4A => "READ/OFF",
        0x4B => "WRITE",
        0x4C => "TRIM",
        0x4D => "TOUCH",
        0x4E => "LATCH",
        0x4F => "GROUP",
        0x50 => "SAVE",
        0x51 => "UNDO",
        0x52 => "CANCEL",
        0x53 => "ENTER",
        0x54 => "MARKER",
        0x55 => "NUDGE",
        0x56 => "CYCLE",
        0x57 => "DROP",
        0x58 => "REPLACE",
        0x59 => "CLICK",
        0x5A => "SOLO (global)",
        0x60 => "UP",
        0x61 => "DOWN",
        0x62 => "LEFT",
        0x63 => "RIGHT",
        0x64 => "ZOOM",
        0x65 => "SCRUB",
        0x66 => "USER SWITCH A",
        0x67 => "USER SWITCH B",
        0x71 => "SMPTE LED",
        0x72 => "BEATS LED",
        0x73 => "RUDE SOLO LED",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_map_to_spec_notes() {
        assert_eq!(Button::Rec(0).note(), 0x00);
        assert_eq!(Button::Rec(7).note(), 0x07);
        assert_eq!(Button::Solo(0).note(), 0x08);
        assert_eq!(Button::Mute(0).note(), 0x10);
        assert_eq!(Button::Select(7).note(), 0x1F);
        assert_eq!(Button::VPotPush(0).note(), 0x20);
        assert_eq!(Button::FKey(0).note(), 0x36);
        assert_eq!(Button::FKey(7).note(), 0x3D);
    }

    #[test]
    fn named_buttons_map_to_spec_notes() {
        assert_eq!(Button::BankLeft.note(), 0x2E);
        assert_eq!(Button::BankRight.note(), 0x2F);
        assert_eq!(Button::ChannelLeft.note(), 0x30);
        assert_eq!(Button::ChannelRight.note(), 0x31);
        assert_eq!(Button::Rewind.note(), 0x5B);
        assert_eq!(Button::FastForward.note(), 0x5C);
        assert_eq!(Button::Stop.note(), 0x5D);
        assert_eq!(Button::Play.note(), 0x5E);
        assert_eq!(Button::Record.note(), 0x5F);
    }

    #[test]
    fn every_button_note_round_trips() {
        for note in 0x00..=0x7Fu8 {
            match Button::from_note(note) {
                Some(button) => assert_eq!(button.note(), note, "note 0x{note:02X}"),
                None => assert!(
                    (FADER_TOUCH_BASE..=FADER_TOUCH_LAST).contains(&note),
                    "note 0x{note:02X} should be a button"
                ),
            }
        }
    }

    #[test]
    fn fader_touch_notes_are_not_buttons() {
        for note in FADER_TOUCH_BASE..=FADER_TOUCH_LAST {
            assert_eq!(Button::from_note(note), None);
        }
    }

    #[test]
    fn led_notes_cover_every_lit_button() {
        let notes: Vec<u8> = led_notes().collect();
        assert_eq!(notes.len(), 32 + 60 + 3);
        // F1-F8, the row under the F keys, modify, automation, utility, transport, encoder assign, indicators
        for note in [0x36, 0x3E, 0x45, 0x46, 0x4A, 0x50, 0x54, 0x5F, 0x28, 0x33, 0x71, 0x72] {
            assert!(notes.contains(&note), "0x{note:02X} is missing");
        }
        for note in [0x20, 0x27, 0x34, 0x35, 0x66, 0x67, 0x68, 0x70] {
            assert!(!notes.contains(&note), "0x{note:02X} has no LED");
        }
    }

    #[test]
    fn handshake_sysex() {
        assert!(is_handshake(&[0xF0, 0x00, 0x00, 0x66, 0x14, 0x00, 0xF7]), "identity request");
        assert!(is_handshake(&[0xF0, 0x00, 0x00, 0x66, 0x14, 0x14, 0x31, 0xF7]), "version reply");
        assert!(!is_handshake(&[0xF0, 0x00, 0x00, 0x66, 0x14, 0x12, 0x00, 0x41, 0xF7]), "LCD text");
        assert!(!is_handshake(&[0xF0, 0x00, 0x00, 0x66, 0x14, 0x62, 0xF7]), "all off: not outside the relay");
        assert!(!is_handshake(&[0x90, 0x00, 0x7F]));
    }

    #[test]
    fn surface_config_sysex_is_never_relayed() {
        let offline = [0xF0, 0x00, 0x00, 0x66, 0x14, 0x0F, 0x7F, 0xF7];
        assert!(is_surface_config(&offline));
        assert_eq!(surface_config_name(&offline), "go offline");
        assert!(is_surface_config(&[0xF0, 0x00, 0x00, 0x66, 0x14, 0x63, 0xF7]));
        assert!(!is_surface_config(&[0xF0, 0x00, 0x00, 0x66, 0x14, 0x12, 0x00, 0x41, 0xF7]), "LCD text: relayed");
        assert!(!is_surface_config(&[0xF0, 0x00, 0x00, 0x66, 0x14, 0x00, 0xF7]), "identity request: relayed");
    }

    #[test]
    fn labels_are_one_based() {
        assert_eq!(Button::Mute(0).label(), "MUTE 1");
        assert_eq!(Button::FKey(2).label(), "F3");
        assert_eq!(Button::Other(0x46).label(), "SHIFT");
        assert_eq!(Button::Other(0x74).label(), "Note 0x74");
    }
}
