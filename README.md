# elgato-sd-controller

A small Rust library that drives the **Elgato Stream Deck Plus** on Linux by
talking directly to its `/dev/hidraw` node. It does not depend on hidapi,
libusb or the Elgato software.

It supports:

- **Input** — the 8 keys, the 4 dials (rotation and push) and the touch strip
  (tap, long press, drag).
- **Key images** — 120×120 pixels per key.
- **Touch strip images** — 800×100 pixels, as a whole or by region.
- **Brightness** — in percent.

Only the Stream Deck Plus (USB ID `0fd9:0084`) is supported.

The repository also holds **rigdeck**, an application built on the library
that turns the Stream Deck Plus into a control surface for a radio. It is
described [below](#rigdeck-radio-control).

## Requirements

- Linux with the `hidraw` kernel interface.
- Read and write access to the device's hidraw node. If opening the device
  fails with a permission error, a udev rule like this one grants access to
  the logged-in user:

  ```
  KERNEL=="hidraw*", ATTRS{idVendor}=="0fd9", ATTRS{idProduct}=="0084", TAG+="uaccess"
  ```

  Save it as `/etc/udev/rules.d/70-streamdeck.rules`, then replug the device.

## Installation

The crate is not published on crates.io. Add it as a git dependency:

```toml
[dependencies]
elgato-sd-controller = { git = "https://github.com/dielectric-coder/elgato-sd-controller" }
```

## Usage

```rust
use elgato_sd_controller::{Event, StreamDeckPlus};

fn main() -> elgato_sd_controller::Result<()> {
    let mut deck = StreamDeckPlus::open()?;
    deck.set_brightness(70)?;
    deck.fill_key(0, [255, 200, 0])?;

    loop {
        for event in deck.read_events(None)? {
            match event {
                Event::KeyDown(key) => println!("key {key} pressed"),
                Event::KeyUp(key) => println!("key {key} released"),
                Event::DialRotate { dial, delta } => println!("dial {dial} turned by {delta}"),
                Event::DialDown(dial) => println!("dial {dial} pushed"),
                Event::DialUp(dial) => println!("dial {dial} released"),
                Event::Touch(touch) => println!("touch: {touch:?}"),
            }
        }
    }
}
```

### Opening the device

| Function | Purpose |
|---|---|
| `StreamDeckPlus::open()` | Opens the first Stream Deck Plus found. |
| `StreamDeckPlus::find()` | Lists the hidraw paths of every attached one. |
| `StreamDeckPlus::open_path(path)` | Opens a specific node, such as `/dev/hidraw10`. |

### Reading input

`read_events(timeout)` waits for one report from the device and returns the
changes it caused. With `Some(duration)` it returns an empty list when nothing
happens in time; with `None` it blocks.

`read_input(timeout)` returns the raw report instead: the pressed state of all
keys or dials, the rotation steps, or a touch gesture.

Keys are numbered 0 to 7, left to right, top row first. Dials are numbered 0
to 3 from the left. Rotation deltas are signed: positive is clockwise.

Touch coordinates are in pixels from the top-left corner of the strip, so each
dial sits under a 200-pixel-wide zone.

### Drawing

| Method | Purpose |
|---|---|
| `set_key_image(key, &image)` | Shows an image on a key, stretched to 120×120. |
| `fill_key(key, [r, g, b])` | Fills a key with a solid colour. |
| `set_lcd_image(&image)` | Fills the touch strip, stretched to 800×100. |
| `set_lcd_region_image(x, y, &image)` | Draws an image on part of the strip, at its own size. |
| `fill_lcd([r, g, b])` | Fills the touch strip with a solid colour. |
| `set_brightness(percent)` | Sets the brightness, 0 to 100. |

Images are `image::DynamicImage` values from the
[`image`](https://crates.io/crates/image) crate. These methods come with the
`image` feature, which is on by default.

If you already have JPEG data of the right size, `set_key_jpeg`,
`set_lcd_jpeg` and `set_lcd_region_jpeg` send it as is. They are the only
drawing methods left when the `image` feature is turned off:

```toml
elgato-sd-controller = { git = "https://github.com/dielectric-coder/elgato-sd-controller", default-features = false }
```

## Demo

```bash
cargo run --example demo
```

The demo gives each key its own colour and reacts to input: a held key turns
white, each dial changes the colour of its zone of the touch strip, and the
leftmost dial also sets the brightness. Every event is printed. Pass a number
of seconds to make it stop by itself, as in `cargo run --example demo 30`.

## rigdeck: radio control

`rigdeck` controls a radio from the Stream Deck Plus. It talks to the radio
through the network protocol of [Hamlib](https://hamlib.github.io/)'s
`rigctld`, written in plain Rust: it does not link to the Hamlib library.

```bash
cargo run -p rigdeck
```

| Option | Purpose |
|---|---|
| `--rig HOST:PORT` | Server to control. Default: `127.0.0.1:4532`. |
| `--region 1\|2\|3` | ITU region whose band limits the band keys follow: 1 Europe, Africa, the Middle East and northern Asia; 2 the Americas; 3 the rest of Asia and Oceania. Default: 2. |
| `--brightness PERCENT` | Brightness of the keys and touch strip, 0 to 100. Default: left as it is. |
| `--font FILE` | TrueType or OpenType font for the display. Default: the system's bold sans-serif font, found with `fc-match`. |

If the radio cannot be reached, the touch strip shows **NO RIG** and rigdeck
retries every two seconds; it also reconnects by itself after a lost
connection.

### Quitting and running as a service

Hold the volume dial down for two seconds, or press Ctrl-C, to quit.
rigdeck then saves the band memory and blanks the keys and the touch strip.

To have rigdeck start whenever the deck is plugged in, run it as a systemd
user service. It takes a udev rule, which tells systemd about the deck, and
a unit file; both are in the repository. The udev rule is installed as root:

```bash
sudo install -m644 rigdeck/70-streamdeck-plus.rules /etc/udev/rules.d/
```

```bash
sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=hidraw --action=add
```

Then, as yourself:

```bash
cargo install --path rigdeck
```

```bash
mkdir -p ~/.config/systemd/user && cp rigdeck/rigdeck.service ~/.config/systemd/user/
```

```bash
systemctl --user daemon-reload
```

```bash
systemctl --user enable --now rigdeck
```

Put your options on the `ExecStart` line of the copied file. With the
service:

- plugging the deck in **starts** rigdeck, and unplugging it stops it;
- holding the volume dial for two seconds **restarts** rigdeck;
- to really stop it, use `systemctl --user stop rigdeck`.

A deck that was just plugged in stays black for a few seconds while it
starts up, then shows a dim "elgato" logo. Drawing on it before then can
leave the display garbled, so rigdeck waits until the deck has been plugged
in for six seconds (`--settle SECONDS` changes it). A restart with the deck
already plugged in does not wait.

Its messages go to the journal: `journalctl --user -u rigdeck`.

### Radios

- **sdroxide** — the first supported radio. It serves the rigctld protocol
  itself: turn on the Hamlib rigctld server on its **Servers** tab (port 4532,
  off by default), then start rigdeck.
- **Any radio Hamlib supports** — start Hamlib's own daemon next to rigdeck,
  with the radio's model number and port, for instance
  `rigctld -m 3073 -r /dev/ttyUSB0`. This path has only been tried with
  Hamlib's dummy radio (`rigctld -m 1`), not with real hardware.

### Controls

| Control | Turn | Push |
|---|---|---|
| Dial 1 | Tune, by the current step | Next step: 10 Hz, 100 Hz, 1 kHz, 10 kHz, 100 kHz, 1 MHz |
| Dial 2 | Volume | Mute on or off; held two seconds, quit |
| Dial 3 | Filter width | Back to the mode's default width |
| Dial 4 | RF gain or squelch | Switch between RF gain and squelch |

The upper keys select the mode. Each key holds a group of related modes, shown one
over the other: a first press recalls the mode last used in the group, and
further presses step through the group. The key of the current mode is
outlined in blue, and on every key the mode it stands for is drawn larger.

| Key | Choices | Sent to the rig |
|---|---|---|
| 1 | CWL / CWU | `CWR`, `CW` |
| 2 | LSB / USB | `LSB`, `USB` |
| 3 | AM / SAM | `AM`, `SAM` |
| 4 | WFM / NFM | `WFM`, `FM` |
| 5 | VFO A / VFO B | `VFOA`, `VFOB` |
| 6 | ANF on / off | function `ANF` |
| 7 | AGC: off, fast, medium, slow | level `AGC`: 0, 2, 5, 3 |
| 8 | Next page | nothing |

Key 5, the first of the lower row, switches between the two VFOs and shows
which one is in use. It is dimmed when the rig does not report its VFO.

Key 8 shows the next page of keys and stays in place on every page. It is
labelled with the page it leads to: `BANDS` / `MEM` on page 1, `VFO` /
`MODE` on page 2. The
dials and the touch strip are the same on every page. The table above is
page 1; page 2 changes band:

| Key | Function | Sent to the rig |
|---|---|---|
| 1 | Amateur band ▲ | a frequency |
| 5 | Amateur band ▼ | a frequency |
| 2 | Broadcast band ▲ | a frequency |
| 6 | Broadcast band ▼ | a frequency |

Each pair sits one key over the other. rigdeck works out the band changes
itself and only sends the rig a frequency, so they work the same on any
radio.

- **Amateur bands (HAM):** 160 m to 70 cm. The mode is kept.
- **Broadcast bands (BCB):** long wave (region 1 only), medium wave, the
  short-wave bands from 120 m to 11 m, and FM. The mode is kept, except that
  arriving on the FM band selects WFM and leaving it in WFM selects AM.
- **Last frequency:** rigdeck remembers the last frequency used on each
  band, however it was tuned, and comes back to it. A band not visited yet
  starts in its middle. The memory is saved two seconds after the last
  change, in `~/.local/state/rigdeck/bands` (or under `$XDG_STATE_HOME`),
  and read back at startup. It is kept per region.

The band limits are those of the ITU region given with `--region`. They are
regional outlines: national rules differ in places.

Key 6 turns the automatic notch filter on or off, and key 7 steps through the
AGC settings. Each shows its current value and is outlined in blue while the
setting is on.

sdroxide answers `CW` for both CW sidebands; the key then keeps showing the
sideband that was chosen.

The touch strip shows, above each dial:

1. the mode over the frequency and the tuning step;
2. the volume, as a row of green LEDs that go dark when muted;
3. the IF filter width, as a bar drawn against a white mark for the
   carrier: in the middle for AM and FM, with the width on both sides of
   it, and near the start for CW and SSB, with the width to its right;
4. the S-meter, as a row of LEDs (green up to S9, red above), with the RF
   gain or the squelch, whichever the fourth dial currently sets.

Volume, RF gain and squelch move by 1 % per click. A radio may keep a level
in coarser steps: sdroxide holds the RF gain of an SDRplay receiver in
twenty, so it changes about every third click.

The default widths the third dial comes back to are rigdeck's own: 500 Hz
for CW, 2.7 kHz for SSB, 6 kHz for AM and SAM, 16 kHz for NFM and 192 kHz
for WFM.

## Protocol notes

The `protocol` module holds the wire format, with no I/O, so it can be reused
or tested on its own.

- Input reports start with `0x01`, followed by a type byte: `0x00` keys,
  `0x02` touch strip, `0x03` dials.
- Images are sent as JPEG, split over 1024-byte output reports: `0x02 0x07`
  for a key (8-byte header), `0x02 0x0c` for the touch strip (16-byte header).
  No rotation or mirroring is needed.
- Brightness is a 32-byte feature report, `0x03 0x08 <percent>`.
- `reset()` writes an image report that is just `0x02` and zeros, which ends
  any image transfer left half-done, then sends the feature report
  `0x03 0x02`, which blanks the keys and the touch strip. rigdeck calls it on
  startup. It does not clear a display that ghosts the bottom row of keys
  into the touch strip; only unplugging the deck has.

## Status

The protocol was worked out against a real Stream Deck Plus: key, dial and
touch reports were captured from it, and key images, touch strip images and
brightness changes were confirmed on its screen. Key numbering, the sign of
dial rotation and the three touch gestures (tap, long press, drag) were
checked the same way.

## License

[MIT](LICENSE)
