//! Amateur bands, used to jump from one band to the next.

pub struct Band {
    pub name: &'static str,
    pub low: u64,
    pub high: u64,
    /// Frequency to go to the first time the band is selected.
    pub default: u64,
}

pub const BANDS: &[Band] = &[
    Band { name: "160m", low: 1_800_000, high: 2_000_000, default: 1_840_000 },
    Band { name: "80m", low: 3_500_000, high: 4_000_000, default: 3_650_000 },
    Band { name: "60m", low: 5_250_000, high: 5_450_000, default: 5_357_000 },
    Band { name: "40m", low: 7_000_000, high: 7_300_000, default: 7_100_000 },
    Band { name: "30m", low: 10_100_000, high: 10_150_000, default: 10_136_000 },
    Band { name: "20m", low: 14_000_000, high: 14_350_000, default: 14_200_000 },
    Band { name: "17m", low: 18_068_000, high: 18_168_000, default: 18_130_000 },
    Band { name: "15m", low: 21_000_000, high: 21_450_000, default: 21_250_000 },
    Band { name: "12m", low: 24_890_000, high: 24_990_000, default: 24_940_000 },
    Band { name: "10m", low: 28_000_000, high: 29_700_000, default: 28_400_000 },
    Band { name: "6m", low: 50_000_000, high: 54_000_000, default: 50_150_000 },
    Band { name: "2m", low: 144_000_000, high: 148_000_000, default: 144_300_000 },
    Band { name: "70cm", low: 420_000_000, high: 450_000_000, default: 432_200_000 },
];

/// Index of the band containing `freq`, if any.
pub fn band_of(freq: u64) -> Option<usize> {
    BANDS.iter().position(|b| (b.low..=b.high).contains(&freq))
}

/// Index of the first band entirely above `freq`, or above the band it is in.
pub fn band_above(freq: u64) -> Option<usize> {
    BANDS.iter().position(|b| b.low > freq)
}

/// Index of the last band entirely below `freq`, or below the band it is in.
pub fn band_below(freq: u64) -> Option<usize> {
    BANDS.iter().rposition(|b| b.high < freq)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(index: Option<usize>) -> Option<&'static str> {
        index.map(|i| BANDS[i].name)
    }

    #[test]
    fn finds_the_current_band() {
        assert_eq!(name(band_of(14_074_000)), Some("20m"));
        assert_eq!(name(band_of(7_000_000)), Some("40m"));
        assert_eq!(name(band_of(7_300_000)), Some("40m"));
        assert_eq!(band_of(9_500_000), None);
    }

    #[test]
    fn steps_from_inside_a_band() {
        assert_eq!(name(band_above(14_074_000)), Some("17m"));
        assert_eq!(name(band_below(14_074_000)), Some("30m"));
    }

    #[test]
    fn steps_from_between_bands() {
        assert_eq!(name(band_above(9_500_000)), Some("30m"));
        assert_eq!(name(band_below(9_500_000)), Some("40m"));
    }

    #[test]
    fn stops_at_the_ends() {
        assert_eq!(band_below(1_900_000), None);
        assert_eq!(band_below(500_000), None);
        assert_eq!(band_above(432_000_000), None);
        assert_eq!(band_above(1_296_000_000), None);
    }

    #[test]
    fn bands_are_sorted_and_defaults_are_inside() {
        for pair in BANDS.windows(2) {
            assert!(pair[0].high < pair[1].low);
        }
        for band in BANDS {
            assert!((band.low..=band.high).contains(&band.default), "{}", band.name);
        }
    }
}
