//! The Life icon's green leaf clusters, shared by the desktop and phone.

use iced_core::Color;

/// The crown and the clusters at the ends of the branches, back to front.
/// Each entry has a center, radius and index into the leaf palette.
pub const LEAVES: [(f32, f32, f32, usize); 8] = [
	(11.6, 5.6, 3.3, 0),
	(14.8, 4.4, 3.2, 0),
	(16.0, 7.6, 3.0, 0),
	(13.0, 8.2, 3.0, 0),
	(7.4, 8.4, 2.8, 1),
	(7.2, 12.0, 2.7, 0),
	(11.0, 12.6, 3.3, 2),
	(16.6, 12.8, 3.0, 1),
];

pub fn colors(dark: bool) -> [Color; 3] {
	let rgb = if dark {
		[0xA6DA6C, 0x6CC47A, 0x3BA05E]
	} else {
		[0x7CC242, 0x3FA04F, 0x1D763A]
	};
	rgb.map(|rgb| Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
}
