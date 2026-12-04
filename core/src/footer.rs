//! The panel footer's words and pictures: Logs, and the two New buttons.
//!
//! The desktop and the phone both draw their footers from here, in the same
//! strokes as the More menu's pictures, so the two cannot drift apart.

use crate::more_menu::Shape;

/// What the footer's two New buttons say beside their pictures.
pub const NEW_LABEL: &str = "New";

/// What each button says when the pointer rests on it.
pub const LOGS_TIP: &str = "View application logs";
pub const MULTIMEDIA_TIP: &str = "Add from voice, text, or picture";
pub const MANUAL_TIP: &str = "Add manually";

/// Multimedia entry: a framed picture of a sun over a hill.
pub const MULTIMEDIA: &[Shape] = &[
	Shape::RoundedRect {
		x: 3.0,
		y: 3.0,
		width: 18.0,
		height: 18.0,
		radius: 2.5,
	},
	Shape::Circle {
		x: 8.5,
		y: 8.5,
		radius: 2.0,
	},
	Shape::Lines(&[(6.0, 21.0), (15.0, 12.0), (21.0, 18.0)]),
];

/// Manual entry: an open hand, four fingers up and the thumb out to the left.
pub const MANUAL: &[Shape] = &[
	// Index finger.
	Shape::Lines(&[(6.0, 14.0), (6.0, 6.0)]),
	fingertip(8.0, 6.0),
	// Middle finger, then the ring finger, each sharing an edge with the last.
	Shape::Lines(&[(10.0, 11.0), (10.0, 4.0)]),
	fingertip(12.0, 4.0),
	Shape::Lines(&[(14.0, 4.0), (14.0, 11.0)]),
	fingertip(16.0, 6.0),
	Shape::Lines(&[(18.0, 6.0), (18.0, 12.0)]),
	// Little finger, running down into the heel of the hand.
	fingertip(20.0, 9.0),
	Shape::Lines(&[(22.0, 9.0), (22.0, 14.0)]),
	Shape::Arc {
		x: 14.0,
		y: 14.0,
		radius: 8.0,
		from: 0.0,
		to: 90.0,
	},
	Shape::Lines(&[(14.0, 22.0), (12.0, 22.0)]),
	Shape::Arc {
		x: 12.0,
		y: 14.0,
		radius: 8.0,
		from: 90.0,
		to: 135.0,
	},
	// The thumb, out along the diagonal and back in to the index finger.
	Shape::Lines(&[(6.34, 19.66), (2.8, 16.12)]),
	Shape::Arc {
		x: 4.21,
		y: 14.71,
		radius: 2.0,
		from: 135.0,
		to: 315.0,
	},
	Shape::Lines(&[(5.62, 13.3), (7.0, 14.68)]),
];

/// The rounded top of a finger two units either side of `x`.
const fn fingertip(x: f32, y: f32) -> Shape {
	Shape::Arc {
		x,
		y,
		radius: 2.0,
		from: 180.0,
		to: 360.0,
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Where each stroke starts and ends, for checking that they meet.
	fn ends(shape: Shape) -> Option<((f32, f32), (f32, f32))> {
		match shape {
			Shape::Lines(points) => Some((points[0], points[points.len() - 1])),
			Shape::Arc {
				x,
				y,
				radius,
				from,
				to,
			} => {
				let at = |degrees: f32| {
					let (sin, cos) = degrees.to_radians().sin_cos();
					(x + radius * cos, y + radius * sin)
				};
				Some((at(from), at(to)))
			}
			_ => None,
		}
	}

	#[test]
	fn the_hands_outline_runs_unbroken_from_the_little_finger_to_the_thumb() {
		// From the little finger's tip round the heel to the thumb's knuckle.
		let outline = &MANUAL[7..];
		for pair in outline.windows(2) {
			let (_, end) = ends(pair[0]).unwrap();
			let (start, _) = ends(pair[1]).unwrap();
			assert!(
				(end.0 - start.0).abs() < 0.02 && (end.1 - start.1).abs() < 0.02,
				"{:?} ends at {end:?} but {:?} starts at {start:?}",
				pair[0],
				pair[1],
			);
		}
	}
}
