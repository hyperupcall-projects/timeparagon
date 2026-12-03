//! The Settings icon's two sliders, on a 24-unit square, shared by both apps.

use iced_core::Color;

pub const TRACK_START: f32 = 3.0;
pub const TRACK_END: f32 = 21.0;
pub const KNOB_RADIUS: f32 = 3.1;
pub const STROKE_WIDTH: f32 = 2.2;

/// How far past the knob's centerline each track segment stops so its round
/// cap stays inside the ring without leaving a notch at the outer edge.
const TRACK_TRIM: f32 = KNOB_RADIUS + 0.5;

/// One horizontal slider row: its vertical centerline and knob position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slider {
	pub y: f32,
	pub knob_x: f32,
}

impl Slider {
	/// The active segment to the left of the knob.
	pub const fn active_track(self) -> (f32, f32) {
		(TRACK_START, self.knob_x - TRACK_TRIM)
	}

	/// The remaining segment to the right of the knob.
	pub const fn rest_track(self) -> (f32, f32) {
		(self.knob_x + TRACK_TRIM, TRACK_END)
	}
}

/// Top knob right, bottom knob left.
pub const SLIDERS: [Slider; 2] = [
	Slider {
		y: 7.0,
		knob_x: 15.2,
	},
	Slider {
		y: 17.0,
		knob_x: 8.8,
	},
];

/// Accent colors for the top (blue) and bottom (orange) sliders, deep on light
/// themes and bright on dark themes to match the rest of the navigation icons.
pub fn colors(dark: bool) -> [Color; 2] {
	let rgb = if dark {
		[0x63B3ED, 0xF6993F]
	} else {
		[0x2B6CB0, 0xE67617]
	};
	rgb.map(|rgb| Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn sliders_fit_inside_the_square_and_tracks_meet_each_ring_cleanly() {
		let half = STROKE_WIDTH / 2.0;
		assert!(TRACK_START - half >= 0.0);
		assert!(TRACK_END + half <= 24.0);
		for slider in SLIDERS {
			assert!(slider.y - KNOB_RADIUS - half >= 0.0);
			assert!(slider.y + KNOB_RADIUS + half <= 24.0);
			let (active_from, active_to) = slider.active_track();
			let (rest_from, rest_to) = slider.rest_track();
			assert!(active_from < active_to);
			assert!(rest_from < rest_to);
			// Each track's round cap stays outside the ring's inner edge.
			assert!(active_to + half < slider.knob_x - (KNOB_RADIUS - half));
			assert!(rest_from - half > slider.knob_x + (KNOB_RADIUS - half));
		}
		assert!(SLIDERS[0].knob_x > SLIDERS[1].knob_x);
	}
}
