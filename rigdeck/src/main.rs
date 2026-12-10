//! Controls a radio from a Stream Deck Plus, through a rigctld-compatible
//! server such as Hamlib's `rigctld` or the one built into sdroxide.

mod bands;
mod level;
mod modes;
mod rigctl;
mod startup;
mod store;
mod ui;
mod worker;

use std::error::Error;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use elgato_sd_controller::{Event, StreamDeckPlus};
use elgato_sd_controller::Error as DeckError;

use bands::{Memory, Region};
use level::Level;
use modes::{GROUPS, ModeKeys, default_width, group_of};
use ui::{KeyFace, KeyLine, Ui, View};
use worker::{Cmd, RigState};

const DEFAULT_RIG: &str = "127.0.0.1:4532";
/// How long a deck that was just plugged in is left alone to start up.
const DEFAULT_SETTLE: Duration = Duration::from_secs(6);

/// Tuning steps in Hz, cycled by pushing the tuning dial.
const STEPS: [u64; 6] = [10, 100, 1_000, 10_000, 100_000, 1_000_000];
const DEFAULT_STEP: usize = 1;

const DIAL_TUNE: u8 = 0;
const DIAL_VOLUME: u8 = 1;
const DIAL_FILTER: u8 = 2;
/// Sets the RF gain or the squelch; a push switches between the two.
const DIAL_RF_GAIN: u8 = 3;

/// Key that switches between the two VFOs: the first of the lower row.
const KEY_VFO: u8 = 4;
const VFOS: [(&str, &str); 2] = [("VFO A", "VFOA"), ("VFO B", "VFOB")];

/// Key that shows the next page of keys. It is the same on every page.
const KEY_PAGE: u8 = 7;
const PAGE_COUNT: usize = 2;
/// What each page holds, as written on the page key that leads to it.
const PAGE_NAMES: [[&str; 2]; PAGE_COUNT] = [["VFO", "MODE"], ["BANDS", "MEM"]];
/// Keys of the second page. Each pair is one key over the other: amateur
/// bands at the left, broadcast bands next to them.
const KEY_HAM_UP: u8 = 0;
const KEY_HAM_DOWN: u8 = 4;
const KEY_BCB_UP: u8 = 1;
const KEY_BCB_DOWN: u8 = 5;

/// Key that turns the automatic notch filter on or off.
const KEY_ANF: u8 = 5;
/// Key that steps through the AGC settings.
const KEY_AGC: u8 = 6;
/// AGC settings in the order the key steps through them, with the number
/// Hamlib gives each.
const AGC: [(i32, &str); 4] = [(0, "OFF"), (2, "FAST"), (5, "MED"), (3, "SLOW")];

/// Change of volume, RF gain or squelch per dial step: one percent.
const LEVEL_STEP: f32 = 0.01;
const MAX_PASSBAND: i64 = 250_000;

/// After a local change, how long the rig's own reports of that value are
/// ignored, so the display does not jump back while the change is in flight.
const HOLD: Duration = Duration::from_millis(400);

/// How long the band memory waits, after changing, before it is written to
/// disk, so that spinning the dial does not write at every step.
const SAVE_DELAY: Duration = Duration::from_secs(2);

/// How long the volume dial must be held down to make rigdeck exit. Run as
/// a service that restarts it, this restarts rigdeck.
const QUIT_HOLD: Duration = Duration::from_secs(2);

/// Set by the handler of the signals that ask rigdeck to stop.
static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_stop_signal(_signal: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

/// Makes Ctrl-C and a stop request from the service manager end the main
/// loop, so that rigdeck leaves cleanly instead of being killed.
fn catch_stop_signals() {
    let handler = on_stop_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: the handler only stores to an atomic, which is allowed in
        // a signal handler.
        unsafe { libc::signal(signal, handler) };
    }
}

const USAGE: &str = "\
Usage: rigdeck [--rig HOST:PORT] [--region 1|2|3] [--brightness PERCENT]
               [--font FILE] [--settle SECONDS]

  --rig HOST:PORT  rigctld-compatible server to control (default 127.0.0.1:4532)
  --region 1|2|3   ITU region whose band limits the band keys follow:
                   1 Europe, Africa, Middle East, northern Asia;
                   2 the Americas; 3 the rest of Asia, Oceania (default 2)
  --brightness PERCENT
                   brightness of the keys and touch strip, 0 to 100
                   (default: left as it is)
  --font FILE      TrueType or OpenType font for the display
                   (default: the system's bold sans-serif font)
  --settle SECONDS how long to leave a deck that was just plugged in to
                   start up before drawing on it, 0 to not wait (default 6)";

struct Args {
    rig: String,
    region: Region,
    /// Brightness in percent; `None` leaves the device as it is.
    brightness: Option<u8>,
    font: Option<PathBuf>,
    /// How long a newly plugged-in deck is left to start up.
    settle: Duration,
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut args = Args { rig: DEFAULT_RIG.to_string(), region: Region::R2, brightness: None, font: None, settle: DEFAULT_SETTLE };
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or(format!("{word} needs a value"));
        match word.as_str() {
            "--rig" => args.rig = value()?,
            "--region" => {
                let text = value()?;
                args.region = Region::parse(&text).ok_or(format!("--region takes 1, 2 or 3, not {text}"))?;
            }
            "--brightness" => {
                let text = value()?;
                match text.parse::<u8>() {
                    Ok(percent) if percent <= 100 => args.brightness = Some(percent),
                    _ => return Err(format!("--brightness takes a number from 0 to 100, not {text}")),
                }
            }
            "--font" => args.font = Some(PathBuf::from(value()?)),
            "--settle" => {
                let text = value()?;
                match text.parse::<f32>() {
                    Ok(s) if (0.0..=60.0).contains(&s) => args.settle = Duration::from_secs_f32(s),
                    _ => return Err(format!("--settle takes a number of seconds from 0 to 60, not {text}")),
                }
            }
            "-h" | "--help" => return Ok(None),
            _ => return Err(format!("unknown argument {word}\n{USAGE}")),
        }
    }
    Ok(Some(args))
}

/// When each locally changed value was last touched.
#[derive(Default)]
struct Touched {
    vfo: Option<Instant>,
    freq: Option<Instant>,
    mode: Option<Instant>,
    af: Option<Instant>,
    rf: Option<Instant>,
    sql: Option<Instant>,
    mute: Option<Instant>,
    anf: Option<Instant>,
    agc: Option<Instant>,
}

fn held(touched: Option<Instant>) -> bool {
    touched.is_some_and(|t| t.elapsed() < HOLD)
}

struct App {
    /// The state on display: the rig's, with local changes applied early.
    rig: RigState,
    /// The last state reported by the rig.
    reported: RigState,
    touched: Touched,
    step: usize,
    mode_keys: ModeKeys,
    /// Page of keys on display, from 0.
    page: usize,
    /// Last frequency used on each amateur band and on each broadcast band.
    ham: Memory,
    broadcast: Memory,
    region: Region,
    /// File the band memory is kept in, if a place for it was found.
    store: Option<PathBuf>,
    /// When the band memory last changed, while that is not yet on disk.
    unsaved: Option<Instant>,
    /// The three levels set from a dial.
    af: Level,
    rf: Level,
    sql: Level,
    /// Whether the fourth dial sets the squelch rather than the RF gain.
    squelch_dial: bool,
    /// When the volume dial went down, until its push has been acted on.
    volume_press: Option<Instant>,
    /// Set once the volume dial has been held long enough to quit.
    quit: bool,
    cmds: Sender<Cmd>,
}

impl App {
    fn new(cmds: Sender<Cmd>, region: Region, store: Option<PathBuf>) -> Self {
        let mut ham = Memory::new(region.ham());
        let mut broadcast = Memory::new(region.broadcast());
        if let Some(path) = &store
            && let Err(e) = store::load(path, region, &mut ham, &mut broadcast)
        {
            eprintln!("cannot read the band memory {}: {e}", path.display());
        }
        Self {
            rig: RigState::default(),
            reported: RigState::default(),
            touched: Touched::default(),
            step: DEFAULT_STEP,
            mode_keys: ModeKeys::new(),
            page: 0,
            ham,
            broadcast,
            region,
            store,
            unsaved: None,
            af: Level::new(),
            rf: Level::new(),
            sql: Level::new(),
            squelch_dial: false,
            volume_press: None,
            quit: false,
            cmds,
        }
    }

    /// Brings the displayed state up to date with the rig's reports, except
    /// for values changed locally a moment ago.
    fn merge(&mut self) {
        let reported = &self.reported;
        self.rig.connected = reported.connected;
        self.rig.strength = reported.strength;
        if !held(self.touched.vfo) {
            self.rig.vfo.clone_from(&reported.vfo);
        }
        if !held(self.touched.freq) {
            self.rig.freq = reported.freq;
        }
        if !held(self.touched.mode) {
            self.rig.mode.clone_from(&reported.mode);
            self.rig.passband = reported.passband;
        }
        if !held(self.touched.af) {
            self.rig.af = reported.af;
            self.af.settled(reported.af);
        }
        if !held(self.touched.rf) {
            self.rig.rf = reported.rf;
            self.rf.settled(reported.rf);
        }
        if !held(self.touched.sql) {
            self.rig.sql = reported.sql;
            self.sql.settled(reported.sql);
        }
        if !held(self.touched.mute) {
            self.rig.mute = reported.mute;
        }
        if !held(self.touched.anf) {
            self.rig.anf = reported.anf;
        }
        if !held(self.touched.agc) {
            self.rig.agc = reported.agc;
        }
        if reported.connected {
            // The frequency on display, so that tuning with the dial counts
            // at once, as does tuning on the radio itself.
            let ham = self.ham.observe(self.rig.freq);
            let broadcast = self.broadcast.observe(self.rig.freq);
            if ham || broadcast {
                self.unsaved = Some(Instant::now());
            }
            self.mode_keys.observe(&reported.mode);
        }
    }

    /// Acts on what depends on time rather than on an event: holding the
    /// volume dial down asks rigdeck to quit.
    fn tick(&mut self) {
        if self.volume_press.is_some_and(|since| since.elapsed() >= QUIT_HOLD) {
            self.volume_press = None;
            self.quit = true;
        }
    }

    /// Writes the band memory to disk once it has stopped changing.
    fn save_when_due(&mut self) {
        if self.unsaved.is_some_and(|since| since.elapsed() >= SAVE_DELAY) {
            self.save();
        }
    }

    /// Writes the band memory to disk if it holds unsaved changes.
    fn save(&mut self) {
        if self.unsaved.take().is_none() {
            return;
        }
        if let Some(path) = &self.store
            && let Err(e) = store::save(path, self.region, &self.ham, &self.broadcast)
        {
            eprintln!("cannot save the band memory {}: {e}; no longer trying", path.display());
            self.store = None;
        }
    }

    fn send(&self, cmd: Cmd) {
        // A send only fails once the worker is gone, at shutdown.
        let _ = self.cmds.send(cmd);
    }

    fn set_freq(&mut self, hz: u64) {
        self.rig.freq = hz;
        self.touched.freq = Some(Instant::now());
        self.send(Cmd::Freq(hz));
    }

    fn set_mode(&mut self, mode: String, passband: i64) {
        self.rig.mode.clone_from(&mode);
        self.rig.passband = passband;
        self.touched.mode = Some(Instant::now());
        self.send(Cmd::Mode { mode, passband });
    }

    /// Tunes to the next amateur band up or down, at the frequency last
    /// used there. The mode is kept.
    fn ham_band(&mut self, up: bool) {
        if let Some((_, hz)) = self.ham.step(self.rig.freq, up) {
            self.set_freq(hz);
        }
    }

    /// Tunes to the next broadcast band up or down, at the frequency last
    /// used there.
    fn broadcast_band(&mut self, up: bool) {
        let Some((band, hz)) = self.broadcast.step(self.rig.freq, up) else { return };
        self.set_freq(hz);
        // FM broadcast needs wide FM, which is of no use anywhere else. Any
        // other mode is kept: AM or SAM is the listener's choice.
        let fm = band.is_fm_broadcast();
        if fm && self.rig.mode != "WFM" {
            self.set_mode("WFM".to_string(), 0);
        } else if !fm && self.rig.mode == "WFM" {
            self.set_mode("AM".to_string(), 0);
        }
    }

    fn handle(&mut self, event: Event) {
        // The page key works with or without a rig.
        if event == Event::KeyDown(KEY_PAGE) {
            self.page = (self.page + 1) % PAGE_COUNT;
            return;
        }
        // So does the push of the volume dial: held, it quits rigdeck. A
        // short push is acted on at release, so that a hold does not mute.
        match event {
            Event::DialDown(DIAL_VOLUME) => {
                self.volume_press = Some(Instant::now());
                return;
            }
            Event::DialUp(DIAL_VOLUME) => {
                if self.volume_press.take().is_some() && self.rig.connected {
                    self.rig.mute = !self.rig.mute;
                    self.touched.mute = Some(Instant::now());
                    self.send(Cmd::Mute(self.rig.mute));
                }
                return;
            }
            _ => {}
        }
        if !self.rig.connected {
            return;
        }
        // The dials work on every page; the keys depend on it. Those of the
        // first page are handled with the dials below.
        if self.page == 1 {
            match event {
                Event::KeyDown(KEY_HAM_UP) => self.ham_band(true),
                Event::KeyDown(KEY_HAM_DOWN) => self.ham_band(false),
                Event::KeyDown(KEY_BCB_UP) => self.broadcast_band(true),
                Event::KeyDown(KEY_BCB_DOWN) => self.broadcast_band(false),
                _ => {}
            }
            if matches!(event, Event::KeyDown(_) | Event::KeyUp(_)) {
                return;
            }
        }
        match event {
            Event::DialRotate { dial: DIAL_TUNE, delta } => {
                let step = STEPS[self.step] as i64;
                let on_grid = (self.rig.freq as i64 + step / 2) / step * step;
                self.set_freq((on_grid + delta as i64 * step).max(0) as u64);
            }
            Event::DialDown(DIAL_TUNE) => self.step = (self.step + 1) % STEPS.len(),

            Event::DialRotate { dial: DIAL_VOLUME, delta } => {
                self.rig.af = self.af.turn(self.reported.af, delta, LEVEL_STEP);
                self.touched.af = Some(Instant::now());
                self.send(Cmd::Af(self.rig.af));
            }
            Event::DialRotate { dial: DIAL_FILTER, delta } if self.rig.passband > 0 => {
                let unit = match self.rig.passband {
                    _ if self.rig.mode.starts_with("CW") => 50,
                    wide if wide > 20_000 => 1000,
                    _ => 100,
                };
                let on_grid = (self.rig.passband + unit / 2) / unit * unit;
                let passband = (on_grid + delta as i64 * unit).clamp(unit, MAX_PASSBAND);
                self.set_mode(self.rig.mode.clone(), passband);
            }
            // Back to the mode's usual width; for a mode rigdeck does not
            // know, passband 0 asks the rig for its own default.
            Event::DialDown(DIAL_FILTER) => {
                let width = default_width(&self.rig.mode).unwrap_or(0);
                self.set_mode(self.rig.mode.clone(), width);
            }

            Event::DialDown(DIAL_RF_GAIN) => self.squelch_dial = !self.squelch_dial,
            Event::DialRotate { dial: DIAL_RF_GAIN, delta } if self.squelch_dial => {
                self.rig.sql = self.sql.turn(self.reported.sql, delta, LEVEL_STEP);
                self.touched.sql = Some(Instant::now());
                self.send(Cmd::Sql(self.rig.sql));
            }
            Event::DialRotate { dial: DIAL_RF_GAIN, delta } => {
                self.rig.rf = self.rf.turn(self.reported.rf, delta, LEVEL_STEP);
                self.touched.rf = Some(Instant::now());
                self.send(Cmd::Rf(self.rig.rf));
            }

            // An empty name means the rig does not report its VFO.
            Event::KeyDown(KEY_VFO) if !self.rig.vfo.is_empty() => {
                let vfo = if self.rig.vfo == VFOS[0].1 { VFOS[1].1 } else { VFOS[0].1 };
                self.rig.vfo = vfo.to_string();
                self.touched.vfo = Some(Instant::now());
                self.send(Cmd::Vfo(vfo.to_string()));
            }

            Event::KeyDown(KEY_ANF) => {
                self.rig.anf = !self.rig.anf;
                self.touched.anf = Some(Instant::now());
                self.send(Cmd::Anf(self.rig.anf));
            }
            // `None` means the rig does not report its AGC.
            Event::KeyDown(KEY_AGC) => {
                if let Some(current) = self.rig.agc {
                    let next = match AGC.iter().position(|&(value, _)| value == current) {
                        Some(i) => AGC[(i + 1) % AGC.len()].0,
                        None => AGC[0].0,
                    };
                    self.rig.agc = Some(next);
                    self.touched.agc = Some(Instant::now());
                    self.send(Cmd::Agc(next));
                }
            }

            Event::KeyDown(key) if (key as usize) < GROUPS.len() => {
                // Passband 0 asks the rig for the new mode's default width.
                if let Some(mode) = self.mode_keys.press(key as usize, &self.rig.mode) {
                    self.set_mode(mode.to_string(), 0);
                }
            }
            _ => {}
        }
    }

    fn view<'a>(&'a self, addr: &'a str) -> View<'a> {
        let connected = self.rig.connected;
        let current = group_of(&self.rig.mode);
        let mut keys: [KeyFace; 8] = Default::default();
        if self.page == 0 {
            for (key, group) in GROUPS.iter().enumerate() {
                let chosen = self.mode_keys.shown_index(key);
                let lines = group.variants.iter().enumerate().map(|(i, variant)| KeyLine {
                    label: variant.label.to_string(),
                    enabled: variant.mode.is_some(),
                    selected: variant.mode.is_some() && i == chosen,
                });
                keys[key] = KeyFace { lines: lines.collect(), active: connected && current == Some(key) };
            }
            let lines = VFOS.iter().map(|&(label, name)| KeyLine {
                label: label.to_string(),
                enabled: connected && !self.rig.vfo.is_empty(),
                selected: connected && self.rig.vfo == name,
            });
            keys[KEY_VFO as usize] = KeyFace { lines: lines.collect(), active: false };
            let anf = connected && self.rig.anf;
            keys[KEY_ANF as usize] = setting_key("ANF", if anf { "ON" } else { "OFF" }, connected, anf);
            let agc = self.rig.agc.filter(|_| connected);
            let value = match agc {
                Some(value) => match AGC.iter().find(|&&(v, _)| v == value) {
                    Some(&(_, name)) => name.to_string(),
                    None => value.to_string(),
                },
                None => "--".to_string(),
            };
            keys[KEY_AGC as usize] = setting_key("AGC", &value, agc.is_some(), agc.is_some_and(|v| v != 0));
        } else {
            keys[KEY_HAM_UP as usize] = setting_key("HAM", "\u{25b2}", connected, false);
            keys[KEY_HAM_DOWN as usize] = setting_key("HAM", "\u{25bc}", connected, false);
            keys[KEY_BCB_UP as usize] = setting_key("BCB", "\u{25b2}", connected, false);
            keys[KEY_BCB_DOWN as usize] = setting_key("BCB", "\u{25bc}", connected, false);
        }
        // The page key names the page a press leads to.
        let next = PAGE_NAMES[(self.page + 1) % PAGE_COUNT];
        let lines = next.map(|label| KeyLine { label: label.to_string(), enabled: true, selected: true });
        keys[KEY_PAGE as usize] = KeyFace { lines: lines.into(), active: false };
        // The key's name for the mode when it has one: CWL rather than CWR.
        let mode_label = match current {
            Some(group) => self.mode_keys.shown(group).label,
            None => self.rig.mode.as_str(),
        };
        View { rig: &self.rig, addr, step: STEPS[self.step], mode_label, squelch_dial: self.squelch_dial, keys }
    }
}

/// The face of a key that shows a setting's name over its value.
fn setting_key(name: &str, value: &str, enabled: bool, active: bool) -> KeyFace {
    KeyFace {
        lines: vec![
            KeyLine { label: name.to_string(), enabled, selected: false },
            KeyLine { label: value.to_string(), enabled, selected: enabled },
        ],
        active,
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let Some(args) = parse_args()? else {
        println!("{USAGE}");
        return Ok(());
    };
    catch_stop_signals();
    let path = StreamDeckPlus::find()?.into_iter().next().ok_or(DeckError::NotFound)?;
    let wait = startup::remaining(startup::device_age(&path), args.settle);
    if !wait.is_zero() {
        eprintln!("Stream Deck Plus just plugged in: waiting {:.1}s for it to start up", wait.as_secs_f32());
        let until = Instant::now() + wait;
        while Instant::now() < until {
            if STOP.load(Ordering::Relaxed) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let mut deck = StreamDeckPlus::open_path(path)?;
    // Start from a clean device, in case an earlier run stopped half-way
    // through sending an image.
    deck.reset()?;
    if let Some(percent) = args.brightness {
        deck.set_brightness(percent)?;
    }
    let mut ui = Ui::new(args.font.as_deref())?;
    let (cmds, states) = worker::spawn(args.rig.clone());
    let store = store::default_path();
    if store.is_none() {
        eprintln!("no home directory found: the band memory will not be saved");
    }
    let mut app = App::new(cmds, args.region, store);
    eprintln!("Stream Deck Plus at {}, rig at {}", deck.path().display(), args.rig);

    while !app.quit && !STOP.load(Ordering::Relaxed) {
        // Wait briefly for input, then take everything already queued, so a
        // fast spin of a dial is drawn once rather than step by step.
        let mut timeout = Duration::from_millis(15);
        loop {
            let events = deck.read_events(Some(timeout))?;
            if events.is_empty() {
                break;
            }
            for event in events {
                app.handle(event);
            }
            timeout = Duration::ZERO;
        }
        while let Ok(state) = states.try_recv() {
            app.reported = state;
        }
        app.tick();
        app.merge();
        app.save_when_due();
        ui.draw(&mut deck, &app.view(&args.rig))?;
    }

    // Leaving cleanly: keep the band memory, and do not leave on the deck
    // values that nothing updates any more.
    eprintln!("stopping");
    app.save();
    for key in 0..8 {
        deck.fill_key(key, [0, 0, 0])?;
    }
    deck.fill_lcd([0, 0, 0])?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rigdeck: {e}");
            ExitCode::FAILURE
        }
    }
}
