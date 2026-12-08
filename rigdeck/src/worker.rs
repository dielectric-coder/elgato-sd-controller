//! Background thread that owns the rig connection: it applies commands,
//! polls the rig, and reconnects when the connection is lost, so the control
//! surface never waits on the network.

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::bands::{self, Band};
use crate::rigctl::{self, RigCtl, RigError};

/// How often frequency and signal strength are read.
const FAST_POLL: Duration = Duration::from_millis(150);
/// How often mode, levels and mute are read.
const SLOW_POLL: Duration = Duration::from_millis(600);
/// Delay between connection attempts.
const RETRY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RigState {
    pub connected: bool,
    /// Name of the current VFO, such as `VFOA`; empty when the rig does not
    /// report it.
    pub vfo: String,
    pub freq: u64,
    pub mode: String,
    /// Passband width in Hz; 0 when unknown.
    pub passband: i64,
    /// Audio volume, 0 to 1.
    pub af: f32,
    /// RF gain, 0 to 1.
    pub rf: f32,
    pub mute: bool,
    /// Automatic notch filter.
    pub anf: bool,
    /// AGC setting, as Hamlib numbers it; `None` when the rig does not
    /// report it.
    pub agc: Option<i32>,
    /// Signal strength in dB relative to S9.
    pub strength: i32,
}

#[derive(Debug, Clone)]
pub enum Cmd {
    Vfo(String),
    /// A VFO operation, such as `BAND_UP`.
    Op(&'static str),
    Freq(u64),
    /// A passband of 0 asks for the rig's default width.
    Mode { mode: String, passband: i64 },
    Af(f32),
    Rf(f32),
    Mute(bool),
    Anf(bool),
    Agc(i32),
}

/// Starts the worker. Commands sent while the rig is unreachable are dropped.
/// The worker stops when the command sender is dropped.
///
/// `ham` is the table of amateur bands used when the rig refuses to change
/// band by itself.
pub fn spawn(addr: String, ham: &'static [Band]) -> (Sender<Cmd>, Receiver<RigState>) {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (state_tx, state_rx) = mpsc::channel();
    thread::spawn(move || run(&addr, ham, &cmd_rx, &state_tx));
    (cmd_tx, state_rx)
}

/// Why a session with the rig ended.
enum Stop {
    /// The application went away.
    Closed,
    /// The connection must be re-established.
    Lost(RigError),
}

impl From<RigError> for Stop {
    fn from(e: RigError) -> Self {
        Stop::Lost(e)
    }
}

fn run(addr: &str, ham: &'static [Band], cmds: &Receiver<Cmd>, states: &Sender<RigState>) {
    let mut state = RigState::default();
    let mut warned = false;
    loop {
        state.connected = false;
        if states.send(state.clone()).is_err() {
            return;
        }
        match RigCtl::connect(addr) {
            Ok(mut rig) => {
                eprintln!("connected to rig at {addr}");
                warned = false;
                match session(&mut rig, ham, cmds, states, &mut state) {
                    Stop::Closed => return,
                    Stop::Lost(e) => eprintln!("lost rig at {addr}: {e}"),
                }
            }
            Err(e) => {
                if !warned {
                    eprintln!("cannot reach rig at {addr}: {e}; retrying every {RETRY:?}");
                    warned = true;
                }
            }
        }
        let until = Instant::now() + RETRY;
        loop {
            match cmds.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(_) => continue,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

fn session(
    rig: &mut RigCtl,
    ham: &'static [Band],
    cmds: &Receiver<Cmd>,
    states: &Sender<RigState>,
    state: &mut RigState,
) -> Stop {
    let mut poller = Poller::default();
    let mut sent: Option<RigState> = None;
    let mut next_fast = Instant::now();
    let mut next_slow = Instant::now();
    loop {
        let now = Instant::now();
        if now >= next_fast {
            let slow = now >= next_slow;
            if let Err(e) = poller.poll(rig, state, slow) {
                return Stop::Lost(e);
            }
            state.connected = true;
            next_fast = now + FAST_POLL;
            if slow {
                next_slow = now + SLOW_POLL;
            }
        }
        if sent.as_ref() != Some(state) {
            if states.send(state.clone()).is_err() {
                return Stop::Closed;
            }
            sent = Some(state.clone());
        }

        let mut pending = Pending::default();
        match cmds.recv_timeout(next_fast.saturating_duration_since(Instant::now())) {
            Ok(cmd) => pending.push(cmd),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Stop::Closed,
        }
        while let Ok(cmd) = cmds.try_recv() {
            pending.push(cmd);
        }
        match pending.apply(rig, state, ham) {
            // A new VFO or mode changes other values: read them back right
            // away.
            Ok(true) => {
                next_fast = Instant::now();
                next_slow = next_fast;
            }
            Ok(false) => {}
            Err(e) => return Stop::Lost(e),
        }
    }
}

/// Reads the rig state, and stops asking for what the rig does not support.
#[derive(Default)]
struct Poller {
    unsupported: HashSet<&'static str>,
}

impl Poller {
    fn poll(&mut self, rig: &mut RigCtl, state: &mut RigState, slow: bool) -> rigctl::Result<()> {
        if let Some(freq) = self.read("frequency", |r| r.get_freq(), rig)? {
            state.freq = freq;
        }
        if let Some(db) = self.read("level STRENGTH", |r| r.get_level("STRENGTH"), rig)? {
            state.strength = db.round() as i32;
        }
        if !slow {
            return Ok(());
        }
        if let Some(vfo) = self.read("VFO", |r| r.get_vfo(), rig)? {
            state.vfo = vfo;
        }
        if let Some((mode, passband)) = self.read("mode", |r| r.get_mode(), rig)? {
            state.mode = mode;
            state.passband = passband;
        }
        if let Some(af) = self.read("level AF", |r| r.get_level("AF"), rig)? {
            state.af = af as f32;
        }
        if let Some(rf) = self.read("level RF", |r| r.get_level("RF"), rig)? {
            state.rf = rf as f32;
        }
        if let Some(mute) = self.read("function MUTE", |r| r.get_func("MUTE"), rig)? {
            state.mute = mute;
        }
        if let Some(anf) = self.read("function ANF", |r| r.get_func("ANF"), rig)? {
            state.anf = anf;
        }
        if let Some(agc) = self.read("level AGC", |r| r.get_level("AGC"), rig)? {
            state.agc = Some(agc.round() as i32);
        }
        Ok(())
    }

    fn read<T>(
        &mut self,
        what: &'static str,
        query: impl FnOnce(&mut RigCtl) -> rigctl::Result<T>,
        rig: &mut RigCtl,
    ) -> rigctl::Result<Option<T>> {
        if self.unsupported.contains(what) {
            return Ok(None);
        }
        match query(rig) {
            Ok(value) => Ok(Some(value)),
            Err(RigError::Rig(code)) => {
                eprintln!("rig cannot report {what} (RPRT {code}); no longer asking");
                self.unsupported.insert(what);
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

/// Commands waiting to be sent, keeping only the latest of each kind.
#[derive(Default)]
struct Pending {
    vfo: Option<String>,
    /// Unlike the rest, every operation counts: two presses move two bands.
    ops: Vec<&'static str>,
    freq: Option<u64>,
    mode: Option<(String, i64)>,
    af: Option<f32>,
    rf: Option<f32>,
    mute: Option<bool>,
    anf: Option<bool>,
    agc: Option<i32>,
}

impl Pending {
    fn push(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Vfo(vfo) => self.vfo = Some(vfo),
            Cmd::Op(op) => self.ops.push(op),
            Cmd::Freq(hz) => self.freq = Some(hz),
            Cmd::Mode { mode, passband } => self.mode = Some((mode, passband)),
            Cmd::Af(v) => self.af = Some(v),
            Cmd::Rf(v) => self.rf = Some(v),
            Cmd::Mute(on) => self.mute = Some(on),
            Cmd::Anf(on) => self.anf = Some(on),
            Cmd::Agc(value) => self.agc = Some(value),
        }
    }

    /// Sends the commands. Returns whether the whole state should be read
    /// back at once, because the VFO, the band or the mode was changed.
    fn apply(self, rig: &mut RigCtl, state: &mut RigState, ham: &'static [Band]) -> rigctl::Result<bool> {
        let mut refresh = false;
        // The VFO goes first: the other commands are meant for the new one.
        if let Some(vfo) = self.vfo
            && accepted("select the VFO", rig.set_vfo(&vfo))?
        {
            state.vfo = vfo;
            refresh = true;
        }
        for op in self.ops {
            match rig.vfo_op(op) {
                Ok(()) => refresh = true,
                // Some rigs only step from one amateur band to the next
                // (sdroxide rejects the operation anywhere else): go to the
                // nearest amateur band instead, from where they can step.
                Err(RigError::Rig(code)) => {
                    let current = rig.get_freq().unwrap_or(state.freq);
                    let target = match op {
                        "BAND_UP" => bands::beside(ham, current, true),
                        "BAND_DOWN" => bands::beside(ham, current, false),
                        _ => None,
                    }
                    .map(Band::land);
                    match target {
                        Some(hz) if accepted("set the frequency", rig.set_freq(hz))? => {
                            state.freq = hz;
                            refresh = true;
                        }
                        Some(_) => {}
                        None => eprintln!("rig refused: {op} (RPRT {code})"),
                    }
                }
                Err(e) => return Err(e),
            }
        }
        if let Some(hz) = self.freq
            && accepted("set the frequency", rig.set_freq(hz))?
        {
            state.freq = hz;
        }
        if let Some((mode, passband)) = self.mode
            && accepted("set the mode", rig.set_mode(&mode, passband))?
        {
            state.mode = mode;
            state.passband = passband;
            refresh = true;
        }
        if let Some(v) = self.af
            && accepted("set the volume", rig.set_level("AF", v as f64))?
        {
            state.af = v;
        }
        if let Some(v) = self.rf
            && accepted("set the RF gain", rig.set_level("RF", v as f64))?
        {
            state.rf = v;
        }
        if let Some(on) = self.mute
            && accepted("set mute", rig.set_func("MUTE", on))?
        {
            state.mute = on;
        }
        if let Some(on) = self.anf
            && accepted("set the notch filter", rig.set_func("ANF", on))?
        {
            state.anf = on;
        }
        if let Some(value) = self.agc
            && accepted("set the AGC", rig.set_level_int("AGC", value))?
        {
            state.agc = Some(value);
        }
        Ok(refresh)
    }
}

/// Turns a refusal by the rig into `Ok(false)`; connection problems stay
/// errors.
fn accepted(action: &str, result: rigctl::Result<()>) -> rigctl::Result<bool> {
    match result {
        Ok(()) => Ok(true),
        Err(RigError::Rig(code)) => {
            eprintln!("rig refused: {action} (RPRT {code})");
            Ok(false)
        }
        Err(e) => Err(e),
    }
}
