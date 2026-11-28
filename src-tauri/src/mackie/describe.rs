//! Human-readable descriptions of Mackie messages, for the MIDI log in the UI.

use super::decode::{decode, MackieEvent};
use super::encode::{
    seven_segment_to_char, FADER_MAX, LCD_LINE_LEN, LCD_STRIP_WIDTH, SEVEN_SEGMENT_DOT, SYSEX_CMD_LCD,
    SYSEX_CMD_LCD_COLORS,
};
use super::ids::{self, Button};

pub fn fader_name(index: u8) -> String {
    if index == ids::MASTER_FADER {
        "Master".into()
    } else {
        format!("Fader {}", index + 1)
    }
}

fn percent(value: u16) -> u32 {
    u32::from(value) * 100 / u32::from(FADER_MAX)
}

/// A message received from the X-Touch.
pub fn describe_in(msg: &[u8]) -> String {
    match decode(msg) {
        Some(event) => describe_event(&event),
        None => "empty message".into(),
    }
}

pub fn describe_event(event: &MackieEvent) -> String {
    match event {
        MackieEvent::Fader { index, value } => {
            format!("{} = {} ({} %)", fader_name(*index), value, percent(*value))
        }
        MackieEvent::FaderTouch { index, touched } => {
            format!("{} {}", fader_name(*index), if *touched { "touched" } else { "released" })
        }
        MackieEvent::Button { button, pressed } => {
            format!("{} {}", button.label(), if *pressed { "pressed" } else { "released" })
        }
        MackieEvent::VPot { index, delta } => format!("V-Pot {} {:+}", index + 1, delta),
        MackieEvent::Jog { delta } => format!("Jog {:+}", delta),
        MackieEvent::SysEx(bytes) => format!("SysEx ({} bytes)", bytes.len()),
        MackieEvent::Other(_) => "unhandled message".into(),
    }
}

/// A message sent to the X-Touch.
pub fn describe_out(msg: &[u8]) -> String {
    match msg {
        [0x90, note, velocity] => {
            let state = match velocity {
                0x00 => "off",
                0x01 => "blinking",
                _ => "on",
            };
            let name = Button::from_note(*note)
                .map(Button::label)
                .unwrap_or_else(|| format!("note 0x{note:02X}"));
            format!("LED {name} {state}")
        }
        [status @ 0xE0..=0xE8, lsb, msb] => {
            let value = u16::from(*lsb) | (u16::from(*msb) << 7);
            format!("Motor {} -> {} ({} %)", fader_name(status & 0x0F), value, percent(value))
        }
        [0xB0, cc @ 0x30..=0x37, value] => format!(
            "V-Pot ring {}: mode {}, position {}{}",
            cc - ids::CC_VPOT_RING_BASE + 1,
            (value >> 4) & 0x03,
            value & 0x0F,
            if value & 0x40 != 0 { ", center LED" } else { "" }
        ),
        [0xB0, cc @ 0x40..=0x4B, value] => {
            let c = seven_segment_to_char(*value);
            let dot = if value & SEVEN_SEGMENT_DOT != 0 { "." } else { "" };
            match *cc {
                ids::CC_ASSIGNMENT_LEFT => format!("Assignment left \"{c}{dot}\""),
                ids::CC_ASSIGNMENT_RIGHT => format!("Assignment right \"{c}{dot}\""),
                // 0x49 is digit 1 (leftmost) ... 0x40 is digit 10 (rightmost)
                _ => format!("Timecode digit {} \"{c}{dot}\"", ids::CC_TIMECODE_BASE + 10 - cc),
            }
        }
        [0xD0, value] => {
            let level = match value & 0x0F {
                0x0E => "overload ON".to_string(),
                0x0F => "overload OFF".to_string(),
                n => n.to_string(),
            };
            format!("Meter {} -> {}", (value >> 4) + 1, level)
        }
        [0xF0, 0x00, 0x00, 0x66, 0x14, SYSEX_CMD_LCD, offset, text @ .., 0xF7] => {
            let text = String::from_utf8_lossy(text);
            let line = if (*offset as usize) < LCD_LINE_LEN { "top" } else { "bottom" };
            let pos = *offset as usize % LCD_LINE_LEN;
            if pos == 0 && text.len() == LCD_LINE_LEN {
                format!("LCD {line} line \"{}\"", text.trim_end())
            } else if pos % LCD_STRIP_WIDTH == 0 && text.len() == LCD_STRIP_WIDTH {
                format!("LCD {line} ch {} \"{}\"", pos / LCD_STRIP_WIDTH + 1, text.trim_end())
            } else {
                format!("LCD {line} @{pos} \"{text}\"")
            }
        }
        [0xF0, 0x00, 0x00, 0x66, 0x14, SYSEX_CMD_LCD_COLORS, colors @ .., 0xF7] => {
            format!("LCD colors {colors:?}")
        }
        _ => "raw MIDI".into(),
    }
}

/// Bytes as hex (`90 5E 7F`).
pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&format!("{b:02X}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mackie::encode::{self, LcdLine, LedState};

    #[test]
    fn describes_inputs() {
        assert_eq!(describe_in(&[0x90, 0x5E, 0x7F]), "PLAY pressed");
        assert_eq!(describe_in(&[0x90, 0x70, 0x7F]), "Master touched");
        assert_eq!(describe_in(&[0xB0, 0x10, 0x41]), "V-Pot 1 -1");
        assert_eq!(describe_in(&[0xE0, 0x7F, 0x7F]), "Fader 1 = 16383 (100 %)");
    }

    #[test]
    fn describes_outputs() {
        assert_eq!(describe_out(&encode::led(0x10, LedState::On)), "LED MUTE 1 on");
        assert_eq!(describe_out(&encode::fader(8, 0)), "Motor Master -> 0 (0 %)");
        assert_eq!(describe_out(&encode::meter(1, 5)), "Meter 2 -> 5");
        assert_eq!(
            describe_out(&encode::lcd_strip(2, LcdLine::Bottom, "-6 dB")),
            "LCD bottom ch 3 \"-6 dB\""
        );
        assert_eq!(
            describe_out(&encode::lcd_line(LcdLine::Top, "Hello")),
            "LCD top line \"Hello\""
        );
        let tc = encode::timecode_display("8.");
        assert_eq!(describe_out(&tc[0]), "Timecode digit 1 \"8.\"");
        assert_eq!(describe_out(&tc[9]), "Timecode digit 10 \" \"");
        assert_eq!(describe_out(&encode::assignment_display("VM")[0]), "Assignment left \"V\"");
    }

    #[test]
    fn hex_formatting() {
        assert_eq!(hex(&[0x90, 0x05, 0x7F]), "90 05 7F");
        assert_eq!(hex(&[]), "");
    }
}
