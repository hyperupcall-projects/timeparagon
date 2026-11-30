//! The brass settings gear, on a 24-unit square, shared by both apps.

use iced_core::Color;

pub const HUB_RADIUS: f32 = 3.2;
pub const STROKE_WIDTH: f32 = 1.5;

/// The eight teeth, clockwise around the center at (12, 12).
pub fn outline() -> [(f32, f32); 32] {
	std::array::from_fn(|i| {
		let angle = (i as f32 - 0.5) * std::f32::consts::TAU / 32.0;
		let radius = if i % 4 < 2 { 10.0 } else { 8.0 };
		(12.0 + radius * angle.cos(), 12.0 + radius * angle.sin())
	})
}

/// The top and bottom of the brass gradient, from y=2 to y=22.
pub fn colors(dark: bool) -> [Color; 2] {
	let rgb = if dark {
		[0xFFDD8C, 0xE89A32]
	} else {
		[0xFFD77A, 0xE08A1E]
	};
	rgb.map(|rgb| Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
}
