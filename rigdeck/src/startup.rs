//! Waiting for a deck that was just plugged in to finish starting up.
//!
//! The deck enumerates on USB at once, but stays black for a few seconds
//! before its firmware shows the "elgato" logo on the touch strip. Images
//! sent during that time are not reliably drawn, and may leave the display
//! garbled until the deck is unplugged. So rigdeck leaves a deck alone until
//! it has been plugged in for a while. How long it has been is read from
//! udev's database, which stores when it set the device up; a deck that has
//! been plugged in for longer, as when rigdeck is restarted, is used at once.

use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::Duration;

/// How long the deck at `path` has been set up, or `None` if udev's record
/// of it cannot be read.
pub fn device_age(path: &Path) -> Option<Duration> {
    let rdev = std::fs::metadata(path).ok()?.rdev();
    let db = std::fs::read_to_string(format!("/run/udev/data/c{}:{}", major(rdev), minor(rdev))).ok()?;
    let initialized = initialized_usec(&db)?;
    Some(Duration::from_micros(monotonic_usec().saturating_sub(initialized)))
}

/// How much longer to wait before using a deck of age `age`.
pub fn remaining(age: Option<Duration>, settle: Duration) -> Duration {
    // With no record, assume the deck has just appeared: waiting once too
    // often costs a few seconds, drawing too early can garble the display.
    settle.saturating_sub(age.unwrap_or(Duration::ZERO))
}

/// The `I:` line of a udev database entry: when udev finished setting the
/// device up, in microseconds of `CLOCK_MONOTONIC`.
fn initialized_usec(db: &str) -> Option<u64> {
    db.lines().find_map(|line| line.strip_prefix("I:"))?.trim().parse().ok()
}

fn monotonic_usec() -> u64 {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `now` is a valid timespec to write to.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) };
    now.tv_sec as u64 * 1_000_000 + now.tv_nsec as u64 / 1_000
}

/// Major number of a Linux device number (glibc's `gnu_dev_major`).
fn major(dev: u64) -> u64 {
    ((dev >> 8) & 0xfff) | ((dev >> 32) & !0xfff)
}

/// Minor number of a Linux device number (glibc's `gnu_dev_minor`).
fn minor(dev: u64) -> u64 {
    (dev & 0xff) | ((dev >> 12) & !0xff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_when_udev_set_the_device_up() {
        let db = "S:input/by-id/usb-Elgato_Stream_Deck_Plus-hidraw\nI:69083886575\nE:ID_BUS=usb\nG:uaccess\n";
        assert_eq!(initialized_usec(db), Some(69_083_886_575));
        assert_eq!(initialized_usec("E:ID_BUS=usb\n"), None);
    }

    #[test]
    fn splits_device_numbers() {
        // /dev/hidraw10 here: major 243, minor 10.
        let dev = (243u64 << 8) | 10;
        assert_eq!((major(dev), minor(dev)), (243, 10));
        // A minor above 255 is split across both halves.
        let dev = (0x12u64 << 8) | 0x34 | (0x5u64 << 20);
        assert_eq!((major(dev), minor(dev)), (0x12, 0x534));
    }

    #[test]
    fn waits_only_for_a_new_deck() {
        let settle = Duration::from_secs(6);
        assert_eq!(remaining(Some(Duration::from_secs(1)), settle), Duration::from_secs(5));
        assert_eq!(remaining(Some(Duration::from_secs(600)), settle), Duration::ZERO);
        assert_eq!(remaining(None, settle), settle);
        assert_eq!(remaining(Some(Duration::from_secs(1)), Duration::ZERO), Duration::ZERO);
    }

    #[test]
    fn a_live_device_has_an_age() {
        // Any character device udev knows about will do; skip if none.
        if let Some(age) = device_age(Path::new("/dev/null")) {
            assert!(age > Duration::ZERO);
        }
    }
}
