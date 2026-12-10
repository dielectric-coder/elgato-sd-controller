use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::{Error, Result};
use crate::protocol::{self, Event, Input, InputState, KEY_COUNT, LCD_SIZE, PRODUCT_ID, VENDOR_ID};

/// An open Stream Deck Plus.
pub struct StreamDeckPlus {
    file: File,
    path: PathBuf,
    state: InputState,
}

impl StreamDeckPlus {
    /// Paths of the hidraw nodes of every attached Stream Deck Plus.
    pub fn find() -> Result<Vec<PathBuf>> {
        let wanted = format!("HID_ID=0003:{:08X}:{:08X}", VENDOR_ID, PRODUCT_ID);
        let mut found = Vec::new();
        for entry in fs::read_dir("/sys/class/hidraw")? {
            let entry = entry?;
            let Ok(uevent) = fs::read_to_string(entry.path().join("device/uevent")) else {
                continue;
            };
            if uevent.lines().any(|line| line.eq_ignore_ascii_case(&wanted)) {
                found.push(Path::new("/dev").join(entry.file_name()));
            }
        }
        found.sort();
        Ok(found)
    }

    /// Opens the first Stream Deck Plus found.
    pub fn open() -> Result<Self> {
        let path = Self::find()?.into_iter().next().ok_or(Error::NotFound)?;
        Self::open_path(path)
    }

    /// Opens a specific hidraw node, such as `/dev/hidraw10`.
    pub fn open_path(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let file = OpenOptions::new().read(true).write(true).open(&path)?;
        Ok(Self { file, path, state: InputState::new() })
    }

    /// The hidraw node this device was opened from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether `key` is currently held, as of the last report read.
    pub fn key_pressed(&self, key: u8) -> bool {
        self.state.key_pressed(key)
    }

    /// Whether `dial` is currently pushed, as of the last report read.
    pub fn dial_pressed(&self, dial: u8) -> bool {
        self.state.dial_pressed(dial)
    }

    /// Waits for one input report and returns it undecoded into events.
    ///
    /// With `timeout` set, returns `Ok(None)` if nothing arrives in time;
    /// with `None`, blocks until a report arrives. Unknown reports also give
    /// `Ok(None)`.
    pub fn read_input(&mut self, timeout: Option<Duration>) -> Result<Option<Input>> {
        if !self.wait_readable(timeout)? {
            return Ok(None);
        }
        let mut buf = [0u8; 512];
        let n = self.file.read(&mut buf)?;
        Ok(protocol::parse_input(&buf[..n]))
    }

    /// Waits for one input report and returns the events it produced.
    ///
    /// The list is empty if the timeout expired. One report can produce
    /// several events, for instance when two keys change at once.
    pub fn read_events(&mut self, timeout: Option<Duration>) -> Result<Vec<Event>> {
        Ok(match self.read_input(timeout)? {
            Some(input) => self.state.update(&input),
            None => Vec::new(),
        })
    }

    /// Ends any image transfer left half-done (by a program killed while
    /// drawing, for instance), then resets the device, which blanks the keys
    /// and the touch strip. It does not clear every fault: a display that
    /// ghosts the bottom row of keys into the touch strip needs a power
    /// cycle. Call it after opening, before setting the brightness and
    /// drawing; the reset may restore the default brightness.
    pub fn reset(&mut self) -> Result<()> {
        self.send(&[protocol::image_stream_reset()])?;
        self.send_feature(protocol::reset_report())
    }

    /// Sets the brightness, in percent. Values above 100 are clamped.
    pub fn set_brightness(&mut self, percent: u8) -> Result<()> {
        self.send_feature(protocol::brightness_report(percent))
    }

    fn send_feature(&mut self, mut report: [u8; protocol::FEATURE_SIZE]) -> Result<()> {
        // HIDIOCSFEATURE(len): _IOC(_IOC_READ | _IOC_WRITE, 'H', 0x06, len)
        let request = 0xC000_4806u32 | ((report.len() as u32) << 16);
        // SAFETY: the fd is open and `report` is a valid buffer of the length
        // encoded in the request.
        let ret = unsafe { libc::ioctl(self.file.as_raw_fd(), request as _, report.as_mut_ptr()) };
        if ret < 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok(())
    }

    /// Sets the image of a key from JPEG data. The JPEG must be 120×120.
    pub fn set_key_jpeg(&mut self, key: u8, jpeg: &[u8]) -> Result<()> {
        if key as usize >= KEY_COUNT {
            return Err(Error::InvalidKey(key));
        }
        if jpeg.is_empty() {
            return Err(Error::EmptyImage);
        }
        self.send(&protocol::key_image_packets(key, jpeg))
    }

    /// Fills the whole touch strip from JPEG data. The JPEG must be 800×100.
    pub fn set_lcd_jpeg(&mut self, jpeg: &[u8]) -> Result<()> {
        self.set_lcd_region_jpeg(0, 0, LCD_SIZE.0 as u16, LCD_SIZE.1 as u16, jpeg)
    }

    /// Draws JPEG data on part of the touch strip. The JPEG must be exactly
    /// `width`×`height`, and the rectangle must fit inside the strip.
    pub fn set_lcd_region_jpeg(&mut self, x: u16, y: u16, width: u16, height: u16, jpeg: &[u8]) -> Result<()> {
        let fits = width > 0
            && height > 0
            && x as u32 + width as u32 <= LCD_SIZE.0
            && y as u32 + height as u32 <= LCD_SIZE.1;
        if !fits {
            return Err(Error::InvalidRegion { x, y, width, height });
        }
        if jpeg.is_empty() {
            return Err(Error::EmptyImage);
        }
        self.send(&protocol::lcd_image_packets(x, y, width, height, jpeg))
    }

    fn send(&mut self, packets: &[[u8; protocol::PACKET_SIZE]]) -> Result<()> {
        for packet in packets {
            // Each report must go out in a single write.
            let n = self.file.write(packet)?;
            if n != packet.len() {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "short write to device").into());
            }
        }
        Ok(())
    }

    fn wait_readable(&self, timeout: Option<Duration>) -> Result<bool> {
        let mut fds = libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        let ms = match timeout {
            Some(t) => t.as_millis().min(i32::MAX as u128) as i32,
            None => -1,
        };
        loop {
            // SAFETY: `fds` is a valid pollfd and the count is 1.
            let ret = unsafe { libc::poll(&mut fds, 1, ms) };
            if ret < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err.into());
            }
            return Ok(ret > 0);
        }
    }
}

#[cfg(feature = "image")]
mod with_image {
    use image::codecs::jpeg::JpegEncoder;
    use image::imageops::FilterType;
    use image::{DynamicImage, Rgb, RgbImage};

    use super::StreamDeckPlus;
    use crate::error::Result;
    use crate::protocol::{KEY_IMAGE_SIZE, LCD_SIZE};

    const JPEG_QUALITY: u8 = 90;

    fn encode(image: &RgbImage) -> Result<Vec<u8>> {
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY).encode_image(image)?;
        Ok(jpeg)
    }

    fn fit(image: &DynamicImage, (width, height): (u32, u32)) -> RgbImage {
        if image.width() == width && image.height() == height {
            image.to_rgb8()
        } else {
            image.resize_exact(width, height, FilterType::Lanczos3).to_rgb8()
        }
    }

    impl StreamDeckPlus {
        /// Sets the image of a key, stretching it to 120×120 if needed.
        pub fn set_key_image(&mut self, key: u8, image: &DynamicImage) -> Result<()> {
            self.set_key_jpeg(key, &encode(&fit(image, KEY_IMAGE_SIZE))?)
        }

        /// Fills a key with a solid RGB colour.
        pub fn fill_key(&mut self, key: u8, rgb: [u8; 3]) -> Result<()> {
            let image = RgbImage::from_pixel(KEY_IMAGE_SIZE.0, KEY_IMAGE_SIZE.1, Rgb(rgb));
            self.set_key_jpeg(key, &encode(&image)?)
        }

        /// Fills the whole touch strip, stretching the image to 800×100 if
        /// needed.
        pub fn set_lcd_image(&mut self, image: &DynamicImage) -> Result<()> {
            self.set_lcd_jpeg(&encode(&fit(image, LCD_SIZE))?)
        }

        /// Draws an image on the touch strip with its top-left corner at
        /// (`x`, `y`), at its own size. It must fit inside the strip.
        pub fn set_lcd_region_image(&mut self, x: u16, y: u16, image: &DynamicImage) -> Result<()> {
            let width = image.width().min(u16::MAX as u32) as u16;
            let height = image.height().min(u16::MAX as u32) as u16;
            self.set_lcd_region_jpeg(x, y, width, height, &encode(&image.to_rgb8())?)
        }

        /// Fills the whole touch strip with a solid RGB colour.
        pub fn fill_lcd(&mut self, rgb: [u8; 3]) -> Result<()> {
            let image = RgbImage::from_pixel(LCD_SIZE.0, LCD_SIZE.1, Rgb(rgb));
            self.set_lcd_jpeg(&encode(&image)?)
        }
    }
}
