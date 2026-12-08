//! Band tables for the three ITU regions, for the band changes rigdeck works
//! out by itself.
//!
//! The edges are those of the ITU allocations and the IARU band plans.
//! Countries differ in places: these are regional outlines, good enough to
//! jump from band to band, not a statement of what may be transmitted where.

/// ITU region: 1 is Europe, Africa, the Middle East and northern Asia; 2 is
/// the Americas; 3 is the rest of Asia and Oceania.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Region {
    R1,
    R2,
    R3,
}

impl Region {
    /// Reads `1`, `2` or `3`, with or without a leading `R`.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim_start_matches(['R', 'r']) {
            "1" => Some(Region::R1),
            "2" => Some(Region::R2),
            "3" => Some(Region::R3),
            _ => None,
        }
    }

    /// Name of the region, as written in the saved band memory.
    pub fn label(self) -> &'static str {
        match self {
            Region::R1 => "R1",
            Region::R2 => "R2",
            Region::R3 => "R3",
        }
    }

    /// Amateur bands, 160 m to 70 cm.
    pub fn ham(self) -> &'static [Band] {
        match self {
            Region::R1 => HAM_R1,
            Region::R2 => HAM_R2,
            Region::R3 => HAM_R3,
        }
    }

    /// Broadcast bands: long wave where it exists, medium wave, the
    /// short-wave bands from 120 m to 11 m, and FM.
    pub fn broadcast(self) -> &'static [Band] {
        match self {
            Region::R1 => BROADCAST_R1,
            Region::R2 => BROADCAST_R2,
            Region::R3 => BROADCAST_R3,
        }
    }
}

/// A band, by its edges in Hz.
pub struct Band {
    pub low: u64,
    pub high: u64,
}

impl Band {
    /// Frequency to tune to when arriving on the band: its middle, on a
    /// multiple of 5 kHz.
    pub fn land(&self) -> u64 {
        (self.low + self.high) / 2 / 5_000 * 5_000
    }

    /// Whether this is the FM broadcast band, where wide FM is needed.
    pub fn is_fm_broadcast(&self) -> bool {
        self.low >= 76_000_000 && self.high <= 108_000_000
    }
}

/// A band from its edges in kHz.
const fn khz(low: u64, high: u64) -> Band {
    Band { low: low * 1000, high: high * 1000 }
}

const HAM_R1: &[Band] = &[
    khz(1_810, 2_000),
    khz(3_500, 3_800),
    khz(5_351, 5_367),
    khz(7_000, 7_200),
    khz(10_100, 10_150),
    khz(14_000, 14_350),
    khz(18_068, 18_168),
    khz(21_000, 21_450),
    khz(24_890, 24_990),
    khz(28_000, 29_700),
    khz(50_000, 52_000),
    khz(144_000, 146_000),
    khz(430_000, 440_000),
];

const HAM_R2: &[Band] = &[
    khz(1_800, 2_000),
    khz(3_500, 4_000),
    khz(5_351, 5_367),
    khz(7_000, 7_300),
    khz(10_100, 10_150),
    khz(14_000, 14_350),
    khz(18_068, 18_168),
    khz(21_000, 21_450),
    khz(24_890, 24_990),
    khz(28_000, 29_700),
    khz(50_000, 54_000),
    khz(144_000, 148_000),
    khz(430_000, 450_000),
];

const HAM_R3: &[Band] = &[
    khz(1_800, 2_000),
    khz(3_500, 3_900),
    khz(5_351, 5_367),
    khz(7_000, 7_200),
    khz(10_100, 10_150),
    khz(14_000, 14_350),
    khz(18_068, 18_168),
    khz(21_000, 21_450),
    khz(24_890, 24_990),
    khz(28_000, 29_700),
    khz(50_000, 54_000),
    khz(144_000, 148_000),
    khz(430_000, 440_000),
];

const BROADCAST_R1: &[Band] = &[
    khz(148, 284),
    khz(526, 1_607),
    khz(2_300, 2_498),
    khz(3_200, 3_400),
    khz(3_950, 4_000),
    khz(4_750, 5_060),
    khz(5_900, 6_200),
    khz(7_200, 7_450),
    khz(9_400, 9_900),
    khz(11_600, 12_100),
    khz(13_570, 13_870),
    khz(15_100, 15_800),
    khz(17_480, 17_900),
    khz(18_900, 19_020),
    khz(21_450, 21_850),
    khz(25_670, 26_100),
    khz(87_500, 108_000),
];

/// No long wave and no 75 m band in this region, and a narrower 41 m band.
const BROADCAST_R2: &[Band] = &[
    khz(525, 1_705),
    khz(2_300, 2_495),
    khz(3_200, 3_400),
    khz(4_750, 5_060),
    khz(5_900, 6_200),
    khz(7_300, 7_400),
    khz(9_400, 9_900),
    khz(11_600, 12_100),
    khz(13_570, 13_870),
    khz(15_100, 15_800),
    khz(17_480, 17_900),
    khz(18_900, 19_020),
    khz(21_450, 21_850),
    khz(25_670, 26_100),
    khz(88_000, 108_000),
];

/// No long wave in this region.
const BROADCAST_R3: &[Band] = &[
    khz(526, 1_607),
    khz(2_300, 2_495),
    khz(3_200, 3_400),
    khz(3_900, 4_000),
    khz(4_750, 5_060),
    khz(5_900, 6_200),
    khz(7_200, 7_450),
    khz(9_400, 9_900),
    khz(11_600, 12_100),
    khz(13_570, 13_870),
    khz(15_100, 15_800),
    khz(17_480, 17_900),
    khz(18_900, 19_020),
    khz(21_450, 21_850),
    khz(25_670, 26_100),
    khz(87_000, 108_000),
];

/// Index of the first band of `table` entirely above `freq`, or entirely
/// below it. From inside a band, that is the next band in that direction.
fn beside(table: &[Band], freq: u64, up: bool) -> Option<usize> {
    if up { table.iter().position(|band| band.low > freq) } else { table.iter().rposition(|band| band.high < freq) }
}

/// Steps through the bands of a table, remembering the last frequency used
/// on each so that coming back to a band returns to it.
pub struct Memory {
    table: &'static [Band],
    last: Vec<Option<u64>>,
}

impl Memory {
    pub fn new(table: &'static [Band]) -> Self {
        Self { table, last: vec![None; table.len()] }
    }

    /// Notes the frequency the rig is on. Call it whenever it may have
    /// changed, however it was changed. Returns whether this changed what
    /// is remembered.
    pub fn observe(&mut self, freq: u64) -> bool {
        match self.table.iter().position(|band| band.low <= freq && freq <= band.high) {
            Some(index) if self.last[index] != Some(freq) => {
                self.last[index] = Some(freq);
                true
            }
            _ => false,
        }
    }

    /// What is remembered, as (lower edge of the band, frequency) pairs.
    pub fn entries(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        self.table.iter().zip(&self.last).filter_map(|(band, last)| Some((band.low, (*last)?)))
    }

    /// Puts back a frequency read from a saved memory. It is ignored
    /// unless a band starts at `low` and holds `freq`.
    pub fn restore(&mut self, low: u64, freq: u64) {
        if let Some(index) = self.table.iter().position(|band| band.low == low && freq <= band.high && freq >= low) {
            self.last[index] = Some(freq);
        }
    }

    /// The next band up or down from `freq`, with the frequency to tune to:
    /// the last one used there, or the band's own landing frequency.
    pub fn step(&self, freq: u64, up: bool) -> Option<(&'static Band, u64)> {
        let index = beside(self.table, freq, up)?;
        let band = &self.table[index];
        Some((band, self.last[index].unwrap_or(band.land())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGIONS: [Region; 3] = [Region::R1, Region::R2, Region::R3];

    fn land(table: &'static [Band], freq: u64, up: bool) -> Option<u64> {
        Memory::new(table).step(freq, up).map(|(_, hz)| hz)
    }

    #[test]
    fn comes_back_to_the_last_frequency_of_a_band() {
        let mut memory = Memory::new(Region::R2.ham());
        assert!(memory.observe(14_074_000));
        assert!(!memory.observe(14_074_000));
        // Up to 17 m, a band not visited yet: its landing frequency.
        let (_, hz) = memory.step(14_074_000, true).unwrap();
        assert_eq!(hz, 18_115_000);
        memory.observe(hz);
        memory.observe(18_100_000);
        // Back down to 20 m, then up again.
        assert_eq!(memory.step(18_100_000, false).unwrap().1, 14_074_000);
        assert_eq!(memory.step(14_074_000, true).unwrap().1, 18_100_000);
    }

    #[test]
    fn ignores_frequencies_outside_every_band() {
        let mut memory = Memory::new(Region::R2.ham());
        memory.observe(14_074_000);
        // 13.57 MHz is in no amateur band: 20 m keeps its frequency.
        assert!(!memory.observe(13_570_000));
        assert_eq!(memory.step(13_570_000, true).unwrap().1, 14_074_000);
        assert_eq!(memory.step(13_570_000, false).unwrap().1, 10_125_000);
    }

    #[test]
    fn reads_a_region() {
        assert_eq!(Region::parse("1"), Some(Region::R1));
        assert_eq!(Region::parse("R2"), Some(Region::R2));
        assert_eq!(Region::parse("r3"), Some(Region::R3));
        assert_eq!(Region::parse("4"), None);
        assert_eq!(Region::parse(""), None);
    }

    #[test]
    fn finds_the_amateur_band_beside_a_frequency() {
        let ham = Region::R2.ham();
        // From the 22 m broadcast band.
        assert_eq!(land(ham, 13_570_000, true), Some(14_175_000));
        assert_eq!(land(ham, 13_570_000, false), Some(10_125_000));
        // From inside a band, the next one.
        assert_eq!(land(ham, 14_257_000, true), Some(18_115_000));
        assert_eq!(land(ham, 14_257_000, false), Some(10_125_000));
        // Nothing beyond the ends.
        assert_eq!(land(ham, 1_000_000, false), None);
        assert_eq!(land(ham, 500_000_000, true), None);
        assert_eq!(land(ham, 500_000_000, false), Some(440_000_000));
    }

    #[test]
    fn finds_the_broadcast_band_beside_a_frequency() {
        let broadcast = Region::R2.broadcast();
        // From the 20 m amateur band.
        assert_eq!(land(broadcast, 14_200_000, true), Some(15_450_000));
        assert_eq!(land(broadcast, 14_200_000, false), Some(13_720_000));
        // From inside the 31 m band.
        assert_eq!(land(broadcast, 9_650_000, true), Some(11_850_000));
        assert_eq!(land(broadcast, 9_650_000, false), Some(7_350_000));
        // The ends: medium wave and FM.
        assert_eq!(land(broadcast, 1_000_000, false), None);
        assert_eq!(land(broadcast, 25_885_000, true), Some(98_000_000));
        assert_eq!(land(broadcast, 98_000_000, true), None);
    }

    #[test]
    fn regions_differ_where_they_should() {
        // 40 m is wider in region 2; 80 m differs in all three.
        assert_eq!(land(Region::R1.ham(), 5_000_000, true), Some(5_355_000));
        assert_eq!(land(Region::R1.ham(), 6_000_000, true), Some(7_100_000));
        assert_eq!(land(Region::R2.ham(), 6_000_000, true), Some(7_150_000));
        assert_eq!(land(Region::R1.ham(), 3_000_000, true), Some(3_650_000));
        assert_eq!(land(Region::R2.ham(), 3_000_000, true), Some(3_750_000));
        assert_eq!(land(Region::R3.ham(), 3_000_000, true), Some(3_700_000));
        // Long wave only exists in region 1.
        assert_eq!(land(Region::R1.broadcast(), 400_000, false), Some(215_000));
        assert_eq!(land(Region::R2.broadcast(), 400_000, false), None);
        assert_eq!(land(Region::R3.broadcast(), 400_000, false), None);
    }

    #[test]
    fn only_the_last_broadcast_band_is_fm() {
        for region in REGIONS {
            let (fm, others) = region.broadcast().split_last().unwrap();
            assert!(fm.is_fm_broadcast());
            assert!(others.iter().all(|band| !band.is_fm_broadcast()));
            assert!(region.ham().iter().all(|band| !band.is_fm_broadcast()));
        }
    }

    #[test]
    fn tables_are_in_order_and_land_inside_their_band() {
        for region in REGIONS {
            for table in [region.ham(), region.broadcast()] {
                for band in table {
                    assert!(band.low <= band.land() && band.land() <= band.high, "{}", band.low);
                }
                for pair in table.windows(2) {
                    assert!(pair[0].high <= pair[1].low);
                }
            }
        }
    }
}
