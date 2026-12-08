//! Keeps the last frequency of each band on disk, so that it survives a
//! restart.
//!
//! The file is plain text, one remembered frequency per line:
//! `<region> <ham|bcb> <lower edge of the band in Hz> <frequency in Hz>`.
//! It holds every region; only the lines of the region in use are replaced.

use std::io;
use std::path::{Path, PathBuf};

use crate::bands::{Memory, Region};

const HAM: &str = "ham";
const BROADCAST: &str = "bcb";

/// Where the file lives: `$XDG_STATE_HOME/rigdeck/bands`, or
/// `~/.local/state/rigdeck/bands`. `None` when neither variable is set.
pub fn default_path() -> Option<PathBuf> {
    let absolute = |name| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let state = absolute("XDG_STATE_HOME").or_else(|| Some(absolute("HOME")?.join(".local/state")))?;
    Some(state.join("rigdeck/bands"))
}

/// Fills the memories from the file. A missing file leaves them empty;
/// lines that do not fit the tables are skipped.
pub fn load(path: &Path, region: Region, ham: &mut Memory, broadcast: &mut Memory) -> io::Result<()> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [line_region, kind, low, freq] = words.as_slice() else { continue };
        let (Ok(low), Ok(freq)) = (low.parse(), freq.parse()) else { continue };
        if *line_region != region.label() {
            continue;
        }
        match *kind {
            HAM => ham.restore(low, freq),
            BROADCAST => broadcast.restore(low, freq),
            _ => {}
        }
    }
    Ok(())
}

/// Writes the memories of `region`, keeping the lines of the other regions.
/// The file is replaced in one step, so a crash cannot leave it half
/// written.
pub fn save(path: &Path, region: Region, ham: &Memory, broadcast: &Memory) -> io::Result<()> {
    let mut text = String::new();
    if let Ok(old) = std::fs::read_to_string(path) {
        for line in old.lines() {
            if line.split_whitespace().next().is_some_and(|r| r != region.label()) {
                text.push_str(line);
                text.push('\n');
            }
        }
    }
    for (kind, memory) in [(HAM, ham), (BROADCAST, broadcast)] {
        for (low, freq) in memory.entries() {
            text.push_str(&format!("{} {kind} {low} {freq}\n", region.label()));
        }
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memories(region: Region) -> (Memory, Memory) {
        (Memory::new(region.ham()), Memory::new(region.broadcast()))
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rigdeck-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("nested/bands")
    }

    #[test]
    fn saves_and_loads_the_frequencies() {
        let path = scratch("roundtrip");
        let (mut ham, mut broadcast) = memories(Region::R2);
        ham.observe(14_074_000);
        ham.observe(7_030_000);
        broadcast.observe(9_580_000);
        save(&path, Region::R2, &ham, &broadcast).unwrap();

        let (mut ham, mut broadcast) = memories(Region::R2);
        load(&path, Region::R2, &mut ham, &mut broadcast).unwrap();
        assert_eq!(ham.step(10_120_000, true).unwrap().1, 14_074_000);
        assert_eq!(ham.step(10_120_000, false).unwrap().1, 7_030_000);
        assert_eq!(broadcast.step(11_700_000, false).unwrap().1, 9_580_000);
        std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn keeps_each_region_apart() {
        let path = scratch("regions");
        let (mut ham, broadcast) = memories(Region::R1);
        ham.observe(7_100_000);
        save(&path, Region::R1, &ham, &broadcast).unwrap();
        let (mut ham, broadcast) = memories(Region::R2);
        ham.observe(7_250_000);
        save(&path, Region::R2, &ham, &broadcast).unwrap();

        let (mut ham, mut broadcast) = memories(Region::R1);
        load(&path, Region::R1, &mut ham, &mut broadcast).unwrap();
        assert_eq!(ham.step(6_000_000, true).unwrap().1, 7_100_000);
        let (mut ham, mut broadcast) = memories(Region::R2);
        load(&path, Region::R2, &mut ham, &mut broadcast).unwrap();
        assert_eq!(ham.step(6_000_000, true).unwrap().1, 7_250_000);
        std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn a_missing_or_damaged_file_is_harmless() {
        let path = scratch("damaged");
        let (mut ham, mut broadcast) = memories(Region::R2);
        load(&path, Region::R2, &mut ham, &mut broadcast).unwrap();

        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Rubbish, an unknown band, and a frequency outside its band.
        std::fs::write(&path, "hello\nR2 ham x y\nR2 ham 123 456\nR2 ham 14000000 99\nR2 ham 7000000 7040000\n").unwrap();
        load(&path, Region::R2, &mut ham, &mut broadcast).unwrap();
        assert_eq!(ham.step(10_120_000, true).unwrap().1, 14_175_000);
        assert_eq!(ham.step(10_120_000, false).unwrap().1, 7_040_000);
        std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }
}
