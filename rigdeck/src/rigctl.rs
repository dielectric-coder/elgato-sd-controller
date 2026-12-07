//! Client for the network protocol spoken by Hamlib's `rigctld`, and by
//! programs that emulate it such as sdroxide.

use std::fmt;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub enum RigError {
    /// The connection failed or was lost.
    Io(io::Error),
    /// The rig refused the command; the value is the Hamlib error code
    /// (negative), as sent in `RPRT <code>`.
    Rig(i32),
    /// The reply was not what the protocol allows.
    Parse(String),
}

impl fmt::Display for RigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RigError::Io(e) => write!(f, "connection error: {e}"),
            RigError::Rig(code) => write!(f, "rig refused the command (RPRT {code})"),
            RigError::Parse(line) => write!(f, "unexpected reply: {line:?}"),
        }
    }
}

impl From<io::Error> for RigError {
    fn from(e: io::Error) -> Self {
        RigError::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, RigError>;

pub struct RigCtl {
    stream: BufReader<TcpStream>,
    /// VFO argument to insert after each command letter, when the server
    /// runs in VFO mode; empty otherwise.
    vfo: &'static str,
}

impl RigCtl {
    /// Connects to a rigctld-compatible server at `host:port`.
    pub fn connect(addr: &str) -> Result<Self> {
        let sock = addr
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "address did not resolve"))?;
        let stream = TcpStream::connect_timeout(&sock, TIMEOUT)?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        stream.set_nodelay(true)?;
        let mut rig = Self { stream: BufReader::new(stream), vfo: "" };

        // Replies "1" (or "CHKVFO 1" on old servers) when every command
        // needs a VFO argument.
        rig.send("\\chk_vfo")?;
        let reply = rig.read_line()?;
        if reply.trim_start_matches("CHKVFO").trim() == "1" {
            rig.vfo = " currVFO";
        }
        Ok(rig)
    }

    pub fn get_freq(&mut self) -> Result<u64> {
        let lines = self.get(&format!("f{}", self.vfo), 1)?;
        Ok(parse_f64(&lines[0])?.round().max(0.0) as u64)
    }

    pub fn set_freq(&mut self, hz: u64) -> Result<()> {
        self.set(&format!("F{} {hz}", self.vfo))
    }

    /// Returns the mode name and the passband width in Hz.
    pub fn get_mode(&mut self) -> Result<(String, i64)> {
        let lines = self.get(&format!("m{}", self.vfo), 2)?;
        let passband = parse_f64(&lines[1])?.round() as i64;
        Ok((lines[0].clone(), passband))
    }

    /// Sets the mode. A passband of 0 asks for the rig's default width.
    pub fn set_mode(&mut self, mode: &str, passband: i64) -> Result<()> {
        self.set(&format!("M{} {mode} {passband}", self.vfo))
    }

    /// Returns the name of the current VFO, such as `VFOA`.
    pub fn get_vfo(&mut self) -> Result<String> {
        // These two commands never take a VFO argument, even in VFO mode.
        Ok(self.get("v", 1)?.remove(0))
    }

    pub fn set_vfo(&mut self, vfo: &str) -> Result<()> {
        self.set(&format!("V {vfo}"))
    }

    /// Runs a VFO operation, such as `BAND_UP`.
    pub fn vfo_op(&mut self, op: &str) -> Result<()> {
        self.set(&format!("G{} {op}", self.vfo))
    }

    pub fn get_level(&mut self, level: &str) -> Result<f64> {
        let lines = self.get(&format!("l{} {level}", self.vfo), 1)?;
        parse_f64(&lines[0])
    }

    pub fn set_level(&mut self, level: &str, value: f64) -> Result<()> {
        self.set(&format!("L{} {level} {value:.3}", self.vfo))
    }

    /// Sets a level whose values are whole numbers, such as `AGC`.
    pub fn set_level_int(&mut self, level: &str, value: i32) -> Result<()> {
        self.set(&format!("L{} {level} {value}", self.vfo))
    }

    pub fn get_func(&mut self, func: &str) -> Result<bool> {
        let lines = self.get(&format!("u{} {func}", self.vfo), 1)?;
        Ok(parse_f64(&lines[0])? != 0.0)
    }

    pub fn set_func(&mut self, func: &str, on: bool) -> Result<()> {
        self.set(&format!("U{} {func} {}", self.vfo, on as u8))
    }

    fn send(&mut self, command: &str) -> Result<()> {
        let stream = self.stream.get_mut();
        stream.write_all(command.as_bytes())?;
        stream.write_all(b"\n")?;
        Ok(())
    }

    fn read_line(&mut self) -> Result<String> {
        let mut line = String::new();
        if self.stream.read_line(&mut line)? == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "server closed the connection").into());
        }
        Ok(line.trim().to_string())
    }

    /// Sends a query whose successful reply is `count` value lines. A failed
    /// query is answered with a single `RPRT <code>` line instead.
    fn get(&mut self, command: &str, count: usize) -> Result<Vec<String>> {
        self.send(command)?;
        let first = self.read_line()?;
        if let Some(code) = report_code(&first) {
            return Err(if code == 0 { RigError::Parse(first) } else { RigError::Rig(code) });
        }
        let mut lines = vec![first];
        while lines.len() < count {
            lines.push(self.read_line()?);
        }
        Ok(lines)
    }

    /// Sends a command whose reply is a single `RPRT <code>` line.
    fn set(&mut self, command: &str) -> Result<()> {
        self.send(command)?;
        let line = self.read_line()?;
        match report_code(&line) {
            Some(0) => Ok(()),
            Some(code) => Err(RigError::Rig(code)),
            None => Err(RigError::Parse(line)),
        }
    }
}

fn report_code(line: &str) -> Option<i32> {
    line.strip_prefix("RPRT ")?.trim().parse().ok()
}

fn parse_f64(text: &str) -> Result<f64> {
    text.trim().parse().map_err(|_| RigError::Parse(text.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    /// A one-connection server that behaves like rigctld for a few commands.
    fn fake_rig(vfo_mode: bool) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut out = stream.try_clone().unwrap();
            let mut freq = 14_074_000u64;
            let mut mode = ("USB".to_string(), 2400i64);
            let mut muted = false;
            let mut vfo = "VFOA".to_string();
            for line in BufReader::new(stream).lines() {
                let line = line.unwrap();
                let mut words: Vec<&str> = line.split_whitespace().collect();
                if vfo_mode && words.get(1) == Some(&"currVFO") {
                    words.remove(1);
                } else if vfo_mode && !["\\chk_vfo", "v", "V"].contains(&words[0]) {
                    writeln!(out, "RPRT -1").unwrap();
                    continue;
                }
                let reply = match words.as_slice() {
                    ["\\chk_vfo"] => format!("{}", vfo_mode as u8),
                    ["f"] => format!("{freq}"),
                    ["F", hz] => {
                        freq = hz.parse().unwrap();
                        "RPRT 0".into()
                    }
                    ["m"] => format!("{}\n{}", mode.0, mode.1),
                    ["M", m, pb] => {
                        mode = (m.to_string(), pb.parse().unwrap());
                        "RPRT 0".into()
                    }
                    ["v"] => vfo.clone(),
                    ["V", name] => {
                        vfo = name.to_string();
                        "RPRT 0".into()
                    }
                    ["G", "BAND_UP"] => {
                        freq = 18_100_000;
                        "RPRT 0".into()
                    }
                    ["l", "AF"] => "0.500".into(),
                    ["l", "STRENGTH"] => "-13".into(),
                    ["L", "AF", _] => "RPRT 0".into(),
                    ["u", "MUTE"] => format!("{}", muted as u8),
                    ["U", "MUTE", on] => {
                        muted = *on == "1";
                        "RPRT 0".into()
                    }
                    _ => "RPRT -11".into(),
                };
                writeln!(out, "{reply}").unwrap();
            }
        });
        addr
    }

    #[test]
    fn reads_and_writes_rig_state() {
        let mut rig = RigCtl::connect(&fake_rig(false)).unwrap();
        assert_eq!(rig.get_freq().unwrap(), 14_074_000);
        rig.set_freq(7_100_000).unwrap();
        assert_eq!(rig.get_freq().unwrap(), 7_100_000);

        assert_eq!(rig.get_mode().unwrap(), ("USB".to_string(), 2400));
        rig.set_mode("CW", 500).unwrap();
        assert_eq!(rig.get_mode().unwrap(), ("CW".to_string(), 500));

        assert_eq!(rig.get_level("AF").unwrap(), 0.5);
        assert_eq!(rig.get_level("STRENGTH").unwrap(), -13.0);
        rig.set_level("AF", 0.25).unwrap();

        assert_eq!(rig.get_vfo().unwrap(), "VFOA");
        rig.set_vfo("VFOB").unwrap();
        assert_eq!(rig.get_vfo().unwrap(), "VFOB");

        assert!(!rig.get_func("MUTE").unwrap());
        rig.vfo_op("BAND_UP").unwrap();
        assert_eq!(rig.get_freq().unwrap(), 18_100_000);
        assert!(matches!(rig.vfo_op("NOPE"), Err(RigError::Rig(-11))));
        rig.set_func("MUTE", true).unwrap();
        assert!(rig.get_func("MUTE").unwrap());
    }

    #[test]
    fn reports_refused_commands_and_stays_in_sync() {
        let mut rig = RigCtl::connect(&fake_rig(false)).unwrap();
        assert!(matches!(rig.get_level("NOPE"), Err(RigError::Rig(-11))));
        assert!(matches!(rig.set_level("NOPE", 1.0), Err(RigError::Rig(-11))));
        assert_eq!(rig.get_freq().unwrap(), 14_074_000);
    }

    #[test]
    fn adds_vfo_argument_in_vfo_mode() {
        let mut rig = RigCtl::connect(&fake_rig(true)).unwrap();
        assert_eq!(rig.get_freq().unwrap(), 14_074_000);
        rig.set_mode("LSB", 0).unwrap();
        assert_eq!(rig.get_mode().unwrap(), ("LSB".to_string(), 0));
        rig.set_vfo("VFOB").unwrap();
        assert_eq!(rig.get_vfo().unwrap(), "VFOB");
    }

    #[test]
    fn connection_refused_is_an_io_error() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        drop(listener);
        assert!(matches!(RigCtl::connect(&addr), Err(RigError::Io(_))));
    }
}
