//! Drawing of the keys and of the touch strip.

use std::path::{Path, PathBuf};
use std::process::Command;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, point};
use elgato_sd_controller::{DIAL_COUNT, KEY_COUNT, StreamDeckPlus};
use image::{DynamicImage, Rgb, RgbImage};

use crate::worker::RigState;

type Colour = [u8; 3];

const BLACK: Colour = [0, 0, 0];
const WHITE: Colour = [255, 255, 255];
const GREY: Colour = [150, 150, 150];
const DARK: Colour = [45, 45, 50];
const AMBER: Colour = [255, 190, 40];
const GREEN: Colour = [60, 200, 90];
const RED: Colour = [230, 60, 50];
const KEY_IDLE: Colour = [30, 34, 48];
/// Outline of a key whose setting is in use.
const KEY_ACTIVE: Colour = [30, 110, 200];
/// Thickness of that outline, and its distance from the edge of the key.
const OUTLINE: u32 = 5;
const OUTLINE_INSET: u32 = 3;
/// Radius of the outline's outer corners.
const OUTLINE_RADIUS: f32 = 16.0;
const KEY_DISABLED: Colour = [16, 17, 22];
const DIM: Colour = [85, 85, 92];

/// Width of the touch strip zone above each dial.
const ZONE_WIDTH: u32 = 200;
const ZONE_HEIGHT: u32 = 100;
const KEY_SIZE: u32 = 120;

/// One mode on a key.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyLine {
    pub label: String,
    /// False for a mode that cannot be selected: it is drawn dimmed.
    pub enabled: bool,
    /// True for the mode a press on the key selects or last selected.
    pub selected: bool,
}

/// What a key shows: its modes, one over the other. A key with no line is
/// left blank.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct KeyFace {
    pub lines: Vec<KeyLine>,
    /// True when the rig is in one of the key's modes.
    pub active: bool,
}

/// Everything the display depends on.
pub struct View<'a> {
    pub rig: &'a RigState,
    pub addr: &'a str,
    /// Tuning step in Hz.
    pub step: u64,
    /// Name of the current mode, as shown over the frequency.
    pub mode_label: &'a str,
    /// Whether the fourth dial sets the squelch rather than the RF gain:
    /// its zone shows the one the dial sets.
    pub squelch_dial: bool,
    pub keys: [KeyFace; KEY_COUNT],
}

pub struct Ui {
    font: FontVec,
    shown_keys: [Option<KeyFace>; KEY_COUNT],
    shown_zones: [Option<String>; DIAL_COUNT],
}

impl Ui {
    /// Loads the font from `path`, or the system's bold sans-serif font.
    pub fn new(path: Option<&Path>) -> Result<Self, String> {
        let path = match path {
            Some(p) => p.to_path_buf(),
            None => system_font().ok_or("no system font found (is fontconfig installed?); pass one with --font")?,
        };
        let data = std::fs::read(&path).map_err(|e| format!("cannot read font {}: {e}", path.display()))?;
        let font = FontVec::try_from_vec(data).map_err(|e| format!("cannot use font {}: {e}", path.display()))?;
        Ok(Self { font, shown_keys: Default::default(), shown_zones: Default::default() })
    }

    /// Sends to the device whatever changed since the last call.
    pub fn draw(&mut self, deck: &mut StreamDeckPlus, view: &View) -> elgato_sd_controller::Result<()> {
        for (key, face) in view.keys.iter().enumerate() {
            if self.shown_keys[key].as_ref() != Some(face) {
                let image = self.key_image(face);
                deck.set_key_image(key as u8, &DynamicImage::ImageRgb8(image))?;
                self.shown_keys[key] = Some(face.clone());
            }
        }
        for zone in 0..DIAL_COUNT {
            let content = zone_content(zone, view);
            if self.shown_zones[zone].as_ref() != Some(&content) {
                let image = self.zone_image(zone, view);
                deck.set_lcd_region_image(zone as u16 * ZONE_WIDTH as u16, 0, &DynamicImage::ImageRgb8(image))?;
                self.shown_zones[zone] = Some(content);
            }
        }
        Ok(())
    }

    fn key_image(&self, face: &KeyFace) -> RgbImage {
        let usable = face.lines.iter().any(|line| line.enabled);
        let (background, other) = if usable { (KEY_IDLE, GREY) } else { (KEY_DISABLED, DIM) };
        let mut img = RgbImage::from_pixel(KEY_SIZE, KEY_SIZE, Rgb(background));
        if usable && face.active {
            outline(&mut img, OUTLINE_INSET, OUTLINE, OUTLINE_RADIUS, KEY_ACTIVE);
        }
        let row = KEY_SIZE as f32 / (face.lines.len() + 1) as f32;
        for (i, line) in face.lines.iter().enumerate() {
            let colour = match (line.enabled, line.selected) {
                (false, _) => DIM,
                (true, true) => WHITE,
                (true, false) => other,
            };
            let px = if line.selected { 36.0 } else { 28.0 };
            self.text(&mut img, &line.label, px, 104.0, 60.0, row * (i + 1) as f32, colour);
        }
        img
    }

    fn zone_image(&self, zone: usize, view: &View) -> RgbImage {
        let mut img = RgbImage::from_pixel(ZONE_WIDTH, ZONE_HEIGHT, Rgb(BLACK));
        let rig = view.rig;
        if !rig.connected {
            match zone {
                0 => self.text(&mut img, "NO RIG", 36.0, 190.0, 100.0, 50.0, RED),
                1 => {
                    self.text(&mut img, "waiting for", 18.0, 190.0, 100.0, 35.0, GREY);
                    self.text(&mut img, view.addr, 20.0, 190.0, 100.0, 62.0, GREY);
                }
                _ => {}
            }
            return img;
        }
        match zone {
            0 => {
                // Same three rows as the other zones, with the frequency on
                // the row of their gauges.
                self.text(&mut img, view.mode_label, 30.0, 190.0, 100.0, 22.0, WHITE);
                self.text(&mut img, &format_freq(rig.freq), 34.0, 190.0, 100.0, 49.0, AMBER);
                self.text(&mut img, &format!("step {}", format_hz(view.step)), 26.0, 190.0, 100.0, 78.0, WHITE);
            }
            1 => {
                self.text(&mut img, "VOLUME", 30.0, 190.0, 100.0, 22.0, WHITE);
                // All green; none lit while muted.
                let lit = if rig.mute { 0 } else { volume_leds(rig.af) };
                leds(&mut img, 19, 44, 10, lit, LED_COUNT);
                if rig.mute {
                    self.text(&mut img, "MUTE", 26.0, 190.0, 100.0, 78.0, RED);
                } else {
                    self.text(&mut img, &percent(rig.af), 26.0, 190.0, 100.0, 78.0, WHITE);
                }
            }
            2 => {
                self.text(&mut img, "IF WIDTH", 30.0, 190.0, 100.0, 22.0, WHITE);
                width_gauge(&mut img, 20, 44, 160, 10, width_fraction(rig.passband), is_double_sideband(&rig.mode));
                let width = if rig.passband > 0 { format_hz(rig.passband as u64) } else { "--".into() };
                self.text(&mut img, &width, 26.0, 190.0, 100.0, 78.0, WHITE);
            }
            _ => {
                let over = rig.strength > 0;
                self.text(&mut img, &s_meter(rig.strength), 30.0, 190.0, 100.0, 22.0, if over { RED } else { WHITE });
                leds(&mut img, 19, 44, 10, lit_leds(rig.strength), S_LEDS);
                self.text(&mut img, &gain_line(view), 26.0, 190.0, 100.0, 78.0, WHITE);
            }
        }
        img
    }

    fn text_width(&self, text: &str, px: f32) -> f32 {
        let font = self.font.as_scaled(PxScale::from(px));
        let mut width = 0.0;
        let mut previous = None;
        for c in text.chars() {
            if arrow(c).is_some() {
                width += px * ARROW_ADVANCE;
                previous = None;
                continue;
            }
            let id = font.glyph_id(c);
            if let Some(p) = previous {
                width += font.kern(p, id);
            }
            width += font.h_advance(id);
            previous = Some(id);
        }
        width
    }

    /// Draws `text` centred on (`cx`, `cy`). The arrows `▲` and `▼` are drawn
    /// as triangles, since most text fonts lack them.
    ///
    /// The text is shrunk below `px` if it
    /// would be wider than `max_width`.
    #[allow(clippy::too_many_arguments)]
    fn text(&self, img: &mut RgbImage, text: &str, px: f32, max_width: f32, cx: f32, cy: f32, colour: Colour) {
        let natural = self.text_width(text, px);
        let px = if natural > max_width { px * max_width / natural } else { px };
        let font = self.font.as_scaled(PxScale::from(px));
        let baseline = cy + (font.ascent() + font.descent()) / 2.0;
        let mut x = cx - self.text_width(text, px) / 2.0;
        let mut previous = None;
        for c in text.chars() {
            if let Some(up) = arrow(c) {
                triangle(img, x + px * ARROW_ADVANCE / 2.0, cy, px * 0.62, px * 0.56, up, colour);
                x += px * ARROW_ADVANCE;
                previous = None;
                continue;
            }
            let id = font.glyph_id(c);
            if let Some(p) = previous {
                x += font.kern(p, id);
            }
            let glyph = id.with_scale_and_position(px, point(x, baseline));
            if let Some(outline) = self.font.outline_glyph(glyph) {
                let bounds = outline.px_bounds();
                outline.draw(|gx, gy, coverage| {
                    let px_x = bounds.min.x as i32 + gx as i32;
                    let px_y = bounds.min.y as i32 + gy as i32;
                    if px_x >= 0 && px_y >= 0 && (px_x as u32) < img.width() && (px_y as u32) < img.height() {
                        let pixel = img.get_pixel_mut(px_x as u32, px_y as u32);
                        let a = coverage.clamp(0.0, 1.0);
                        for (channel, &target) in pixel.0.iter_mut().zip(&colour) {
                            *channel = (*channel as f32 + (target as f32 - *channel as f32) * a) as u8;
                        }
                    }
                });
            }
            x += font.h_advance(id);
            previous = Some(id);
        }
    }
}

/// The bottom line of the fourth zone: whichever of the RF gain and the
/// squelch its dial sets.
fn gain_line(view: &View) -> String {
    if view.squelch_dial {
        format!("squelch {}", percent(view.rig.sql))
    } else {
        format!("RF gain {}", percent(view.rig.rf))
    }
}

/// A string that changes exactly when the zone must be redrawn.
fn zone_content(zone: usize, view: &View) -> String {
    let rig = view.rig;
    if !rig.connected {
        return format!("offline {}", view.addr);
    }
    match zone {
        0 => format!("{} {} {}", view.mode_label, rig.freq, view.step),
        1 => format!("{} {}", percent(rig.af), rig.mute),
        2 => format!("{} {}", rig.passband, is_double_sideband(&rig.mode)),
        _ => format!("{} {}", rig.strength, gain_line(view)),
    }
}

/// Width taken by an arrow, as a fraction of the text size.
const ARROW_ADVANCE: f32 = 0.72;

/// Whether `c` is an arrow drawn as a triangle, and if so whether it points
/// up.
fn arrow(c: char) -> Option<bool> {
    match c {
        '\u{25b2}' => Some(true),
        '\u{25bc}' => Some(false),
        _ => None,
    }
}

/// Fills a triangle centred on (`cx`, `cy`), pointing up or down.
fn triangle(img: &mut RgbImage, cx: f32, cy: f32, width: f32, height: f32, up: bool, colour: Colour) {
    let top = (cy - height / 2.0).round() as i32;
    let rows = height.round() as i32;
    for row in 0..rows {
        // Distance from the tip, from 0 to 1.
        let from_tip = (if up { row } else { rows - 1 - row }) as f32 + 0.5;
        let half = width / 2.0 * from_tip / rows as f32;
        let y = top + row;
        for x in (cx - half).round() as i32..(cx + half).round() as i32 {
            if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
                img.put_pixel(x as u32, y as u32, Rgb(colour));
            }
        }
    }
}

/// Draws a frame `thickness` pixels wide, `inset` pixels inside the image,
/// with outer corners rounded to `radius`. Its edges are smoothed.
fn outline(img: &mut RgbImage, inset: u32, thickness: u32, radius: f32, colour: Colour) {
    let (width, height) = img.dimensions();
    let centre = (width as f32 / 2.0, height as f32 / 2.0);
    let half = (centre.0 - inset as f32, centre.1 - inset as f32);
    for y in 0..height {
        for x in 0..width {
            // Distance from the pixel's centre to the outer edge of the
            // frame, negative inside it.
            let dx = (x as f32 + 0.5 - centre.0).abs() - (half.0 - radius);
            let dy = (y as f32 + 0.5 - centre.1).abs() - (half.1 - radius);
            let outside = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            // Full inside the band between the two edges, fading over one
            // pixel across each.
            let coverage = (0.5 - outside).clamp(0.0, 1.0) * (0.5 + outside + thickness as f32).clamp(0.0, 1.0);
            if coverage > 0.0 {
                let pixel = img.get_pixel_mut(x, y);
                for (channel, &target) in pixel.0.iter_mut().zip(&colour) {
                    *channel = (*channel as f32 + (target as f32 - *channel as f32) * coverage) as u8;
                }
            }
        }
    }
}

fn system_font() -> Option<PathBuf> {
    let output = Command::new("fc-match").args(["--format=%{file}", "sans:bold"]).output().ok()?;
    let path = PathBuf::from(String::from_utf8(output.stdout).ok()?.trim());
    path.is_file().then_some(path)
}

/// Formats a frequency with its digits in groups of three: `14.074.000`.
pub fn format_freq(hz: u64) -> String {
    let digits = hz.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// Formats a width or a step: `500 Hz`, `2.4 kHz`, `10 kHz`, `1 MHz`.
pub fn format_hz(hz: u64) -> String {
    if hz < 1000 {
        format!("{hz} Hz")
    } else if hz >= 1_000_000 && hz.is_multiple_of(1_000_000) {
        format!("{} MHz", hz / 1_000_000)
    } else if hz.is_multiple_of(1000) {
        format!("{} kHz", hz / 1000)
    } else {
        let khz = format!("{:.2}", hz as f64 / 1000.0);
        format!("{} kHz", khz.trim_end_matches('0'))
    }
}

fn percent(fraction: f32) -> String {
    format!("{}%", (fraction.clamp(0.0, 1.0) * 100.0).round() as u32)
}

/// Formats a strength given in dB relative to S9: `S7`, `S9`, `S9+20`.
pub fn s_meter(db: i32) -> String {
    if db >= 5 {
        format!("S9+{}", (db + 2) / 5 * 5)
    } else if db >= 0 {
        "S9".into()
    } else {
        format!("S{}", ((db + 54) / 6).clamp(0, 9))
    }
}

/// The signal meter is a row of LEDs: one per S unit up to S9, in green,
/// then one per 10 dB above S9 up to S9+60, in red. The volume uses the
/// same row, all in green.
const S_LEDS: usize = 9;
const OVER_LEDS: usize = 6;
const LED_COUNT: usize = S_LEDS + OVER_LEDS;
const LED_WIDTH: u32 = 8;
const LED_GAP: u32 = 3;
const LED_GREEN_OFF: Colour = [18, 58, 30];
const LED_RED_OFF: Colour = [72, 24, 20];

/// How many LEDs are lit for a strength in dB relative to S9. The LEDs
/// above S9 light at the same levels as the reading changes: S9+10 from
/// 5 dB over.
fn lit_leds(db: i32) -> usize {
    if db < 0 {
        ((db + 54) / 6).clamp(0, S_LEDS as i32 - 1) as usize
    } else {
        S_LEDS + ((db + 5) / 10).clamp(0, OVER_LEDS as i32) as usize
    }
}

/// How many LEDs are lit for a volume from 0 to 1. Any volume above zero
/// lights at least one.
fn volume_leds(volume: f32) -> usize {
    (volume.clamp(0.0, 1.0) * LED_COUNT as f32 - 0.001).ceil().max(0.0) as usize
}

/// Draws the row of LEDs with its first `lit` ones on. The first `green`
/// LEDs are green and the rest red.
fn leds(img: &mut RgbImage, x: u32, y: u32, height: u32, lit: usize, green: usize) {
    for led in 0..LED_COUNT {
        let colour = match (led < green, led < lit) {
            (true, true) => GREEN,
            (true, false) => LED_GREEN_OFF,
            (false, true) => RED,
            (false, false) => LED_RED_OFF,
        };
        let left = x + led as u32 * (LED_WIDTH + LED_GAP);
        for dy in 0..height {
            for dx in 0..LED_WIDTH {
                img.put_pixel(left + dx, y + dy, Rgb(colour));
            }
        }
    }
}

/// Whether a rigctld mode receives both sides of its carrier, so that its
/// filter widens on both sides of it: AM and FM, as opposed to SSB and CW.
fn is_double_sideband(mode: &str) -> bool {
    matches!(mode, "AM" | "SAM" | "AMS" | "DSB" | "FM" | "FMN" | "WFM" | "PKTFM" | "PKTAM")
}

/// Distance of the carrier mark from the start of the gauge, for the modes
/// whose filter lies on one side of the carrier.
const CARRIER_INSET: u32 = 14;

/// Draws the filter width against a mark for the carrier. The mark is in
/// the middle for double-sideband modes, with the width growing on both
/// sides of it; otherwise it is near the start, with the width growing to
/// its right.
fn width_gauge(img: &mut RgbImage, x: u32, y: u32, width: u32, height: u32, fraction: f32, centred: bool) {
    let fraction = fraction.clamp(0.0, 1.0);
    let carrier = if centred { width / 2 } else { CARRIER_INSET };
    let (from, to) = if centred {
        let half = (carrier as f32 * fraction).round() as u32;
        (carrier - half, carrier + half)
    } else {
        (carrier, carrier + ((width - carrier) as f32 * fraction).round() as u32)
    };
    for dy in 0..height {
        for dx in 0..width {
            img.put_pixel(x + dx, y + dy, Rgb(if (from..to).contains(&dx) { GREEN } else { DARK }));
        }
    }
    // The mark is two pixels wide and stands out above and below the bar.
    for mark_y in y.saturating_sub(4)..(y + height + 4).min(img.height()) {
        for dx in 0..2 {
            img.put_pixel(x + carrier - 1 + dx, mark_y, Rgb(WHITE));
        }
    }
}

/// Narrowest and widest filters the width gauge can show, in Hz.
const GAUGE_WIDTHS: (f32, f32) = (50.0, 250_000.0);

/// Position on the width gauge. The scale is logarithmic, so that a 500 Hz
/// CW filter and a 192 kHz FM broadcast filter both read usefully.
fn width_fraction(passband: i64) -> f32 {
    let (narrow, wide) = GAUGE_WIDTHS;
    if passband <= 0 {
        return 0.0;
    }
    ((passband as f32 / narrow).ln() / (wide / narrow).ln()).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_frequency_digits() {
        assert_eq!(format_freq(14_074_000), "14.074.000");
        assert_eq!(format_freq(7_100_000), "7.100.000");
        assert_eq!(format_freq(144_300_000), "144.300.000");
        assert_eq!(format_freq(1_296_000_000), "1.296.000.000");
        assert_eq!(format_freq(472_500), "472.500");
        assert_eq!(format_freq(0), "0");
    }

    #[test]
    fn formats_widths_and_steps() {
        assert_eq!(format_hz(10), "10 Hz");
        assert_eq!(format_hz(500), "500 Hz");
        assert_eq!(format_hz(1000), "1 kHz");
        assert_eq!(format_hz(2400), "2.4 kHz");
        assert_eq!(format_hz(2750), "2.75 kHz");
        assert_eq!(format_hz(100_000), "100 kHz");
        assert_eq!(format_hz(1_000_000), "1 MHz");
        assert_eq!(format_hz(1_500_000), "1500 kHz");
    }

    #[test]
    fn places_widths_on_the_gauge() {
        assert_eq!(width_fraction(0), 0.0);
        assert_eq!(width_fraction(50), 0.0);
        assert_eq!(width_fraction(250_000), 1.0);
        assert_eq!(width_fraction(1_000_000), 1.0);
        assert!(width_fraction(500) < width_fraction(2700));
        assert!((width_fraction(2700) - 0.47).abs() < 0.01);
    }

    #[test]
    fn lights_one_led_per_s_unit_then_one_per_ten_db() {
        assert_eq!(lit_leds(-100), 0);
        assert_eq!(lit_leds(-54), 0);
        assert_eq!(lit_leds(-48), 1);
        assert_eq!(lit_leds(-12), 7);
        assert_eq!(lit_leds(-1), 8);
        assert_eq!(lit_leds(0), 9);
        assert_eq!(lit_leds(4), 9);
        assert_eq!(lit_leds(5), 10);
        assert_eq!(lit_leds(20), 11);
        assert_eq!(lit_leds(60), 15);
        assert_eq!(lit_leds(90), 15);
        // The whole row fits in the zone.
        assert!(19 + LED_COUNT as u32 * (LED_WIDTH + LED_GAP) <= ZONE_WIDTH);
    }

    #[test]
    fn lights_volume_leds_in_proportion() {
        assert_eq!(volume_leds(0.0), 0);
        assert_eq!(volume_leds(0.01), 1);
        assert_eq!(volume_leds(0.2), 3);
        assert_eq!(volume_leds(0.5), 8);
        assert_eq!(volume_leds(0.99), 15);
        assert_eq!(volume_leds(1.0), 15);
        assert_eq!(volume_leds(1.5), 15);
    }

    #[test]
    fn knows_which_modes_widen_on_both_sides() {
        for mode in ["AM", "SAM", "FM", "WFM"] {
            assert!(is_double_sideband(mode), "{mode}");
        }
        for mode in ["USB", "LSB", "CW", "CWR", "PKTUSB", ""] {
            assert!(!is_double_sideband(mode), "{mode}");
        }
    }

    #[test]
    fn draws_the_width_on_the_right_side_of_the_carrier() {
        let green = |img: &RgbImage, x: u32| img.get_pixel(x, 5).0 == GREEN;
        let white = |img: &RgbImage, x: u32| img.get_pixel(x, 5).0 == WHITE;

        // One side: the mark near the start, the width to its right.
        let mut img = RgbImage::new(100, 20);
        width_gauge(&mut img, 0, 4, 100, 4, 0.5, false);
        assert!(white(&img, CARRIER_INSET));
        assert!(!green(&img, 2));
        assert!(green(&img, 30));
        assert!(!green(&img, 60));

        // Both sides: the mark in the middle, the width around it.
        let mut img = RgbImage::new(100, 20);
        width_gauge(&mut img, 0, 4, 100, 4, 0.5, true);
        assert!(white(&img, 50));
        assert!(!green(&img, 20));
        assert!(green(&img, 30));
        assert!(green(&img, 70));
        assert!(!green(&img, 80));
    }

    #[test]
    fn formats_signal_strength() {
        assert_eq!(s_meter(-54), "S0");
        assert_eq!(s_meter(-100), "S0");
        assert_eq!(s_meter(-12), "S7");
        assert_eq!(s_meter(-6), "S8");
        assert_eq!(s_meter(0), "S9");
        assert_eq!(s_meter(3), "S9");
        assert_eq!(s_meter(10), "S9+10");
        assert_eq!(s_meter(23), "S9+25");
        assert_eq!(s_meter(60), "S9+60");
    }
}
