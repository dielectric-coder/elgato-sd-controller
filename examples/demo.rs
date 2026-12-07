//! Lights every key in its own colour, then reacts to input:
//! a held key turns white, dial 0 sets the brightness, and each dial paints
//! its own quarter of the touch strip when turned or pushed.
//!
//! Usage: `cargo run --example demo [seconds]` (runs until Ctrl-C by default).

use std::time::{Duration, Instant};

use elgato_sd_controller::{DIAL_COUNT, Event, KEY_COUNT, Result, StreamDeckPlus};
use image::{DynamicImage, Rgb, RgbImage};

const COLOURS: [[u8; 3]; KEY_COUNT] = [
    [220, 50, 47],
    [203, 120, 22],
    [181, 160, 0],
    [80, 160, 40],
    [42, 161, 152],
    [38, 139, 210],
    [108, 113, 196],
    [211, 54, 130],
];

fn zone(level: u8) -> DynamicImage {
    DynamicImage::ImageRgb8(RgbImage::from_pixel(200, 100, Rgb([level, level / 2, 255 - level])))
}

fn main() -> Result<()> {
    let seconds: Option<u64> = std::env::args().nth(1).and_then(|s| s.parse().ok());
    let deadline = seconds.map(|s| Instant::now() + Duration::from_secs(s));

    let mut deck = StreamDeckPlus::open()?;
    println!("opened {}", deck.path().display());

    let mut brightness: i32 = 70;
    deck.set_brightness(brightness as u8)?;
    for (key, colour) in COLOURS.iter().enumerate() {
        deck.fill_key(key as u8, *colour)?;
    }
    let mut levels = [128u8; DIAL_COUNT];
    for (dial, level) in levels.iter().enumerate() {
        deck.set_lcd_region_image(dial as u16 * 200, 0, &zone(*level))?;
    }

    while deadline.is_none_or(|d| Instant::now() < d) {
        for event in deck.read_events(Some(Duration::from_millis(200)))? {
            println!("{event:?}");
            match event {
                Event::KeyDown(key) => deck.fill_key(key, [255, 255, 255])?,
                Event::KeyUp(key) => deck.fill_key(key, COLOURS[key as usize])?,
                Event::DialRotate { dial, delta } => {
                    let d = dial as usize;
                    levels[d] = (levels[d] as i32 + delta as i32 * 8).clamp(0, 255) as u8;
                    deck.set_lcd_region_image(dial as u16 * 200, 0, &zone(levels[d]))?;
                    if dial == 0 {
                        brightness = (brightness + delta as i32 * 2).clamp(5, 100);
                        deck.set_brightness(brightness as u8)?;
                    }
                }
                Event::DialDown(dial) => {
                    levels[dial as usize] = 128;
                    deck.set_lcd_region_image(dial as u16 * 200, 0, &zone(128))?;
                }
                Event::DialUp(_) | Event::Touch(_) => {}
            }
        }
    }
    Ok(())
}
