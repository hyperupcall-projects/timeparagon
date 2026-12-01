//! The small icons along the bottom of a block that say what else it holds:
//! a page for connected notes, then a pin for a location. Their shapes and
//! spacing are shared with the dock and the phone, in
//! [`timeparagon_core::marks`].

use super::*;
use iced::widget::canvas::{LineCap, LineJoin};
use timeparagon_core::marks::{self as look, Step};
pub(super) use timeparagon_core::marks::{Mark, marks};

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
		look::SIZE_COMPACT
	} else {
		look::SIZE
	};
	let y = bounds.y + bounds.height - look::BOTTOM - size;
	if y < text_bottom + look::CLEARANCE || y < bounds.y {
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
		x += size + look::GAP;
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

/// One icon, its grid scaled to `rect`.
fn draw_mark(frame: &mut Frame, mark: Mark, rect: Rectangle, color: Color) {
	let s = rect.width.min(rect.height) / look::GRID;
	let p = |[x, y]: [f32; 2]| Point::new(rect.x + x * s, rect.y + y * s);
	let path = Path::new(|b| {
		for step in look::steps(mark.path()) {
			match step {
				Step::Move(x, y) => b.move_to(p([x, y])),
				Step::Line(x, y) => b.line_to(p([x, y])),
				Step::Quad(control, to) => b.quadratic_curve_to(p(control), p(to)),
				Step::Cubic(a, c, to) => b.bezier_curve_to(p(a), p(c), p(to)),
				Step::Close => b.close(),
			}
		}
	});
	frame.stroke(
		&path,
		Stroke::default()
			.with_color(color)
			.with_width((look::STROKE * s).max(1.0))
			.with_line_cap(LineCap::Round)
			.with_line_join(LineJoin::Round),
	);
}
