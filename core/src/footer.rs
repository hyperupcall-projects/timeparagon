//! The panel footer's words and pictures: Logs, and the two New buttons.
//!
//! The desktop and the phone both draw their footers from here, in the same
//! strokes as the More menu's pictures, so the two cannot drift apart.

use crate::more_menu::Shape;
use iced_core::Color;

/// What the footer's two New buttons say beside their pictures.
pub const NEW_LABEL: &str = "New";

/// What each button says when the pointer rests on it.
pub const LOGS_TIP: &str = "View application logs";
pub const MULTIMEDIA_TIP: &str = "Add from voice, text, or picture";
pub const MANUAL_TIP: &str = "Add manually";

/// Logs: a terminal, as on the phone's More tile.
pub const LOGS: &[Shape] = crate::more_menu::LOGS;

/// Each picture's ink, deep on a light theme and bright on a dark one: the
/// logs in a terminal's green and the multimedia picture in a sky's blue.
pub fn logs_color(dark: bool) -> Color {
	rgb(if dark { 0x68_D3_91 } else { 0x2F_85_5A })
}

pub fn multimedia_color(dark: bool) -> Color {
	rgb(if dark { 0x63_B3_ED } else { 0x2B_6C_B0 })
}

/// The hand is filled in an emoji's yellow on either theme, and outlined in
/// a deeper gold that keeps its fingers apart.
pub fn manual_color(dark: bool) -> Color {
	rgb(if dark { 0xE0_A8_2E } else { 0xC2_8A_0E })
}

pub const MANUAL_FILL: Color = rgb(0xFF_CC_4D);

const fn rgb(rgb: u32) -> Color {
	Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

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

/// The hand's silhouette, to fill beneath [`MANUAL`]'s strokes: up and over
/// each fingertip from the index finger, round the heel and the thumb.
pub const MANUAL_PALM: &[Shape] = &[
	Shape::Lines(&[(6.0, 14.0), (6.0, 6.0)]),
	fingertip(8.0, 6.0),
	Shape::Lines(&[(10.0, 6.0), (10.0, 4.0)]),
	fingertip(12.0, 4.0),
	Shape::Lines(&[(14.0, 4.0), (14.0, 6.0)]),
	fingertip(16.0, 6.0),
	Shape::Lines(&[(18.0, 6.0), (18.0, 9.0)]),
	MANUAL[7],
	MANUAL[8],
	MANUAL[9],
	MANUAL[10],
	MANUAL[11],
	MANUAL[12],
	MANUAL[13],
	MANUAL[14],
];

/// The points along a run of lines and arcs, each picking up where the last
/// left off, for filling as one closed shape.
pub fn outline(shapes: &[Shape]) -> Vec<(f32, f32)> {
	/// Enough steps that the stroke over the edge hides the corners.
	const STEP_DEGREES: f32 = 15.0;
	let mut points = Vec::new();
	for shape in shapes {
		match *shape {
			Shape::Lines(through) | Shape::Polygon(through) => points.extend_from_slice(through),
			Shape::Arc {
				x,
				y,
				radius,
				from,
				to,
			} => {
				let steps = ((to - from).abs() / STEP_DEGREES).ceil().max(1.0) as u16;
				for step in 0..=steps {
					let degrees = from + (to - from) * f32::from(step) / f32::from(steps);
					let (sin, cos) = degrees.to_radians().sin_cos();
					points.push((x + radius * cos, y + radius * sin));
				}
			}
			Shape::Circle { .. } | Shape::RoundedRect { .. } => {}
		}
	}
	points
}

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
	fn the_palm_runs_unbroken_and_comes_back_to_where_it_began() {
		for pair in MANUAL_PALM.windows(2) {
			let (_, end) = ends(pair[0]).unwrap();
			let (start, _) = ends(pair[1]).unwrap();
			assert!(
				(end.0 - start.0).abs() < 0.02 && (end.1 - start.1).abs() < 0.02,
				"{:?} ends at {end:?} but {:?} starts at {start:?}",
				pair[0],
				pair[1],
			);
		}
		let points = outline(MANUAL_PALM);
		let (first, last) = (points[0], points[points.len() - 1]);
		assert!((first.0 - last.0).hypot(first.1 - last.1) < 1.5);
	}

	#[test]
	fn the_logs_fill_the_same_square_as_the_multimedia_picture() {
		assert_eq!(LOGS[0], MULTIMEDIA[0]);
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
