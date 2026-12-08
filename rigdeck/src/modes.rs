//! Mode keys: each key holds a group of related modes and steps through them
//! when pressed again.

/// One mode of a group.
pub struct Variant {
    /// Name shown on the key and on the touch strip.
    pub label: &'static str,
    /// Mode name in the rigctld protocol, or `None` when that protocol has
    /// no way to select this mode.
    pub mode: Option<&'static str>,
}

pub struct Group {
    pub variants: &'static [Variant],
}

const fn on(label: &'static str, mode: &'static str) -> Variant {
    Variant { label, mode: Some(mode) }
}

/// The mode keys, in key order.
///
/// NFM is narrow FM, which the rigctld protocol calls `FM`.
pub const GROUPS: &[Group] = &[
    Group { variants: &[on("CWL", "CWR"), on("CWU", "CW")] },
    Group { variants: &[on("LSB", "LSB"), on("USB", "USB")] },
    Group { variants: &[on("AM", "AM"), on("SAM", "SAM")] },
    Group { variants: &[on("WFM", "WFM"), on("NFM", "FM")] },
];

impl Group {
    fn position(&self, mode: &str) -> Option<usize> {
        self.variants.iter().position(|v| v.mode == Some(mode))
    }

    /// The first selectable variant after `index`, wrapping around.
    fn next_available(&self, index: usize) -> Option<usize> {
        let count = self.variants.len();
        (1..=count).map(|step| (index + step) % count).find(|&i| self.variants[i].mode.is_some())
    }
}

/// Filter width, in Hz, that the filter dial comes back to for a rigctld
/// mode. `None` leaves the choice to the rig.
///
/// A rig cannot be relied on for this: asked for its default width in the
/// mode it is already in, sdroxide keeps the current width.
pub fn default_width(mode: &str) -> Option<i64> {
    match mode {
        "CW" | "CWR" => Some(500),
        "USB" | "LSB" => Some(2_700),
        "AM" | "SAM" => Some(6_000),
        "FM" => Some(16_000),
        "WFM" => Some(192_000),
        "PKTUSB" | "PKTLSB" => Some(3_100),
        _ => None,
    }
}

/// Index of the group that contains the rig's mode, if any.
pub fn group_of(mode: &str) -> Option<usize> {
    GROUPS.iter().position(|g| g.position(mode).is_some())
}

/// Remembers which variant each key last selected.
pub struct ModeKeys {
    chosen: Vec<usize>,
    /// Set when the variant was chosen from the key, until the rig reports
    /// that very mode. Some radios report one mode for two variants of a
    /// group (sdroxide answers `CW` for both CW sidebands) and so never
    /// confirm: the pinned choice then stays on display instead of following
    /// the report.
    pinned: Vec<bool>,
    /// Group of the mode last reported by the rig.
    reported_group: Option<usize>,
}

impl ModeKeys {
    pub fn new() -> Self {
        let chosen = GROUPS.iter().map(|g| g.variants.iter().position(|v| v.mode.is_some()).unwrap_or(0)).collect();
        Self { chosen, pinned: vec![false; GROUPS.len()], reported_group: None }
    }

    /// The variant a key currently stands for.
    pub fn shown(&self, group: usize) -> &'static Variant {
        &GROUPS[group].variants[self.chosen[group]]
    }

    /// Index, within its group, of the variant a key currently stands for.
    pub fn shown_index(&self, group: usize) -> usize {
        self.chosen[group]
    }

    /// Follows the mode reported by the rig. Pass what the rig itself
    /// answered, not a value changed locally ahead of it.
    pub fn observe(&mut self, mode: &str) {
        let group = group_of(mode);
        if group != self.reported_group {
            // The rig left a group: its key goes back to following reports.
            if let Some(left) = self.reported_group {
                self.pinned[left] = false;
            }
            self.reported_group = group;
        }
        let Some(group) = group else { return };
        let reported = GROUPS[group].position(mode).expect("group_of found the mode in this group");
        if reported == self.chosen[group] {
            self.pinned[group] = false;
        } else if !self.pinned[group] {
            self.chosen[group] = reported;
        }
    }

    /// Handles a press on a mode key. Returns the rigctld mode to select, or
    /// `None` when there is nothing to change.
    ///
    /// A press on another group's key recalls that key's last variant; a
    /// press on the current group's key steps to its next variant.
    pub fn press(&mut self, group: usize, current_mode: &str) -> Option<&'static str> {
        let variants = GROUPS[group].variants;
        let current = self.chosen[group];
        let active = group_of(current_mode) == Some(group);
        let target = if active || variants[current].mode.is_none() {
            GROUPS[group].next_available(current)?
        } else {
            current
        };
        if active && target == current {
            return None;
        }
        self.chosen[group] = target;
        self.pinned[group] = true;
        variants[target].mode
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CW: usize = 0;
    const SSB: usize = 1;
    const FM: usize = 3;

    #[test]
    fn every_mode_on_a_key_has_a_default_width() {
        for group in GROUPS {
            for variant in group.variants {
                assert!(variant.mode.is_none_or(|mode| default_width(mode).is_some()), "{}", variant.label);
            }
        }
        assert_eq!(default_width("CWR"), Some(500));
        assert_eq!(default_width("RTTY"), None);
    }

    #[test]
    fn finds_the_group_of_a_mode() {
        assert_eq!(group_of("USB"), Some(SSB));
        assert_eq!(group_of("CWR"), Some(CW));
        assert_eq!(group_of("PKTLSB"), None);
        assert_eq!(group_of("FM"), Some(FM));
        assert_eq!(group_of("WFM"), Some(FM));
        assert_eq!(group_of("RTTY"), None);
    }

    #[test]
    fn pressing_the_current_group_steps_through_it() {
        let mut keys = ModeKeys::new();
        keys.observe("LSB");
        assert_eq!(keys.press(SSB, "LSB"), Some("USB"));
        keys.observe("USB");
        assert_eq!(keys.shown(SSB).label, "USB");
        assert_eq!(keys.press(SSB, "USB"), Some("LSB"));
    }

    #[test]
    fn pressing_another_group_recalls_its_last_variant() {
        let mut keys = ModeKeys::new();
        keys.observe("USB");
        assert_eq!(keys.press(CW, "USB"), Some("CWR"));
        keys.observe("CWR");
        assert_eq!(keys.press(SSB, "CWR"), Some("USB"));
    }

    #[test]
    fn follows_a_mode_changed_on_the_radio() {
        let mut keys = ModeKeys::new();
        keys.observe("SAM");
        assert_eq!(keys.shown(2).label, "SAM");
        keys.observe("AM");
        assert_eq!(keys.shown(2).label, "AM");
    }

    #[test]
    fn keeps_the_chosen_sideband_when_the_rig_reports_one_mode_for_both() {
        let mut keys = ModeKeys::new();
        keys.observe("USB");
        assert_eq!(keys.press(CW, "USB"), Some("CWR"));
        // sdroxide answers CW whichever sideband was asked for.
        keys.observe("CW");
        assert_eq!(keys.shown(CW).label, "CWL");
        assert_eq!(keys.press(CW, "CW"), Some("CW"));
        keys.observe("CW");
        assert_eq!(keys.shown(CW).label, "CWU");
        assert_eq!(keys.press(CW, "CW"), Some("CWR"));
        keys.observe("CW");
        assert_eq!(keys.shown(CW).label, "CWL");
    }

    #[test]
    fn forgets_the_pinned_choice_once_the_group_is_left() {
        let mut keys = ModeKeys::new();
        keys.observe("USB");
        keys.press(CW, "USB");
        keys.observe("CW");
        keys.observe("USB");
        keys.observe("CW");
        assert_eq!(keys.shown(CW).label, "CWU");
    }

    #[test]
    fn follows_the_radio_again_once_it_confirmed_the_choice() {
        let mut keys = ModeKeys::new();
        keys.observe("LSB");
        assert_eq!(keys.press(SSB, "LSB"), Some("USB"));
        // The rig still reports the old mode for a moment.
        keys.observe("LSB");
        assert_eq!(keys.shown(SSB).label, "USB");
        keys.observe("USB");
        // Later the mode is changed on the radio itself.
        keys.observe("LSB");
        assert_eq!(keys.shown(SSB).label, "LSB");
    }

    #[test]
    fn steps_between_wide_and_narrow_fm() {
        let mut keys = ModeKeys::new();
        keys.observe("USB");
        assert_eq!(keys.press(FM, "USB"), Some("WFM"));
        keys.observe("WFM");
        assert_eq!(keys.press(FM, "WFM"), Some("FM"));
        keys.observe("FM");
        assert_eq!(keys.shown(FM).label, "NFM");
        assert_eq!(keys.shown_index(FM), 1);
    }
}
