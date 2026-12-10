# Developer notes

Working notes for rigdeck. They record what was learned about the radios'
control commands on 2026-12-07, and where rigdeck stood on 2026-12-08.

## Contents

- [Summary](#summary)
- [Current state of rigdeck](#current-state-of-rigdeck)
- [Commands by function](#commands-by-function)
- [Modes](#modes)
- [Design implications](#design-implications)
- [sdroxide in detail](#sdroxide-in-detail)
- [Adding modes to sdroxide's rigctld server](#adding-modes-to-sdroxides-rigctld-server)
- [Yaesu FTX-1 in detail](#yaesu-ftx-1-in-detail)
- [ELAD FDM-DUO in detail](#elad-fdm-duo-in-detail)
- [Sources and confidence](#sources-and-confidence)

## Summary

Three radios were compared: **sdroxide** (software, the one rigdeck supports
today), the **Yaesu FTX-1** and the **ELAD FDM-DUO**.

- sdroxide is controlled through the rigctld network protocol, which it
  serves itself. rigdeck speaks that protocol directly.
- The FTX-1 and the FDM-DUO each have a native serial CAT protocol of
  two-letter commands ended by `;`. Hamlib has a backend for both
  (models 1051 and 33001), so both can in principle be reached through
  Hamlib's `rigctld` daemon with no change to rigdeck.
- **The Hamlib backend for the FDM-DUO does not match ELAD's manual.** It
  sends Kenwood TS-480 commands that the FDM-DUO accepts but ignores. Going
  through `rigctld` for that radio would leave controls such as the volume
  doing nothing. See [Design implications](#design-implications).
- The Hamlib backend for the FTX-1 is marked **Beta** in Hamlib 4.7.2.

Nothing in the FTX-1 and FDM-DUO columns has been tried on a radio.

## Current state of rigdeck

As of 2026-12-08. rigdeck has only been run against sdroxide.

### Options

| Option | Purpose |
|---|---|
| `--rig HOST:PORT` | rigctld-compatible server. Default `127.0.0.1:4532`. |
| `--region 1\|2\|3` | ITU region for the band tables. Default 2. |
| `--brightness PERCENT` | Brightness at startup. Default: left as it is. |
| `--font FILE` | Font for the display. Default: `fc-match sans:bold`. |

### Source files

| File | Holds |
|---|---|
| `main.rs` | Options, key and dial handling, pages, what each key shows |
| `modes.rs` | Mode groups and the memory of each mode key |
| `bands.rs` | Band tables per ITU region, last frequency of each band |
| `store.rs` | Band memory file: read at startup, written after changes |
| `worker.rs` | Thread that owns the rig: commands, polling, reconnection |
| `level.rs` | Fine steps of a level that the rig rounds to coarser ones |
| `rigctl.rs` | Client for the rigctld protocol |
| `ui.rs` | Drawing of the keys and of the touch strip |

### Keys, page 1

| Key | Function | How it works |
|---|---|---|
| 1 | CWL / CWU | Mode group: `CWR`, `CW` |
| 2 | LSB / USB | Mode group: `LSB`, `USB` |
| 3 | AM / SAM | Mode group: `AM`, `SAM` |
| 4 | WFM / NFM | Mode group: `WFM`, `FM` |
| 5 | VFO A / VFO B | `V VFOA` / `V VFOB`, read with `v` |
| 6 | ANF | `U ANF 0` / `U ANF 1` |
| 7 | AGC | `L AGC`: 0 off, 2 fast, 5 medium, 3 slow, in that order |
| 8 | BANDS / MEM | Shows page 2; sends nothing |

- **Mode groups** (`modes.rs`): a first press recalls the mode last used in
  the group, further presses step through it. The two modes are drawn one
  over the other, the chosen one larger.
- **Pinned choice:** a variant chosen from the key stays on display until the
  rig reports that very mode or leaves the group. This is what keeps CWL
  shown while sdroxide answers `CW` for both sidebands.
- **Active keys** keep the dark background and get a blue outline with
  rounded corners: the key of the current mode, ANF when on, AGC when not
  off.
- **Dimmed keys:** the VFO key when the rig does not report its VFO, the AGC
  key when it does not report its AGC.

### Keys, page 2

| Key | Function | How it works |
|---|---|---|
| 1 | HAM ▲ | Frequency from rigdeck's amateur table and memory |
| 5 | HAM ▼ | Frequency from rigdeck's amateur table and memory |
| 2 | BCB ▲ | Frequency from rigdeck's broadcast table and memory |
| 6 | BCB ▼ | Frequency from rigdeck's broadcast table and memory |
| 3, 4, 7 | empty | |
| 8 | VFO / MODE | Shows page 1; sends nothing |

- **Pages:** there are two. The page key is in the same place on every page
  and works without a rig. It names the page a press leads to: `BANDS` over
  `MEM` on page 1, `VFO` over `MODE` on page 2. Nothing for memories exists
  yet; the name anticipates it. Dials and touch strip do not change with the
  page. Each band pair is one key over the other.
- **Band keys never use the rig's own band change.** rigdeck picks the
  band from its tables and sends a frequency (`F`). `G BAND_UP` /
  `G BAND_DOWN` were used at first and dropped: sdroxide refuses them
  outside the amateur bands, the FDM-DUO has none, and rigdeck could not
  give them its own memory. The amateur keys keep the mode; the broadcast
  keys too, except WFM on arriving on the FM band and AM on leaving it in
  WFM.
- **Last frequency per band** (`bands::Memory`): every pass of the main
  loop notes the displayed frequency for the band it falls in, so tuning by
  dial, by band key or on the radio all count. A band key lands on that
  frequency, or on the band's middle if the band was not visited. Amateur
  and broadcast bands have separate memories; both VFOs share them. Only
  the frequency is remembered, not the mode.
- **Band memory on disk** (`store.rs`): `$XDG_STATE_HOME/rigdeck/bands`, or
  `~/.local/state/rigdeck/bands`. Plain text, one line per band:
  `R2 ham 14000000 14074000` (region, `ham` or `bcb`, lower edge of the
  band, frequency). Read at startup, written two seconds after the last
  change, by replacing the file in one step. Each region keeps its own
  lines, and it is also written on a clean exit.
- **Band tables** (`bands.rs`) exist per ITU region. Amateur: 160 m to
  70 cm, 60 m included. Broadcast: long wave (region 1 only), medium wave,
  120 m to 11 m, FM. Regional differences that are encoded: 160, 80, 40,
  6, 2 m and 70 cm for amateurs; long wave, medium wave, 75 m (absent in
  region 2), 41 m and FM for broadcast. The landing frequency is the middle
  of the band on a multiple of 5 kHz.
- **The band edges were written from memory** of the ITU allocations and
  IARU band plans, not checked against a source, and national rules differ
  (60 m, 6 m, 70 cm and FM especially). Check them before relying on them.
- **Arrows** on the band keys are drawn as triangles: Noto Sans Bold has no
  arrow glyphs.

### Dials and touch strip

| Dial | Turn | Push | Zone above it |
|---|---|---|---|
| 1 | Tune by the step | Next step, 10 Hz to 1 MHz | Mode, frequency, step |
| 2 | Volume | Mute; held 2 s, quit | `VOLUME`, LEDs, percentage or `MUTE` |
| 3 | Filter width | Mode's default width | `IF WIDTH`, gauge with carrier mark, width |
| 4 | RF gain or squelch | Switch between the two | S reading, LEDs, RF gain or squelch |

- **Three rows, shared by the four zones:** a label row (30 px), a gauge row
  and a value row (26 px). The frequency sits on the gauge row, in amber.
- **Mode name:** the key's name where there is one (CWL rather than `CWR`),
  the rig's name otherwise, so a mode with no key is still shown.
- **Gauge row, by zone:** the frequency; fifteen green LEDs for the volume;
  a bar with a carrier mark for the IF width; fifteen LEDs, nine green and
  six red, for the signal.
- **IF width gauge:** a bar against a white mark for the carrier. For AM
  and FM modes the mark is in the middle and the width grows on both sides
  of it; for CW, SSB and everything else it is near the start and the
  width grows to its right (for LSB too, though that filter lies below the
  carrier). That mark sits 14 px in from the start of the 160 px gauge
  (`CARRIER_INSET` in `ui.rs`), moved from 8 px at the user's request. The scale is logarithmic, 50 Hz to 250 kHz, the same for every
  mode: about a quarter for 500 Hz, half for 2.7 kHz, nearly full for WFM.
- **Default width** (`modes::default_width`): the push of the filter dial
  sends rigdeck's own width for the mode (CW 500, SSB 2700, AM/SAM 6000, FM
  16000, WFM 192000, PKT 3100 Hz). It used to send passband 0, which did
  nothing on sdroxide: asked for the default width in the mode it is
  already in, sdroxide keeps the current width (`M SAM 0` left 1500 Hz in
  place).
- **Fourth dial:** a push switches it between RF gain (`L RF`) and squelch
  (`L SQL`, 0 to 1, checked on sdroxide). The zone's bottom line shows the
  one in use. The choice is not kept across restarts.
- **Signal meter:** a row of fifteen LEDs on the gauge row, nine green for
  S1 to S9 and six red for S9+10 to S9+60, the unlit ones dimmed. It
  replaced a plain bar.
- **Volume:** the same row of fifteen LEDs, all green, lit in proportion
  to the volume (at least one above zero) and all unlit while muted.
- **Level dials** (`level.rs`): volume, RF gain and squelch move by 1 % per
  click. The clicks add up on rigdeck's side until the rig's value moves,
  because a rig may round the level: sdroxide keeps the RF gain in steps
  of 1/19, so about three clicks pass before it changes, and the display
  shows the rig's rounded value in between.
- **Filter dial:** steps of 50 Hz in CW, 100 Hz otherwise, and 1 kHz above
  20 kHz; its ceiling is 250 kHz so that WFM's 192 kHz is not clamped.

### Quitting and the service

- **Clean exit:** holding the volume dial for two seconds, or SIGINT,
  SIGTERM or SIGHUP, ends the main loop. rigdeck then saves the band memory
  and blanks the keys and the touch strip. The signal handler only sets a
  flag, read by the main loop every 15 ms.
- **Mute is acted on at release** of the volume dial, not at press, so that
  a hold does not also mute.
- **Service** (`rigdeck/rigdeck.service`): a systemd user unit bound to
  `dev-streamdeckplus.device` (`BindsTo=`, `WantedBy=`), which the udev rule
  `rigdeck/70-streamdeck-plus.rules` creates by tagging the deck's hidraw
  node `systemd` with the symlink `/dev/streamdeckplus`. Plugging the deck in
  starts rigdeck and unplugging it stops it; `Restart=always` brings it back
  after the long press. Until 2026-12-10 the unit had no device binding and
  retried an absent deck every three seconds, which logged some 17,000
  restarts in a day. Nothing in the repository installs either file; the
  README gives the commands.
- **Start-up wait** (`rigdeck/src/startup.rs`): a deck enumerates at once
  but stays black for a few seconds before its firmware shows a dim
  "elgato" logo on the strip. The old retry loop opened it within a second
  and drew during that time, which is suspected (not proven) to cause the
  fault where the strip shows ghosted, mirrored images of keys 4–7, cleared
  only by unplugging; the reset command did not clear it. rigdeck now waits
  until the deck is `--settle` seconds old (default 6), measured from the
  `I:` line (CLOCK_MONOTONIC, µs) of its udev database entry
  `/run/udev/data/c<major>:<minor>`. An older deck is used at once.
- **On the development machine** the service is installed and enabled, with
  `--region 2 --brightness 70` on its `ExecStart` line, and runs the binary
  from `cargo install --path rigdeck`. After a code change: install again,
  then restart the service. `cargo run -p rigdeck` must not be used while
  the service runs, as both would drive the deck.
- A deck that is unplugged still ends rigdeck with an error, without the
  clean exit: the band memory of the last two seconds is then lost.

### Polling

Every 150 ms: frequency and signal strength. Every 600 ms: VFO, mode and
width, volume, RF gain, squelch, mute, ANF, AGC. After a change of VFO or
mode, everything is read back at once. Whatever the rig refuses to report is no
longer asked for.

### Left out, and open questions

- **Confirmed through the service:** it starts rigdeck, connects to
  sdroxide, and a `systemctl --user restart` goes through the clean exit
  (`stopping` in the journal).
- **Confirmed on the deck by the user (2026-12-08):** the squelch on the
  fourth dial, the width reset on the filter dial, the band keys, and the
  look of the LED signal meter.
- **Not confirmed working**, as no result of trying them was recorded: the
  long press on the volume dial, the 1 % steps of the level dials (and
  the RF gain moving after about three clicks), the band memory across a
  restart, the jump to FM and its switch to WFM, and 2 m and 70 cm. The
  volume LEDs, the carrier mark and the page key names were installed and
  looked at by the user, who asked for one adjustment (the mark) and then
  had them committed, without saying more.
- **Ideas not taken up yet:** mirroring the width to the left of the mark
  for LSB and CWL; a scale per mode for the width gauge instead of one
  logarithmic scale; remembering the mode per band; memories on page 2,
  which the `MEM` label announces.
- **LNA and IF gain in dB were asked for and dropped.** sdroxide's rigctld
  server has no such levels (`LNA`, `IF`, `PREAMP`, `ATT` answer
  `RPRT -11`). The only place found is sdroxide's own
  `~/.config/sdroxide/session.json` (`gains`: `LNA` and `IF` in dB), which
  it rewrites about every ten seconds, too slowly for a display that
  follows the dial. See [sdroxide in detail](#sdroxide-in-detail).
- **Removed keys:** DATAL/DATAU (`PKTLSB`, `PKTUSB` work on sdroxide), and
  DRM/RADE and PKTHF/PKT, which sdroxide's rigctld server cannot select.
  Narrow FM is back, on the WFM key. The old band keys (one per band) are
  gone.
- **Modes sdroxide accepts that have no key:** `DSB` is a real mode of its
  own. `RTTY`, `RTTYR`, `PSK`, `PSKR` and `SPEC` are accepted, but what they
  select was not read back; they may be aliases, as `CWR` is.
- **Reaching DRM, HD Radio, RADE and packet** needs a change to sdroxide's
  rigctld server; Hamlib does not have to change. It was studied on
  2026-12-08 and put off by the user ("not now"). See
  [Adding modes to sdroxide's rigctld server](#adding-modes-to-sdroxides-rigctld-server).
- **Other radios:** see [Design implications](#design-implications). The VFO,
  ANF and AGC keys all use commands the FTX-1 has; Hamlib's backend for the
  FDM-DUO sends AGC and notch commands the radio ignores.

## Commands by function

sdroxide cells are rigctld commands: lowercase reads, uppercase sets. The two
other columns are native CAT mnemonics. An empty cell means the radio has no
such command.

| Function | sdroxide | Yaesu FTX-1 | ELAD FDM-DUO |
|---|---|---|---|
| VFO A frequency | `f` / `F` | `FA` | `FA` |
| VFO B frequency | `V VFOB` then `f` / `F` | `FB` | `FB` |
| Mode | `m` / `M` | `MD` | `MD` |
| Filter width | `m` / `M` (in Hz) | `SH` (table index), `NA` | `RF` (table index) |
| IF shift | | `IS` | |
| Select VFO | `v` / `V` | `VS` | `FR` |
| Swap VFOs | `G XCHG` | `SV` | |
| Copy VFO | `G CPY` | `AB`, `BA` | `VE` |
| Split | `s` / `S` | `ST`, `FT` | `SP` |
| RIT | `j` / `J` | `CF` | `RT`, `RV`, `RC` |
| XIT | `z` / `Z` | `CF` | |
| PTT | `t` / `T` | `TX`, `MX` | `TX`, `RX` |
| Volume | `l AF` / `L AF` | `AG` | `VM` |
| Mute | `u MUTE` / `U MUTE` | | |
| RF gain | `l RF` / `L RF` | `RG` | `GC1` + `GS1` (manual gain) |
| Squelch | `l SQL` / `L SQL` | `SQ` | `SQ` |
| Mic gain | `l MICGAIN` / `L MICGAIN` | `MG` | `MG` |
| RF power | `l RFPOWER` / `L RFPOWER` | `PC` | `TQ`, `TP` |
| AGC | `l AGC` / `L AGC` | `GT` | `GC0` + `GS0`, `TH` |
| Preamp | | `PA` | |
| Attenuator | | `RA` | `AT` |
| Noise blanker | `u NB` / `U NB` | `NL` | `NK` |
| Noise reduction | `u NR` / `U NR`, `l NR` / `L NR` | `RL` | `NC` |
| Auto notch | `u ANF` / `U ANF` | `BC` | `NO` |
| Manual notch | | `BP` | |
| Contour / APF | | `CO` | |
| S-meter | `l STRENGTH` | `SM` | `SM`, `RI` |
| TX meters (power, SWR…) | | `RM` | `FP`, `RP`, `WR` |
| Band up / down | `G BAND_UP`, `G BAND_DOWN` | `BU`, `BD` | |
| Direct band select | | `BS` | |
| Tuning step | | `FN`, `EO` | `SI` |
| Dial lock | | `LK` | |
| Tuner / tune carrier | `G TUNE` | `AC` | `TX2` |
| Power on / off | `\get_powerstat` | `PS` | |
| CW speed | | `KS` | `CS` |
| CW pitch | | `KP` | `PI` |
| Break-in | | `BI`, `SD` | `CD` (delay only) |
| CW memory playback | | `KY`, `KM` | `SW`, `CM` |
| VOX | | `VX`, `VG`, `VD` | |
| Speech compressor | | `PR`, `PL` | `CG` |
| TX monitor | | `ML` | |
| Voice memory playback | `\send_voice_mem` | `PB` | |
| Memory channels | | `MC`, `CH`, `VM`, `MA`, `AM` | `MC`, `MR`, `MW` |
| CTCSS / DCS, repeater shift | | `CT`, `CN`, `OS` | |
| Whole status in one read | | `IF`, `OI`, `RI` | `IF`, `GI` |
| Identification | `_` | `ID` | `ID` |
| Pushed updates (no polling) | | `AI` | |

## Modes

| Radio | Modes |
|---|---|
| sdroxide | AM, CW, USB, LSB, RTTY, FM, WFM, CWR, RTTYR, PKTLSB, PKTUSB, SAM, DSB, PSK, PSKR, SPEC |
| FTX-1 | LSB, USB, CW-U, CW-L, FM, FM-N, AM, AM-N, RTTY-L, RTTY-U, DATA-L, DATA-U, DATA-FM, DATA-FM-N, PSK, C4FM-DN, C4FM-VW |
| FDM-DUO | LSB, USB, CW, CWR, FM, AM |

Common to all three: LSB, USB, CW, CW reverse, FM, AM.

## Design implications

- **FDM-DUO through Hamlib is unreliable.** Hamlib's backend is a lightly
  edited Kenwood TS-480 copy. It sends `AG`, `RG`, `PC`, `GT`, and on/off
  `NB`, `NR`, `BC`, `VX`. ELAD's manual lists these as compatibility
  commands that have no effect, or as read-only. Hamlib also advertises no
  `STRENGTH` level for this radio, so rigdeck would show no S-meter.
  Frequency, mode, VFO, split, RIT and PTT use real commands and should work.
- **FTX-1 through Hamlib is Beta.** The backend covers most of the table,
  including the levels and functions rigdeck uses today.
- **Units differ.** sdroxide takes the filter width in Hz and levels as 0 to
  1. Both radios use table indexes for the filter width, and their own level
  ranges: 0–255 on the FTX-1, mostly 0–10 or 0–100 on the FDM-DUO.
- **On/off and level are often one command** on the two radios (noise
  blanker, noise reduction: level 0 means off). sdroxide separates the
  on/off function from the level.
- **Only the FTX-1 can push changes** (`AI`). sdroxide and the FDM-DUO must be
  polled.
- **Mute exists only on sdroxide.** On the radios, the nearest equivalent is
  setting the volume to zero and remembering the previous value.
- **Band up / down is missing on the FDM-DUO**, and sdroxide refuses it
  outside the amateur bands. rigdeck changes band by setting the frequency
  from its own tables, so it does not depend on it.

The open question these notes are meant to inform: keep a single rigctld
client and accept Hamlib's coverage of each radio, or give rigdeck a radio
abstraction with native CAT drivers where Hamlib falls short (the FDM-DUO at
least).

## sdroxide in detail

sdroxide 1.8.0 serves the rigctld protocol on port 4532 (Servers tab, off by
default). It identifies itself to Hamlib as model 2 (NET rigctl).

What its server reported:

- **VFO mode:** `\chk_vfo` answers `0`, so commands take no VFO argument.
- **Frequency range:** 1 kHz to 2 GHz.
- **Default filter width per mode:** USB/LSB 2700 Hz, CW/CWR 500 Hz, AM/SAM
  6000 Hz, FM 16000 Hz, PKTUSB/PKTLSB 3100 Hz.
- **RIT / XIT range:** ±9999 Hz.
- **Levels:** `AF`, `RF`, `SQL`, `MICGAIN`, `RFPOWER`, `NR` as 0 to 1 with six
  decimals; `AGC` as Hamlib's number (0 off, 2 fast, 5 medium, 3 slow);
  `STRENGTH` in dB relative to S9 (read-only).
- **Functions:** `NB`, `NR`, `ANF`, `MUTE`.
- **VFO operations:** `CPY`, `XCHG`, `BAND_UP`, `BAND_DOWN`, `TUNE`, `TOGGLE`.
- **VFO select:** `V VFOA` / `V VFOB`; `v` reads it back, and `f` and `m` then
  follow the selected VFO.
- **Split:** `s` / `S`, with the transmit frequency on `i` / `I` and the
  transmit mode on `x` / `X`.
- **Other reads that work:** `_` (returns `sdroxide 1.8.0`), `\get_powerstat`.

What it refuses:

- An unsupported level or function answers `RPRT -11`. This was the case for
  the levels `PREAMP`, `ATT`, `IF`, `CWPITCH`, `KEYSPD`, `NOTCHF`, `NB`,
  `COMP`, `SWR`, `ALC`, `RFPOWER_METER`, `MONITOR_GAIN`, `VOXGAIN`, `RAWSTR`,
  and the functions `COMP`, `VOX`, `LOCK`, `TUNER`, `RIT`, `XIT`, `APF`, `MN`,
  `MON`, `BC`.
- An unsupported command answers `RPRT -1`: tuning step (`n`), antenna (`y`),
  CTCSS (`c`), memory (`e`), repeater shift (`r`), repeater offset (`o`),
  `\get_dcd`.
- The `?` argument that lists valid tokens on a real rigctld (`l ?`, `u ?`)
  is not supported.
- `\send_voice_mem` is described in sdroxide's manual, but the server reports
  `has_send_voice_mem=0`. Not tried.

Band up and down, tried on the running server:

- From 14.257 MHz, `G BAND_UP` went to 18.160 then 21.250 MHz, and
  `G BAND_DOWN` came back the same way: sdroxide remembers a frequency per
  band.
- From 13.570 MHz (a broadcast band) both are refused with `RPRT -9`. They
  only work from inside an amateur band.

AGC, tried with `L AGC n` for n from 0 to 7: only 0 (off), 2 (fast), 5
(medium) and 3 (slow) exist. 1 reads back as 2, 4 and 6 as 5, 7 as 3.

RF gain and squelch, tried on the running server with an SDRplay receiver:

- `L RF` moves the receiver's LNA state: the level is quantised to twenty
  values, n/19 (0.5 reads back 0.526316). It does not touch the IF gain.
  `session.json` showed LNA 0 dB at 1.0 and went down to at least −19 dB
  as the level was lowered; the file lags, so no exact mapping was taken,
  and it depends on the receiver and the band anyway.
- `L SQL` takes 0 to 1 and reads back as sent.

Filter width: `M <mode> 0` in the mode the rig is already in keeps the
current width (`M SAM 0` left 1500 Hz in place). The default width only
comes with a change of mode, and sdroxide then recalls the width last used
in that mode (SAM came back at 10000 Hz, not the advertised 6000).

Mode selection, tried with `M <mode> 0` on the running server:

- Accepted and read back as sent: `CW` (500 Hz), `SAM` (10000), `WFM`
  (192000), `FM` (16000), `PKTLSB` (3000), `PKTUSB` (3000).
- `CWR` is accepted but reads back as `CW`: sdroxide has a single CW mode.
- `PKTFM` is accepted but reads back as `FM`.
- Refused with `RPRT -1`: `DRM`, `HD`, `HDRADIO`, `RADE`, `FREEDV`, `PKT`,
  `PACKET`, `DD`, `C4FM`. sdroxide has HD Radio, DRM, FreeDV and packet
  modes of its own, but its rigctld server cannot select them.
- Its TCI server (port 50001) announces
  `modulations_list:lsb,usb,cw,am,sam,nfm,wfm,digu,digl,dsb`, so TCI does not
  reach those modes either.
- A mode read just after a set can still return the old mode for a moment.

Notes from sdroxide's manual:

- Every digital mode (FT8, FT4, PSK…) is reported as `PKTUSB`.
- `RF` is the front-end gain behind the top bar's Gain slider; a radio with
  no settable RX gain has no `RF` level.
- `U NR 1` restores the NR engine and strength last used; the `NR` level sets
  only the strength (a third, two thirds, 1).
- "Allow clients to transmit" must be on for PTT and the voice keyer.

## Adding modes to sdroxide's rigctld server

Studied on 2026-12-08 by reading sdroxide's source; nothing was changed.
The user decided not to do it for now.

**Why Hamlib is not involved.** rigdeck does not use the Hamlib library. It
sends text to sdroxide's own rigctld server, which is sdroxide's code. Mode
names are strings on the wire and rigdeck checks them against no list. So
only sdroxide, and then rigdeck, have to change.

**Where the source is.** `~/Workspace/GitSpace/sdroxide` (capital S in
`GitSpace`). Upstream is `dividebysandwich/sdroxide`; the user's fork is the
remote `fork`, `dielectric-coder/sdroxide`. On that day the checkout was on
the branch `smeter-led-bargraph` with two uncommitted files in
`crates/sdroxide-ui`. The installed sdroxide 1.8.0 would have to be rebuilt
to carry any change.

**The code, all in the crate `sdroxide-rigctld`:**

- `from_hamlib_mode` (`src/state.rs`) turns a name from the wire into
  sdroxide's `Mode`. It knows only Hamlib names, plus a few aliases
  (`DIGU`, `DATA-U`…). That is why `DRM`, `HD`, `RADE` and `PKT` were
  refused.
- `to_hamlib_mode` (same file) gives the name answered to `m`. It only ever
  answers names Hamlib can parse back, on purpose: `Drm` as `AM`, `HdRadio`
  as `WFM`, `Packet` and `Aprs` as `PKTFM`, `Rade`, `PacketHf` and every
  digital-engine mode as `PKTUSB`. A test,
  `every_mode_reports_a_name_hamlib_can_parse_back`, guards this.
- `set_mode` (`src/proto.rs`) treats a request for the mode it already
  *reports* as a success that changes nothing. WSJT-X reads the mode and
  re-sends it every few seconds; without the rule a running FT8 session
  would be switched to plain DIGU. Only a new width is applied, and never
  for a `PKT` name.
- `MODE_MASK` and `dump_state` (`src/proto.rs`) advertise the modes as
  Hamlib bits. There are no bits for the new modes; rigdeck does not read
  them, so nothing to do there.
- `Session` (`src/proto.rs`) is the per-connection state. It already holds
  one switch, `vfo_opt`, set by `\set_vfo_opt`.

The internal modes wanted all exist: `Drm`, `HdRadio`, `Rade`, `Packet`,
`PacketHf`, and `Digu` / `Digl` for DATAU / DATAL.

**What would have to change in sdroxide:**

1. Accept the names: add `DRM`, `HD`, `RADE`, `PKT`, `PKTHF` to
   `from_hamlib_mode`. About five lines and tests.
2. Report the real mode, but only to a client that asks. Step 1 alone
   leaves two faults for rigdeck: in DRM, `m` still answers `AM`, so the AM
   key would be outlined; and because of the "changes nothing" rule,
   `M AM` sent while in DRM is ignored, so DRM could not be left directly.
   The way out is a second switch in `Session`, set by a command Hamlib
   does not have, after which that connection gets and compares true mode
   names. WSJT-X and other Hamlib clients never send it and see no
   difference. Estimated at 50 to 100 lines with tests; an estimate only.

**What would have to change in rigdeck:** send the switch at connection and
carry on if it is refused (an older sdroxide, Hamlib's own `rigctld`), put
the modes on keys in `modes.rs`, and give them default widths.

**Hamlib, if ever wanted** so that `rigctl`, WSJT-X or fldigi can select
these modes: Hamlib 4.7.2 uses mode bits 0 to 46 and leaves 47 to 62 free.
It has no DRM, HD Radio, FreeDV / RADE or plain packet mode, and silently
ignores a name it does not know (`M DRM` through `rigctl -m 1` changed
nothing). The work is a constant per mode in `rig.h` and its name in the
mode table; the cost is getting it accepted upstream and released.

**TCI was considered and set aside:** its modulation names are free-form,
so sdroxide could list more of them, but rigdeck would need a TCI client.

**Not checked:** whether selecting these modes through `Command::SetMode`
from the rigctld server starts their decoders as the user interface does.

Two things seen in passing that explain earlier observations:

- In `set_mode`, a width of 0 means "leave the filter alone". That is why
  `M SAM 0` did not reset the width, and it is intended.
- Band up and down (`step_band`) only step through the amateur bands of the
  region's band plan, which is why they were refused from a broadcast band.

## Yaesu FTX-1 in detail

Syntax: two-letter mnemonic, fixed-width parameters, `;`. Most per-receiver
commands take a first parameter `0` for the MAIN side and `1` for the SUB
side. The read form is the mnemonic (plus that parameter where it exists)
and `;`. Default 38400 bps 8N1 on the CAT-1 port. CAT needs MAIN firmware
1.08 or later. Page numbers are those of the CAT manual.

| Function | Command and format |
|---|---|
| Frequency | `FA014074000;` MAIN, `FB…;` SUB — 9 digits, Hz, 30 kHz to 470 MHz (p.16) |
| Mode | `MD02;` = MAIN, USB. Codes: 1 LSB, 2 USB, 3 CW-U, 4 FM, 5 AM, 6 RTTY-L, 7 CW-L, 8 DATA-L, 9 RTTY-U, A DATA-FM, B FM-N, C DATA-U, D AM-N, E PSK, F DATA-FM-N, H C4FM-DN, I C4FM-VW (p.19) |
| Filter width | `SH0017;` — index 00–23, 00 = mode default. `NA01;` narrow on (p.24, p.20) |
| IF shift | `IS00+1000;` — 0 to ±1200 Hz in 20 Hz steps (p.17) |
| VFO select | `VS0;` / `VS1;`. Swap `SV;`. Copy `AB;` (MAIN to SUB), `BA;`. Dual receive `FR00;` / `FR01;` |
| Split | `ST0;` / `ST1;`; transmit side `FT0;` / `FT1;` (p.25, p.16) |
| Clarifier (RIT/XIT) | On/off `CF00010000;` (RX on, TX off); offset `CF001+0500;`, 0–9999 Hz, shared by RX and TX (p.8) |
| PTT | `TX1;` / `TX0;`; read answers 0, 1 or 2 (keyed from the radio). MOX `MX1;` |
| Volume | `AG0128;` — 000–255 (p.6) |
| RF gain | `RG0128;` — 000–255 (p.22) |
| Squelch | `SQ0128;` — 000–255 (p.24) |
| Mic gain | `MG050;` — 000–100 (p.19) |
| RF power | `PC1xxx;` field head, `PC2xxx;` SPA-1 amplifier (p.21) |
| AGC | `GT0n;` — 0 off, 1 fast, 2 mid, 3 slow, 4 auto; read may answer 4/5/6 for auto-fast/mid/slow (p.17) |
| Preamp | `PA0n;` HF/50 (0 IPO, 1 AMP1, 2 AMP2), `PA1n;` VHF, `PA2n;` UHF (p.21) |
| Attenuator | `RA00;` / `RA01;` (p.22) |
| Noise blanker | `NL0nnn;` — 000 off, 001–010 level (p.21) |
| Noise reduction | `RL0nn;` — 00 off, 01–10 level (p.23) |
| Auto notch | `BC00;` / `BC01;` (p.7) |
| Manual notch | On/off `BP00001;`; frequency `BP01150;` = 1500 Hz, 10–3200 Hz (p.7) |
| Contour / APF | `CO` — contour on/off and frequency, APF on/off and frequency (p.8) |
| S-meter | `SM0;` → `SM0nnn;`, 000–255 (p.24) |
| Meters | `RMn;` — 3 COMP, 4 ALC, 5 PO, 6 SWR, 7 Id, 8 Vd; raw 000–255 (p.23) |
| TX monitor | On/off `ML0001;`; level `ML1nnn;` 000–100 (p.19) |
| Band | `BU0;` up, `BD0;` down. Direct `BS0nn;` — 00 1.8 MHz … 09 28, 10 50, 13 144, 14 430 (p.7) |
| Tuning | `FN0;` normal, `FN1;` fine, `FN2;` fast. `EO00+0100;` = MAIN up 100 Hz. `UP;` / `DN;` |
| Dial lock | `LK0;` / `LK1;` (p.18) |
| Tuner | `AC001;` internal on, `AC003;` start tuning (p.6) |
| Power | `PS0;` off (p.22) |
| CW | Speed `KS020;` 4–60 WPM; pitch `KPnn;` = 300 + 10·n Hz; keyer `KR1;`; break-in `BI1;`, delay `SDnn;` |
| CW memories | Write `KMn<text>;` (up to 50 characters); play `KY0n;`, stop `KY00;` |
| VOX | `VX1;`; gain `VG050;`; delay `VDnn;` (p.26) |
| Compressor | `PR02;` on, `PR01;` off (note 1/2, not 0/1); level `PL050;` (p.22) |
| Voice memory | `PB0n;` plays message n and transmits; `PB00;` stops (p.21) |
| Memories | Select `MC…;`; up/down `CH0;` / `CH1;`; VFO/memory `VM`; to memory `AM;`, from memory `MA;` |
| Tone | Type `CT0n;`; tone number `CN`; repeater shift `OS0n;` (0 simplex, 1 plus, 2 minus, 3 auto) |
| Status | `IF;` (MAIN) and `OI;` (SUB): 30 characters with frequency, clarifier, mode, VFO/memory, tone, shift. `RI0;` gives TX, Hi-SWR, tuning, scanning and squelch flags |
| Identification | `ID;` → `ID0840;` |
| Pushed updates | `AI1;` / `AI0;`, per port, off again after power-off (p.6) |

Not on this radio, though common on other Yaesu models: `AN`, `NB`, `NR`,
`RT`, `XT`, `RC`, `RU`, `RD`. There is no mute command; the nearest are
`AG0000;` or the sub-band mute menu item `EX030115`.

Doubtful points, to test on a radio:

- `PS1;` (power on) is not documented in the manual revision that was read.
- `BS` reportedly answered `?` on some firmware, according to a comment in
  Hamlib.
- The encoding of `PC` below 1 W on the field head: the manual prints `005`,
  Hamlib sends `PC10.5;`.
- Hamlib's comments say `ST1;` locks the SUB VFO in transmit on the firmware
  it was tested with, and that the menu item `EX030601` (dial step) hung the
  radio.

Other commands of interest for a control surface: `SF` (assign the FUNC
knob), `SS` (spectrum scope), `SC` (scan), `ZI` (CW zero-in), `QI` / `QR`
(quick memory), `DA` (display brightness), `EX` (full menu access).

## ELAD FDM-DUO in detail

Syntax: two-letter mnemonic, parameters, `;`. Serial 8N1, default 38400 bps.
A set command normally gives no reply. Page numbers are those of the user
manual.

The manual separates **real commands** from **compatibility commands**
(section 6.3.3, pp. 68–73). The latter are TS-480 mnemonics kept so that
Kenwood software does not fail: they can only be read, return a constant, and
change nothing.

Compatibility commands that do nothing: `AG`, `RG`, `PC`, `GT`, `PA`, `IS`,
`KS`, `SD`, `VX`, `VG`, `VD`, `PR`, `PS`, `AI`, `BC`, `NL`, `FW`, `SH`, `SL`,
`RM`, `CT`, `CN`, `TN`, `TO`, `TS`. `NB` and `NR` are read-only status.

| Function | Command and format |
|---|---|
| Frequency | `FA00014074000;`, `FB…;` — 11 digits, Hz (p.47) |
| Mode | `MDn;` — 1 LSB, 2 USB, 3 CW, 4 FM, 5 AM, 7 CWR. Per-VFO reads `MA;`, `MB;` (pp.51–52) |
| Filter width | `RFmnn;`, read `RFm;` — m is the mode code, nn a table index (p.57) |
| VFO select | `FR0;` A, `FR1;` B, `FR2;` memory mode (p.48) |
| Copy VFO | `VE1;` copies the active VFO to the other and switches; `VE2;` copies the other into the active one (p.65) |
| VFO tracking | `TM0;` / `TM1;` (p.63) |
| Split | `SP0;` off, `SP1;` remote split, `SP2;` stand-alone split (p.61) |
| RIT | On/off `RT0;` / `RT1;`; offset `RV+00120;`; clear `RC;`; step `RNn;` (pp.56, 58) |
| PTT | `TX0;` or `TX1;` transmit, `TX2;` tune carrier, `RX;` receive. No read form: use `IF;` or `GI;` (pp.59, 65) |
| Volume | `VMnnn;` — 000–015 by 1, then 020–100 by 5. Aux volume `VAnnn;` (pp.65–66) |
| Manual gain | `GC1;` then `GS1nnn;`, 000–010 (pp.48–49) |
| Squelch | `SQ0nnn;` — 000 off to 010 (p.61) |
| Mic gain | `MGnnn;` — 026 = −12 dB, 050 = 0 dB, 074 = +12 dB (p.52) |
| RF power | `TQnnnn;` in mW, 0100–5000, 0000 = max. Coarse `TPn;` (pp.63–64) |
| AGC | `GC0;` AGC on; speed `GS0nnn;` 0 slow, 1 medium, 2 fast; threshold `THnn;` (pp.48–49, 63) |
| Attenuator | `AT0;` / `AT1;` (p.43) |
| Noise blanker | `NK0nnn;` — 000 off, 001–010 level (p.54) |
| Noise reduction | `NC0nnn;` — 000 off, 001–010 level (p.54) |
| Auto notch | `NO0nnn;` — 000 off, 001–002 (p.54) |
| S-meter | `SM0;` → `SM0nnnn;`: 0 = S0, 11 = S9, 22 = S9+60. RSSI `RI;` (pp.57, 60) |
| TX meters | Forward power `FP;`, reflected `RP;`, SWR `WR;` (pp.48, 58, 67) |
| Tuning step | `SIn;` — index into 1 Hz … 1 MHz. Snap to step `SA0;` / `SA1;` (p.59) |
| Tune | `TX2;`, with tune power `TLnn;` and timeout `TUnnn;` |
| CW | Speed `CSpdddttt;` (5–90 WPM); pitch `PInnnn;` (0–1000 Hz); release delay `CDnnnn;` |
| CW memories | Write `CMii<32 characters>;`; send `SW0nn1;`; stop `SW0000;` (pp.45, 61) |
| Compressor | `CG0nnn;` — 000 off, 001–010 (p.44) |
| Memories | Select `MCpnn;` (channels 0–199); read `MR`; write `MW` (pp.52–53) |
| Status | `IF;` (38 characters) or the compact `GI;` (pp.49–50) |
| Identification | `ID;` → `ID020;` (the TS-480's); serial `SN;`; firmware `VSx;` |

`RF` filter width indexes:

- LSB/USB: 00–15 = 1600–3100 Hz by 100 Hz; 16 = 4000; 17 = 5000; 18 = 6000;
  19–21 = DATA 300 / 600 / 1000.
- CW/CWR: 11 = 100; 12 = 300; 13 = 500; 14 = 1000; 15 = 1500; 16 = 2600.
- AM: 00–07 = 2500–6000 Hz by 500 Hz.
- FM: 00 voice narrow; 01 voice wide; 02 data.

Not available by CAT on this radio: IF shift, VFO swap, XIT, preamp, manual
notch, RX mute, band up/down, dial lock, power on/off, VOX, voice memory,
CTCSS, pushed updates, VFO up/down steps.

Doubtful points, to test on a radio:

- `SI` is documented with a single character for a 24-entry list; the
  encoding above index 9 is not given.
- `FT` has the same description as `FR` in the manual; whether it engages
  split as on a TS-480 is unknown. Use `SP`.
- The CW release delay is 0–1000 ms in the command table and 0–9000 ms in the
  menu description.
- Firmware older than the 2024 manual may lack some commands.

Commands to avoid: `DF15214;` (factory reset), `SE1;` (service mode, CAT
stops answering), `UU15214;` (firmware-update mode), `BRn;` (changes the
baud rate).

Other commands of interest for a control surface: `TI` (TX audio input),
`TE` (TX inhibit), `TV` (what the display shows in TX), `FF4nn;` / `FF5nn;`
(assign the F4/F5 keys), `LB` (backlight colour).

## Sources and confidence

- **sdroxide:** queried on a running sdroxide 1.8.0. Every read command
  listed was answered by it. Of the set commands, only those rigdeck uses
  were exercised: `F`, `M`, `V`, `G BAND_UP`, `G BAND_DOWN` (by hand; rigdeck
  no longer sends them), `L AF`, `L RF`, `L SQL`,
  `L AGC`, `U MUTE`, `U ANF`. The rest come from the
  rigctld section of sdroxide's manual.
- **Hamlib:** capability lists from `rigctl -m 1051 -u` and
  `rigctl -m 33001 -u`, Hamlib 4.7.2.
- **FTX-1:** Yaesu "FTX-1 CAT Operation Reference Manual", revision 2507-B,
  read from a mirror copy (manuals.plus), not from yaesu.com. Hamlib's
  backend cites the later revision 2508-C, which was not read. Cross-checked
  against Hamlib's `rigs/yaesu/ftx1/` sources.
- **FDM-DUO:** ELAD "FDM-DUO User Manual" rev. 2.13 (09/2024), chapter 6,
  from eladit.com. Cross-checked against Hamlib's `rigs/elad/fdm_duo.c`.
