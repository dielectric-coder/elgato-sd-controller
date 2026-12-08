//! Fine control of a level that the rig may round to coarser steps.

/// A level between 0 and 1 set from a dial.
///
/// A rig can hold a level in fewer steps than the dial has: sdroxide keeps
/// the RF gain of an SDRplay receiver in twenty. A small change is then
/// rounded back to where the level was, and starting again from the rig's
/// value at each step would never get anywhere. So the steps of the dial
/// add up here, until the rig's value moves.
pub struct Level {
    /// The value last asked for, before any rounding by the rig.
    fine: f32,
    /// What the rig reported once it had taken that value.
    echo: f32,
    /// True from a change until the rig's report of it is in.
    settling: bool,
}

impl Level {
    pub fn new() -> Self {
        Self { fine: 0.0, echo: f32::NAN, settling: false }
    }

    /// Applies `steps` steps of `step` and returns the value to ask for.
    /// `reported` is the rig's current value.
    pub fn turn(&mut self, reported: f32, steps: i8, step: f32) -> f32 {
        // Carry on from our own value while the rig still shows what it
        // made of it; start from the rig's value if it was changed since.
        let ours = self.settling || (reported - self.echo).abs() < 1e-4;
        let base = if ours { self.fine } else { reported };
        self.fine = (base + steps as f32 * step).clamp(0.0, 1.0);
        self.settling = true;
        self.fine
    }

    /// Notes the rig's value once it has had time to take the last change.
    pub fn settled(&mut self, reported: f32) {
        if self.settling {
            self.echo = reported;
            self.settling = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: f32 = 0.01;

    /// A rig that keeps the level in twenty steps, as sdroxide does.
    fn rounded(value: f32) -> f32 {
        (value * 19.0).round() / 19.0
    }

    #[test]
    fn follows_a_rig_that_keeps_the_exact_value() {
        let mut level = Level::new();
        let mut rig = 0.50;
        for expected in [0.51, 0.52, 0.53] {
            rig = level.turn(rig, 1, STEP);
            level.settled(rig);
            assert!((rig - expected).abs() < 1e-5);
        }
    }

    #[test]
    fn small_steps_add_up_until_a_coarse_rig_moves() {
        let mut level = Level::new();
        let mut rig = 1.0;
        let mut clicks = 0;
        while rig == 1.0 {
            rig = rounded(level.turn(rig, -1, STEP));
            level.settled(rig);
            clicks += 1;
            assert!(clicks < 10, "the level never moved");
        }
        // One step of the rig is 1/19, a little over five clicks; it
        // gives way at the half step.
        assert_eq!(clicks, 3);
        assert!((rig - 18.0 / 19.0).abs() < 1e-5);
    }

    #[test]
    fn fast_turns_add_up_before_the_rig_answers() {
        let mut level = Level::new();
        level.turn(0.50, 1, STEP);
        level.turn(0.50, 1, STEP);
        assert!((level.turn(0.50, 2, STEP) - 0.54).abs() < 1e-5);
    }

    #[test]
    fn starts_again_from_a_value_changed_on_the_radio() {
        let mut level = Level::new();
        let rig = level.turn(0.50, 1, STEP);
        level.settled(rig);
        // The level is then moved on the radio itself.
        assert!((level.turn(0.80, 1, STEP) - 0.81).abs() < 1e-5);
    }

    #[test]
    fn stays_within_bounds() {
        let mut level = Level::new();
        assert_eq!(level.turn(0.0, -5, STEP), 0.0);
        level.settled(0.0);
        assert_eq!(level.turn(1.0, 5, STEP), 1.0);
    }
}
