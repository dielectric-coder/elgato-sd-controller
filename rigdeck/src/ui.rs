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
const KEY_ACTIVE: Colour = [30, 110, 200];
/// A mode of the active key that is not the current one.
const KEY_ACTIVE_OTHER: Colour = [130, 175, 235];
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
    /// Name of the current mode, as shown on the touch strip.
    pub mode_label: &'a str,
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
        let (background, other) = match (usable, face.active) {
            (false, _) => (KEY_DISABLED, DIM),
            (true, true) => (KEY_ACTIVE, KEY_ACTIVE_OTHER),
            (true, false) => (KEY_IDLE, GREY),
        };
        let mut img = RgbImage::from_pixel(KEY_SIZE, KEY_SIZE, Rgb(background));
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
                self.text(&mut img, &format_freq(rig.freq), 40.0, 190.0, 100.0, 38.0, AMBER);
                self.text(&mut img, &format!("step {}", format_hz(view.step)), 18.0, 190.0, 100.0, 80.0, GREY);
            }
            1 => {
                self.text(&mut img, "VOLUME", 18.0, 190.0, 100.0, 20.0, GREY);
                bar(&mut img, 20, 40, 160, 16, rig.af, if rig.mute { DARK } else { GREEN });
                if rig.mute {
                    self.text(&mut img, "MUTE", 26.0, 190.0, 100.0, 78.0, RED);
                } else {
                    self.text(&mut img, &percent(rig.af), 26.0, 190.0, 100.0, 78.0, WHITE);
                }
            }
            2 => {
                self.text(&mut img, view.mode_label, 38.0, 190.0, 100.0, 36.0, WHITE);
                let width = if rig.passband > 0 { format_hz(rig.passband as u64) } else { "filter --".into() };
                self.text(&mut img, &width, 20.0, 190.0, 100.0, 78.0, GREY);
            }
            _ => {
                let over = rig.strength > 0;
                self.text(&mut img, &s_meter(rig.strength), 30.0, 190.0, 100.0, 22.0, if over { RED } else { WHITE });
                bar(&mut img, 20, 44, 160, 10, strength_fraction(rig.strength), if over { RED } else { GREEN });
                self.text(&mut img, &format!("RF gain {}", percent(rig.rf)), 18.0, 190.0, 100.0, 80.0, GREY);
            }
        }
        img
    }

    fn text_width(&self, text: &str, px: f32) -> f32 {
        let font = self.font.as_scaled(PxScale::from(px));
        let mut width = 0.0;
        let mut previous = None;
        for c in text.chars() {
            let id = font.glyph_id(c);
            if let Some(p) = previous {
                width += font.kern(p, id);
            }
            width += font.h_advance(id);
            previous = Some(id);
        }
        width
    }

    /// Draws `text` centred on (`cx`, `cy`), shrinking it below `px` if it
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

/// A string that changes exactly when the zone must be redrawn.
fn zone_content(zone: usize, view: &View) -> String {
    let rig = view.rig;
    if !rig.connected {
        return format!("offline {}", view.addr);
    }
    match zone {
        0 => format!("{} {}", rig.freq, view.step),
        1 => format!("{} {}", percent(rig.af), rig.mute),
        2 => format!("{} {}", view.mode_label, rig.passband),
        _ => format!("{} {}", rig.strength, percent(rig.rf)),
    }
}

fn bar(img: &mut RgbImage, x: u32, y: u32, width: u32, height: u32, fraction: f32, colour: Colour) {
    let filled = (width as f32 * fraction.clamp(0.0, 1.0)).round() as u32;
    for dy in 0..height {
        for dx in 0..width {
            img.put_pixel(x + dx, y + dy, Rgb(if dx < filled { colour } else { DARK }));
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

/// Formats a width or a step: `500 Hz`, `2.4 kHz`, `10 kHz`.
pub fn format_hz(hz: u64) -> String {
    if hz < 1000 {
        format!("{hz} Hz")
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

/// Position on the meter bar: S0 at the left, S9+60 at the right.
fn strength_fraction(db: i32) -> f32 {
    (db + 54) as f32 / 114.0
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
