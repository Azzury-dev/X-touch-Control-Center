//! Decoding of the messages the X-Touch sends (MC mode).

use super::ids::{self, Button};

/// A surface event, decoded from a raw MIDI message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MackieEvent {
    /// Fader moved. `index` 0-7 are channels, 8 is the master. `value` is 14-bit (0-16383).
    Fader { index: u8, value: u16 },
    /// Fader cap touched / released (capacitive sensor).
    FaderTouch { index: u8, touched: bool },
    /// Button pressed / released.
    Button { button: Button, pressed: bool },
    /// V-Pot rotation: `delta` > 0 is clockwise, < 0 counter-clockwise, in steps.
    VPot { index: u8, delta: i8 },
    /// Jog wheel (same relative encoding as the V-Pots).
    Jog { delta: i8 },
    /// A received SysEx (identity reply, etc.), kept as is.
    SysEx(Vec<u8>),
    /// A valid but unhandled message, kept as is (for the log and the Ableton relay).
    Other(Vec<u8>),
}

/// Decodes a complete MIDI message. `None` only for an empty message.
pub fn decode(msg: &[u8]) -> Option<MackieEvent> {
    let (&status, data) = msg.split_first()?;

    let event = match (status, data) {
        // Faders: Pitch Bend on channels 1-9 (E0-E8). Data is LSB then MSB, 7 bits each.
        (0xE0..=0xE8, [lsb, msb, ..]) => MackieEvent::Fader {
            index: status & 0x0F,
            value: u16::from(lsb & 0x7F) | (u16::from(msb & 0x7F) << 7),
        },

        // Buttons and fader touch: Note On on channel 1. Velocity 0 means released.
        (0x90, [note, velocity, ..]) => note_event(*note, *velocity > 0, msg),
        // Some surfaces send a real Note Off on release: same meaning.
        (0x80, [note, _, ..]) => note_event(*note, false, msg),

        (0xB0, [cc, value, ..]) => match *cc {
            0x10..=0x17 => MackieEvent::VPot {
                index: cc - ids::CC_VPOT_BASE,
                delta: decode_relative(*value),
            },
            ids::CC_JOG => MackieEvent::Jog { delta: decode_relative(*value) },
            _ => MackieEvent::Other(msg.to_vec()),
        },

        (0xF0, _) => MackieEvent::SysEx(msg.to_vec()),

        _ => MackieEvent::Other(msg.to_vec()),
    };
    Some(event)
}

fn note_event(note: u8, on: bool, msg: &[u8]) -> MackieEvent {
    if (ids::FADER_TOUCH_BASE..=ids::FADER_TOUCH_LAST).contains(&note) {
        return MackieEvent::FaderTouch { index: note - ids::FADER_TOUCH_BASE, touched: on };
    }
    match Button::from_note(note) {
        Some(button) => MackieEvent::Button { button, pressed: on },
        None => MackieEvent::Other(msg.to_vec()),
    }
}

/// Mackie relative value (V-Pots, jog): bit 6 is the direction (0 clockwise,
/// 1 counter-clockwise), bits 0-5 the number of steps.
/// `0x01`-`0x0F` means +1..+15, `0x41`-`0x4F` means -1..-15.
pub fn decode_relative(value: u8) -> i8 {
    let steps = (value & 0x3F) as i8;
    if value & 0x40 != 0 {
        -steps
    } else {
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_message_is_none() {
        assert_eq!(decode(&[]), None);
    }

    #[test]
    fn fader_pitch_bend_14_bits() {
        assert_eq!(decode(&[0xE0, 0x00, 0x00]), Some(MackieEvent::Fader { index: 0, value: 0 }));
        assert_eq!(decode(&[0xE3, 0x00, 0x40]), Some(MackieEvent::Fader { index: 3, value: 8192 }));
        assert_eq!(
            decode(&[0xE8, 0x7F, 0x7F]),
            Some(MackieEvent::Fader { index: 8, value: 16383 })
        );
        // LSB matters
        assert_eq!(decode(&[0xE1, 0x05, 0x01]), Some(MackieEvent::Fader { index: 1, value: 133 }));
    }

    #[test]
    fn pitch_bend_beyond_channel_9_is_not_a_fader() {
        assert!(matches!(decode(&[0xE9, 0x00, 0x40]), Some(MackieEvent::Other(_))));
    }

    #[test]
    fn fader_touch() {
        assert_eq!(
            decode(&[0x90, 0x68, 0x7F]),
            Some(MackieEvent::FaderTouch { index: 0, touched: true })
        );
        assert_eq!(
            decode(&[0x90, 0x70, 0x00]),
            Some(MackieEvent::FaderTouch { index: 8, touched: false })
        );
    }

    #[test]
    fn buttons_press_release() {
        assert_eq!(
            decode(&[0x90, 0x10, 0x7F]),
            Some(MackieEvent::Button { button: Button::Mute(0), pressed: true })
        );
        assert_eq!(
            decode(&[0x90, 0x5E, 0x00]),
            Some(MackieEvent::Button { button: Button::Play, pressed: false })
        );
        assert_eq!(
            decode(&[0x80, 0x36, 0x40]),
            Some(MackieEvent::Button { button: Button::FKey(0), pressed: false })
        );
    }

    #[test]
    fn vpot_relative_rotation() {
        assert_eq!(decode(&[0xB0, 0x10, 0x01]), Some(MackieEvent::VPot { index: 0, delta: 1 }));
        assert_eq!(decode(&[0xB0, 0x17, 0x0F]), Some(MackieEvent::VPot { index: 7, delta: 15 }));
        assert_eq!(decode(&[0xB0, 0x12, 0x41]), Some(MackieEvent::VPot { index: 2, delta: -1 }));
        assert_eq!(decode(&[0xB0, 0x12, 0x4F]), Some(MackieEvent::VPot { index: 2, delta: -15 }));
    }

    #[test]
    fn jog_wheel() {
        assert_eq!(decode(&[0xB0, 0x3C, 0x41]), Some(MackieEvent::Jog { delta: -1 }));
        assert_eq!(decode(&[0xB0, 0x3C, 0x03]), Some(MackieEvent::Jog { delta: 3 }));
    }

    #[test]
    fn relative_values() {
        assert_eq!(decode_relative(0x00), 0);
        assert_eq!(decode_relative(0x01), 1);
        assert_eq!(decode_relative(0x0F), 15);
        assert_eq!(decode_relative(0x41), -1);
        assert_eq!(decode_relative(0x4F), -15);
    }

    #[test]
    fn sysex_and_unknown_are_kept() {
        let sysex = [0xF0, 0x00, 0x00, 0x66, 0x14, 0x01, 0xF7];
        assert_eq!(decode(&sysex), Some(MackieEvent::SysEx(sysex.to_vec())));
        assert_eq!(decode(&[0xB0, 0x50, 0x01]), Some(MackieEvent::Other(vec![0xB0, 0x50, 0x01])));
        assert_eq!(decode(&[0xC0, 0x05]), Some(MackieEvent::Other(vec![0xC0, 0x05])));
    }
}
