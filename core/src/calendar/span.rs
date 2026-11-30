//! The length of a start-to-end span, as the editors' duration stepper shows
//! and changes it.

/// How far one press of the stepper moves the length.
pub const STEP_MINUTES: i64 = 15;

/// The length one press longer or shorter. An off-grid length snaps to the
/// next quarter hour in that direction, and a span never shrinks below one
/// step.
pub fn step(minutes: i64, longer: bool) -> i64 {
	let minutes = minutes.max(0);
	if longer {
		(minutes / STEP_MINUTES + 1) * STEP_MINUTES
	} else {
		((minutes - 1).max(0) / STEP_MINUTES * STEP_MINUTES).max(STEP_MINUTES)
	}
}

/// Whether the span can be made any shorter.
pub fn can_shorten(minutes: i64) -> bool {
	minutes > STEP_MINUTES
}

/// "40 min", "1 hr 30 min", "2 hr", "1 day 3 hr".
pub fn label(minutes: i64) -> String {
	let minutes = minutes.max(0);
	let (days, hours, minutes) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
	let plural = |n: i64| if n == 1 { "" } else { "s" };
	match (days, hours, minutes) {
		(0, 0, m) => format!("{m} min"),
		(0, h, 0) => format!("{h} hr"),
		(0, h, m) => format!("{h} hr {m} min"),
		(d, 0, _) => format!("{d} day{}", plural(d)),
		(d, h, _) => format!("{d} day{} {h} hr", plural(d)),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn steps_move_by_quarter_hours_and_snap_off_grid_lengths() {
		assert_eq!(step(30, true), 45);
		assert_eq!(step(30, false), 15);
		assert_eq!(step(40, true), 45);
		assert_eq!(step(40, false), 30);
		assert_eq!(step(5, true), 15);
	}

	#[test]
	fn a_span_never_shrinks_below_one_step() {
		assert_eq!(step(15, false), 15);
		assert_eq!(step(5, false), 15);
		assert!(!can_shorten(15));
		assert!(can_shorten(16));
	}

	#[test]
	fn labels_read_naturally() {
		assert_eq!(label(40), "40 min");
		assert_eq!(label(60), "1 hr");
		assert_eq!(label(90), "1 hr 30 min");
		assert_eq!(label(1440), "1 day");
		assert_eq!(label(1440 * 2 + 180), "2 days 3 hr");
	}
}
