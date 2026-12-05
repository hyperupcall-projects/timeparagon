//! The navbar's calendar icon, which stands in for Schedule and Plan when the
//! bar is too narrow: a colored header with two binder rings over a grid of
//! day tiles, all filled with no outline, on a 24-unit square.

use iced_core::Color;

/// Space kept clear on every side of the square, as for the other navbar and
/// footer pictures.
pub const MARGIN: f32 = 2.0;

/// The header band, in (x, y, width, height).
pub const HEADER: [f32; 4] = [2.0, 3.5, 20.0, 5.5];
pub const HEADER_RADIUS: f32 = 1.8;

/// The binder rings, drawn in the icon's ink over the top of the header.
pub const RINGS: [[f32; 4]; 2] = [[6.0, 2.0, 2.0, 4.0], [16.0, 2.0, 2.0, 4.0]];
pub const RING_RADIUS: f32 = 1.0;

/// The day tiles, in (x, y, width, height), with the accent each takes, or
/// `None` for a plain day drawn in faint ink.
pub const DAYS: [([f32; 4], Option<Accent>); 6] = [
	([2.0, 10.5, 5.5, 5.0], None),
	([9.25, 10.5, 5.5, 5.0], Some(Accent::Today)),
	([16.5, 10.5, 5.5, 5.0], None),
	([2.0, 17.0, 5.5, 5.0], Some(Accent::Event)),
	([9.25, 17.0, 5.5, 5.0], None),
	([16.5, 17.0, 5.5, 5.0], None),
];
pub const DAY_RADIUS: f32 = 1.2;

/// How strongly the plain days show the icon's ink.
pub const PLAIN_DAY_ALPHA: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
	Today,
	Event,
}

/// The header (red), today (blue) and an event (green), deep on light themes
/// and bright on dark themes to match the rest of the navigation icons.
pub fn colors(dark: bool) -> [Color; 3] {
	let rgb = if dark {
		[0xFC8181, 0x63B3ED, 0x68D391]
	} else {
		[0xC53030, 0x2B6CB0, 0x2F855A]
	};
	rgb.map(|rgb| Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
}

impl Accent {
	pub fn color(self, dark: bool) -> Color {
		let [_, today, event] = colors(dark);
		match self {
			Self::Today => today,
			Self::Event => event,
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn inside_margin([x, y, width, height]: [f32; 4]) -> bool {
		x >= MARGIN && y >= MARGIN && x + width <= 24.0 - MARGIN && y + height <= 24.0 - MARGIN
	}

	#[test]
	fn every_part_keeps_the_margin_and_the_drawing_fills_up_to_it() {
		let parts = [HEADER]
			.into_iter()
			.chain(RINGS)
			.chain(DAYS.map(|(day, _)| day));
		for part in parts.clone() {
			assert!(inside_margin(part), "{part:?}");
		}
		let left = parts.clone().map(|[x, ..]| x).fold(f32::MAX, f32::min);
		let top = parts.clone().map(|[_, y, ..]| y).fold(f32::MAX, f32::min);
		let right = parts.clone().map(|[x, _, w, _]| x + w).fold(0.0, f32::max);
		let bottom = parts.map(|[_, y, _, h]| y + h).fold(0.0, f32::max);
		assert_eq!(
			(left, top, right, bottom),
			(MARGIN, MARGIN, 24.0 - MARGIN, 24.0 - MARGIN)
		);
	}

	#[test]
	fn days_sit_below_the_header_without_touching_each_other() {
		let header_bottom = HEADER[1] + HEADER[3];
		for (index, ([x, y, width, height], _)) in DAYS.into_iter().enumerate() {
			assert!(y > header_bottom);
			for ([other_x, other_y, ..], _) in DAYS.into_iter().skip(index + 1) {
				let apart = other_x >= x + width + 1.0 || other_y >= y + height + 1.0;
				assert!(apart, "day {index} crowds a neighbour");
			}
		}
	}
}
