//! The small icons along the bottom of a block that say what else it holds:
//! a page for connected notes, then a pin for a location.

use super::*;
use iced::widget::canvas::{LineCap, LineJoin};

/// The side of one icon, in pixels.
const MARK_SIZE: f32 = 12.0;
/// The side of one icon on a compact grid.
const MARK_SIZE_COMPACT: f32 = 11.0;
/// The space between two icons side by side.
const MARK_GAP: f32 = 3.0;
/// The space between the icons and the bottom of the block.
const MARK_BOTTOM: f32 = 4.0;
/// The least space kept between the block's text and the icons below it.
const MARK_CLEARANCE: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mark {
	/// Notes are connected to it.
	Note,
	/// It has a location.
	Location,
}

/// The icons a block shows, left to right.
pub(super) fn marks(note: bool, location: bool) -> impl Iterator<Item = Mark> {
	[(note, Mark::Note), (location, Mark::Location)]
		.into_iter()
		.filter_map(|(shown, mark)| shown.then_some(mark))
}

/// Where each icon goes in the bottom-left corner of `bounds`, below text
/// that reaches down to `text_bottom`. The icons are the least important part
/// of a block, so those without room are left out rather than crowding the
/// title or time, or reaching past the block's edge.
pub(super) fn mark_slots(
	bounds: Rectangle,
	text_bottom: f32,
	compact: bool,
	marks: impl Iterator<Item = Mark>,
) -> Vec<(Mark, Rectangle)> {
	let size = if compact {
		MARK_SIZE_COMPACT
	} else {
		MARK_SIZE
	};
	let y = bounds.y + bounds.height - MARK_BOTTOM - size;
	if y < text_bottom + MARK_CLEARANCE || y < bounds.y {
		return Vec::new();
	}
	let right = bounds.x + bounds.width - BLOCK_PADDING_RIGHT;
	let mut x = bounds.x + BLOCK_PADDING;
	let mut slots = Vec::new();
	for mark in marks {
		if x + size > right {
			break;
		}
		slots.push((
			mark,
			Rectangle::new(Point::new(x, y), Size::new(size, size)),
		));
		x += size + MARK_GAP;
	}
	slots
}

/// Draws the icons for `note` and `location` in the bottom-left corner of
/// `bounds`, where there is room for them below the text.
pub(super) fn draw_marks(
	frame: &mut Frame,
	bounds: Rectangle,
	text_bottom: f32,
	compact: bool,
	(note, location): (bool, bool),
	ink: Color,
) {
	for (mark, rect) in mark_slots(bounds, text_bottom, compact, marks(note, location)) {
		draw_mark(frame, mark, rect, ink.scale_alpha(0.85));
	}
}

/// One icon, drawn on a 24-unit grid scaled to `rect`.
fn draw_mark(frame: &mut Frame, mark: Mark, rect: Rectangle, color: Color) {
	let s = rect.width.min(rect.height) / 24.0;
	let p = |x: f32, y: f32| Point::new(rect.x + x * s, rect.y + y * s);
	let stroke = Stroke::default()
		.with_color(color)
		.with_width((2.0 * s).max(1.0))
		.with_line_cap(LineCap::Round)
		.with_line_join(LineJoin::Round);
	match mark {
		Mark::Note => {
			// A page with its top-right corner folded over, and two lines
			// of writing.
			let page = Path::new(|b| {
				b.move_to(p(14.5, 2.5));
				b.line_to(p(6.5, 2.5));
				b.quadratic_curve_to(p(4.5, 2.5), p(4.5, 4.5));
				b.line_to(p(4.5, 19.5));
				b.quadratic_curve_to(p(4.5, 21.5), p(6.5, 21.5));
				b.line_to(p(17.5, 21.5));
				b.quadratic_curve_to(p(19.5, 21.5), p(19.5, 19.5));
				b.line_to(p(19.5, 7.5));
				b.close();
				b.move_to(p(14.5, 2.5));
				b.line_to(p(14.5, 7.5));
				b.line_to(p(19.5, 7.5));
			});
			frame.stroke(&page, stroke);
			for (from, to) in [((8.5, 12.5), (15.5, 12.5)), ((8.5, 16.5), (13.0, 16.5))] {
				frame.stroke(&Path::line(p(from.0, from.1), p(to.0, to.1)), stroke);
			}
		}
		Mark::Location => {
			// A map pin: a round head narrowing to a point, with a hole.
			// The head's top half is two quarter circles of radius 7.5.
			const K: f32 = 7.5 * 0.552_284_8;
			let pin = Path::new(|b| {
				b.move_to(p(12.0, 21.5));
				b.bezier_curve_to(p(8.0, 17.5), p(4.5, 13.5), p(4.5, 9.5));
				b.bezier_curve_to(p(4.5, 9.5 - K), p(12.0 - K, 2.0), p(12.0, 2.0));
				b.bezier_curve_to(p(12.0 + K, 2.0), p(19.5, 9.5 - K), p(19.5, 9.5));
				b.bezier_curve_to(p(19.5, 13.5), p(16.0, 17.5), p(12.0, 21.5));
				b.close();
			});
			frame.stroke(&pin, stroke);
			frame.stroke(&Path::circle(p(12.0, 9.5), 2.5 * s), stroke);
		}
	}
}
