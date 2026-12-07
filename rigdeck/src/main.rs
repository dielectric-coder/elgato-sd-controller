//! Controls a radio from a Stream Deck Plus, through a rigctld-compatible
//! server such as Hamlib's `rigctld` or the one built into sdroxide.

mod modes;
mod rigctl;
mod ui;
mod worker;

use std::error::Error;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use elgato_sd_controller::{Event, StreamDeckPlus};

use modes::{GROUPS, ModeKeys, group_of};
use ui::{KeyFace, KeyLine, Ui, View};
use worker::{Cmd, RigState};

const DEFAULT_RIG: &str = "127.0.0.1:4532";

/// Tuning steps in Hz, cycled by pushing the tuning dial.
const STEPS: [u64; 5] = [10, 100, 1_000, 10_000, 100_000];
const DEFAULT_STEP: usize = 1;

const DIAL_TUNE: u8 = 0;
const DIAL_VOLUME: u8 = 1;
const DIAL_FILTER: u8 = 2;
const DIAL_RF_GAIN: u8 = 3;

/// Key that switches between the two VFOs: the first of the lower row.
const KEY_VFO: u8 = 4;
const VFOS: [(&str, &str); 2] = [("VFO A", "VFOA"), ("VFO B", "VFOB")];

/// Change of volume or RF gain per dial step.
const LEVEL_STEP: f32 = 0.02;
const MAX_PASSBAND: i64 = 250_000;

/// After a local change, how long the rig's own reports of that value are
/// ignored, so the display does not jump back while the change is in flight.
const HOLD: Duration = Duration::from_millis(400);

const USAGE: &str = "\
Usage: rigdeck [--rig HOST:PORT] [--font FILE]

  --rig HOST:PORT  rigctld-compatible server to control (default 127.0.0.1:4532)
  --font FILE      TrueType or OpenType font for the display
                   (default: the system's bold sans-serif font)";

struct Args {
    rig: String,
    font: Option<PathBuf>,
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut args = Args { rig: DEFAULT_RIG.to_string(), font: None };
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or(format!("{word} needs a value"));
        match word.as_str() {
            "--rig" => args.rig = value()?,
            "--font" => args.font = Some(PathBuf::from(value()?)),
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
    mute: Option<Instant>,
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
    cmds: Sender<Cmd>,
}

impl App {
    fn new(cmds: Sender<Cmd>) -> Self {
        Self {
            rig: RigState::default(),
            reported: RigState::default(),
            touched: Touched::default(),
            step: DEFAULT_STEP,
            mode_keys: ModeKeys::new(),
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
        }
        if !held(self.touched.rf) {
            self.rig.rf = reported.rf;
        }
        if !held(self.touched.mute) {
            self.rig.mute = reported.mute;
        }
        if reported.connected {
            self.mode_keys.observe(&reported.mode);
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

    fn handle(&mut self, event: Event) {
        if !self.rig.connected {
            return;
        }
        match event {
            Event::DialRotate { dial: DIAL_TUNE, delta } => {
                let step = STEPS[self.step] as i64;
                let on_grid = (self.rig.freq as i64 + step / 2) / step * step;
                self.set_freq((on_grid + delta as i64 * step).max(0) as u64);
            }
            Event::DialDown(DIAL_TUNE) => self.step = (self.step + 1) % STEPS.len(),

            Event::DialRotate { dial: DIAL_VOLUME, delta } => {
                self.rig.af = (self.rig.af + delta as f32 * LEVEL_STEP).clamp(0.0, 1.0);
                self.touched.af = Some(Instant::now());
                self.send(Cmd::Af(self.rig.af));
            }
            Event::DialDown(DIAL_VOLUME) => {
                self.rig.mute = !self.rig.mute;
                self.touched.mute = Some(Instant::now());
                self.send(Cmd::Mute(self.rig.mute));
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
            // Passband 0 asks the rig for the mode's default width.
            Event::DialDown(DIAL_FILTER) => self.set_mode(self.rig.mode.clone(), 0),

            Event::DialRotate { dial: DIAL_RF_GAIN, delta } => {
                self.rig.rf = (self.rig.rf + delta as f32 * LEVEL_STEP).clamp(0.0, 1.0);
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
        View { rig: &self.rig, addr, step: STEPS[self.step], keys }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let Some(args) = parse_args()? else {
        println!("{USAGE}");
        return Ok(());
    };
    let mut deck = StreamDeckPlus::open()?;
    let mut ui = Ui::new(args.font.as_deref())?;
    let (cmds, states) = worker::spawn(args.rig.clone());
    let mut app = App::new(cmds);
    eprintln!("Stream Deck Plus at {}, rig at {}", deck.path().display(), args.rig);

    loop {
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
        app.merge();
        ui.draw(&mut deck, &app.view(&args.rig))?;
    }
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
