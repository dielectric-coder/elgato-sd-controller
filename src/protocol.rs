//! Wire format of the Stream Deck Plus: input report parsing and output
//! packet construction. Everything here is pure and does no I/O.

pub const VENDOR_ID: u16 = 0x0fd9;
pub const PRODUCT_ID: u16 = 0x0084;

pub const KEY_COUNT: usize = 8;
pub const DIAL_COUNT: usize = 4;
/// Width and height of a key image, in pixels.
pub const KEY_IMAGE_SIZE: (u32, u32) = (120, 120);
/// Width and height of the touch strip, in pixels.
pub const LCD_SIZE: (u32, u32) = (800, 100);

/// Size of every output report carrying image data.
pub const PACKET_SIZE: usize = 1024;
/// Size of the brightness feature report.
pub const FEATURE_SIZE: usize = 32;

const KEY_HEADER: usize = 8;
const LCD_HEADER: usize = 16;

/// A position on the touch strip, in pixels from its top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: u16,
    pub y: u16,
}

/// A gesture on the touch strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touch {
    Short(Point),
    Long(Point),
    Drag { from: Point, to: Point },
}

/// One decoded input report: the raw state the device sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// Pressed state of every key.
    Keys([bool; KEY_COUNT]),
    /// Signed rotation steps of every dial since the last report.
    DialRotate([i8; DIAL_COUNT]),
    /// Pressed state of every dial.
    DialPush([bool; DIAL_COUNT]),
    Touch(Touch),
}

/// Decodes an input report. Returns `None` for reports that are too short or
/// of an unknown type.
pub fn parse_input(report: &[u8]) -> Option<Input> {
    if *report.first()? != 0x01 {
        return None;
    }
    match *report.get(1)? {
        0x00 => {
            let raw = report.get(4..4 + KEY_COUNT)?;
            let mut keys = [false; KEY_COUNT];
            for (key, &b) in keys.iter_mut().zip(raw) {
                *key = b != 0;
            }
            Some(Input::Keys(keys))
        }
        0x02 => {
            let le = |i: usize| Some(u16::from_le_bytes([*report.get(i)?, *report.get(i + 1)?]));
            let at = Point { x: le(6)?, y: le(8)? };
            let touch = match *report.get(4)? {
                0x01 => Touch::Short(at),
                0x02 => Touch::Long(at),
                0x03 => Touch::Drag { from: at, to: Point { x: le(10)?, y: le(12)? } },
                _ => return None,
            };
            Some(Input::Touch(touch))
        }
        0x03 => {
            let raw = report.get(5..5 + DIAL_COUNT)?;
            match *report.get(4)? {
                0x00 => {
                    let mut dials = [false; DIAL_COUNT];
                    for (dial, &b) in dials.iter_mut().zip(raw) {
                        *dial = b != 0;
                    }
                    Some(Input::DialPush(dials))
                }
                0x01 => {
                    let mut steps = [0i8; DIAL_COUNT];
                    for (step, &b) in steps.iter_mut().zip(raw) {
                        *step = b as i8;
                    }
                    Some(Input::DialRotate(steps))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// A single change, derived from successive [`Input`] reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    KeyDown(u8),
    KeyUp(u8),
    DialDown(u8),
    DialUp(u8),
    DialRotate { dial: u8, delta: i8 },
    Touch(Touch),
}

/// Remembers which keys and dials are held, to turn state reports into
/// press and release events.
#[derive(Debug, Clone, Default)]
pub struct InputState {
    keys: [bool; KEY_COUNT],
    dials: [bool; DIAL_COUNT],
}

impl InputState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn key_pressed(&self, key: u8) -> bool {
        self.keys.get(key as usize).copied().unwrap_or(false)
    }

    pub fn dial_pressed(&self, dial: u8) -> bool {
        self.dials.get(dial as usize).copied().unwrap_or(false)
    }

    /// Applies a report and returns the events it produced.
    pub fn update(&mut self, input: &Input) -> Vec<Event> {
        let mut events = Vec::new();
        match input {
            Input::Keys(keys) => {
                for (i, (old, &new)) in self.keys.iter_mut().zip(keys).enumerate() {
                    if *old != new {
                        *old = new;
                        events.push(if new { Event::KeyDown(i as u8) } else { Event::KeyUp(i as u8) });
                    }
                }
            }
            Input::DialPush(dials) => {
                for (i, (old, &new)) in self.dials.iter_mut().zip(dials).enumerate() {
                    if *old != new {
                        *old = new;
                        events.push(if new { Event::DialDown(i as u8) } else { Event::DialUp(i as u8) });
                    }
                }
            }
            Input::DialRotate(steps) => {
                for (i, &delta) in steps.iter().enumerate() {
                    if delta != 0 {
                        events.push(Event::DialRotate { dial: i as u8, delta });
                    }
                }
            }
            Input::Touch(touch) => events.push(Event::Touch(*touch)),
        }
        events
    }
}

/// Splits a JPEG into the output reports that set the image of `key`.
pub fn key_image_packets(key: u8, jpeg: &[u8]) -> Vec<[u8; PACKET_SIZE]> {
    let chunks = jpeg.chunks(PACKET_SIZE - KEY_HEADER);
    let count = chunks.len();
    chunks
        .enumerate()
        .map(|(page, chunk)| {
            let mut packet = [0u8; PACKET_SIZE];
            packet[0] = 0x02;
            packet[1] = 0x07;
            packet[2] = key;
            packet[3] = (page + 1 == count) as u8;
            packet[4..6].copy_from_slice(&(chunk.len() as u16).to_le_bytes());
            packet[6..8].copy_from_slice(&(page as u16).to_le_bytes());
            packet[KEY_HEADER..KEY_HEADER + chunk.len()].copy_from_slice(chunk);
            packet
        })
        .collect()
}

/// Splits a JPEG into the output reports that draw it on the touch strip, in
/// the `width`×`height` rectangle whose top-left corner is at (`x`, `y`).
pub fn lcd_image_packets(x: u16, y: u16, width: u16, height: u16, jpeg: &[u8]) -> Vec<[u8; PACKET_SIZE]> {
    let chunks = jpeg.chunks(PACKET_SIZE - LCD_HEADER);
    let count = chunks.len();
    chunks
        .enumerate()
        .map(|(page, chunk)| {
            let mut packet = [0u8; PACKET_SIZE];
            packet[0] = 0x02;
            packet[1] = 0x0c;
            packet[2..4].copy_from_slice(&x.to_le_bytes());
            packet[4..6].copy_from_slice(&y.to_le_bytes());
            packet[6..8].copy_from_slice(&width.to_le_bytes());
            packet[8..10].copy_from_slice(&height.to_le_bytes());
            packet[10] = (page + 1 == count) as u8;
            packet[11..13].copy_from_slice(&(page as u16).to_le_bytes());
            packet[13..15].copy_from_slice(&(chunk.len() as u16).to_le_bytes());
            packet[LCD_HEADER..LCD_HEADER + chunk.len()].copy_from_slice(chunk);
            packet
        })
        .collect()
}

/// Builds the output report that ends any image transfer the device is in
/// the middle of: an image packet with no command and no data. Sent before
/// anything else, it drops pages left over from a writer that stopped
/// mid-image, so the next image starts clean.
pub fn image_stream_reset() -> [u8; PACKET_SIZE] {
    let mut packet = [0u8; PACKET_SIZE];
    packet[0] = 0x02;
    packet
}

/// Builds the feature report that resets the device: it blanks the keys
/// and the touch strip.
pub fn reset_report() -> [u8; FEATURE_SIZE] {
    let mut report = [0u8; FEATURE_SIZE];
    report[0] = 0x03;
    report[1] = 0x02;
    report
}

/// Builds the feature report that sets the brightness. Values above 100 are
/// clamped.
pub fn brightness_report(percent: u8) -> [u8; FEATURE_SIZE] {
    let mut report = [0u8; FEATURE_SIZE];
    report[0] = 0x03;
    report[1] = 0x08;
    report[2] = percent.min(100);
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(bytes: &[u8]) -> Vec<u8> {
        let mut r = bytes.to_vec();
        r.resize(512, 0);
        r
    }

    #[test]
    fn parses_keys() {
        let r = report(&[0x01, 0x00, 0x08, 0x00, 0, 1, 0, 0, 0, 0, 0, 1]);
        let mut expected = [false; KEY_COUNT];
        expected[1] = true;
        expected[7] = true;
        assert_eq!(parse_input(&r), Some(Input::Keys(expected)));
    }

    #[test]
    fn parses_dial_rotation_as_signed() {
        let r = report(&[0x01, 0x03, 0x05, 0x00, 0x01, 0xfe, 0, 3, 0]);
        assert_eq!(parse_input(&r), Some(Input::DialRotate([-2, 0, 3, 0])));
    }

    #[test]
    fn parses_dial_push() {
        let r = report(&[0x01, 0x03, 0x05, 0x00, 0x00, 0, 1, 0, 0]);
        assert_eq!(parse_input(&r), Some(Input::DialPush([false, true, false, false])));
    }

    // Both touch reports below were captured from a real device.
    #[test]
    fn parses_captured_drag() {
        let r = report(&[0x01, 0x02, 0x0e, 0x00, 0x03, 0x00, 0x6c, 0x00, 0x0d, 0x00, 0x90, 0x00, 0x23, 0x00]);
        let expected = Touch::Drag { from: Point { x: 108, y: 13 }, to: Point { x: 144, y: 35 } };
        assert_eq!(parse_input(&r), Some(Input::Touch(expected)));
    }

    #[test]
    fn parses_captured_short_tap() {
        let r = report(&[0x01, 0x02, 0x0e, 0x00, 0x01, 0x01, 0x38, 0x00, 0x35, 0x00, 0x00, 0x00, 0x00, 0x00]);
        assert_eq!(parse_input(&r), Some(Input::Touch(Touch::Short(Point { x: 56, y: 53 }))));
    }

    #[test]
    fn rejects_short_or_unknown_reports() {
        assert_eq!(parse_input(&[]), None);
        assert_eq!(parse_input(&[0x01, 0x00, 0x08]), None);
        assert_eq!(parse_input(&report(&[0x02, 0x00])), None);
        assert_eq!(parse_input(&report(&[0x01, 0x09])), None);
    }

    #[test]
    fn state_turns_reports_into_events() {
        let mut state = InputState::new();
        let mut keys = [false; KEY_COUNT];
        keys[2] = true;
        assert_eq!(state.update(&Input::Keys(keys)), vec![Event::KeyDown(2)]);
        assert!(state.key_pressed(2));
        assert_eq!(state.update(&Input::Keys(keys)), vec![]);
        keys[2] = false;
        keys[5] = true;
        assert_eq!(state.update(&Input::Keys(keys)), vec![Event::KeyUp(2), Event::KeyDown(5)]);

        assert_eq!(
            state.update(&Input::DialPush([false, false, false, true])),
            vec![Event::DialDown(3)]
        );
        assert_eq!(state.update(&Input::DialPush([false; 4])), vec![Event::DialUp(3)]);
        assert_eq!(
            state.update(&Input::DialRotate([0, -1, 0, 4])),
            vec![Event::DialRotate { dial: 1, delta: -1 }, Event::DialRotate { dial: 3, delta: 4 }]
        );
    }

    #[test]
    fn key_image_is_paged() {
        let jpeg: Vec<u8> = (0..4506u32).map(|i| i as u8).collect();
        let packets = key_image_packets(3, &jpeg);
        assert_eq!(packets.len(), 5);
        for (page, p) in packets.iter().enumerate() {
            assert_eq!(&p[..3], &[0x02, 0x07, 3]);
            assert_eq!(p[3], (page == 4) as u8);
            assert_eq!(u16::from_le_bytes([p[6], p[7]]), page as u16);
        }
        assert_eq!(u16::from_le_bytes([packets[0][4], packets[0][5]]), 1016);
        assert_eq!(u16::from_le_bytes([packets[4][4], packets[4][5]]), 442);
        let rebuilt: Vec<u8> = packets
            .iter()
            .flat_map(|p| p[8..8 + u16::from_le_bytes([p[4], p[5]]) as usize].to_vec())
            .collect();
        assert_eq!(rebuilt, jpeg);
    }

    #[test]
    fn lcd_image_is_paged() {
        let jpeg = vec![0xabu8; 9595];
        let packets = lcd_image_packets(200, 0, 800, 100, &jpeg);
        assert_eq!(packets.len(), 10);
        let first = &packets[0];
        assert_eq!(&first[..2], &[0x02, 0x0c]);
        assert_eq!(u16::from_le_bytes([first[2], first[3]]), 200);
        assert_eq!(u16::from_le_bytes([first[6], first[7]]), 800);
        assert_eq!(u16::from_le_bytes([first[8], first[9]]), 100);
        assert_eq!(first[10], 0);
        assert_eq!(u16::from_le_bytes([first[13], first[14]]), 1008);
        let last = &packets[9];
        assert_eq!(last[10], 1);
        assert_eq!(u16::from_le_bytes([last[11], last[12]]), 9);
        assert_eq!(u16::from_le_bytes([last[13], last[14]]), 9595 - 9 * 1008);
    }

    #[test]
    fn exact_multiple_has_no_empty_packet() {
        assert_eq!(key_image_packets(0, &vec![0u8; 2032]).len(), 2);
        assert!(key_image_packets(0, &[]).is_empty());
    }

    #[test]
    fn reset_reports() {
        let stream = image_stream_reset();
        assert_eq!(stream[0], 0x02);
        assert!(stream[1..].iter().all(|&b| b == 0));
        let reset = reset_report();
        assert_eq!(&reset[..2], &[0x03, 0x02]);
        assert!(reset[2..].iter().all(|&b| b == 0));
    }

    #[test]
    fn brightness_is_clamped() {
        assert_eq!(&brightness_report(70)[..3], &[0x03, 0x08, 70]);
        assert_eq!(brightness_report(250)[2], 100);
    }
}
