//! Direct hidraw driver for the Elgato Stream Deck Plus on Linux.
//!
//! The device is driven through its `/dev/hidrawN` node, with no dependency on
//! hidapi or libusb. It covers:
//!
//! - reading the 8 keys, the 4 dials (rotation and push) and the touch strip;
//! - sending images to the keys (120×120) and to the touch strip (800×100);
//! - setting the brightness.
//!
//! ```no_run
//! use elgato_sd_controller::{Event, StreamDeckPlus};
//!
//! let mut deck = StreamDeckPlus::open()?;
//! deck.set_brightness(70)?;
//! deck.fill_key(0, [255, 200, 0])?;
//! loop {
//!     for event in deck.read_events(None)? {
//!         if let Event::KeyDown(key) = event {
//!             println!("key {key} pressed");
//!         }
//!     }
//! }
//! # Ok::<(), elgato_sd_controller::Error>(())
//! ```

mod device;
mod error;
pub mod protocol;

pub use device::StreamDeckPlus;
pub use error::{Error, Result};
pub use protocol::{
    DIAL_COUNT, Event, Input, InputState, KEY_COUNT, KEY_IMAGE_SIZE, LCD_SIZE, PRODUCT_ID, Point,
    Touch, VENDOR_ID,
};
