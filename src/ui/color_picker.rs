//! A saturation/brightness plane over a hue strip, for picking any color by
//! pointing at it rather than typing a hex code.

use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke, gradient};
use iced::{Color, Element, Fill, Point, Rectangle, Renderer, Size, Theme, mouse};

use crate::app::Message;

/// The height of the hue strip under the plane.
const HUE_HEIGHT: f32 = 14.0;
/// The space between the plane and the hue strip.
const GAP: f32 = 10.0;
/// The corner radius of the plane and the strip.
const RADIUS: f32 = 6.0;
/// The plane is drawn as columns this wide, each a gradient down to black.
const COLUMN_WIDTH: f32 = 2.0;
/// Where the picker starts when the item has no color of its own yet.
const START: Hsv = Hsv {
	h: 210.0,
	s: 0.6,
	v: 0.85,
};

/// A picker `height` tall that reports every color it passes through while
/// dragging with `changed`, and the one it is let go on with `picked`.
pub fn view<'a>(
	color: Option<Color>,
	height: f32,
	changed: impl Fn(Color) -> Message + 'a,
	picked: impl Fn(Color) -> Message + 'a,
) -> Element<'a, Message> {
	iced::widget::canvas(Picker {
		color,
		changed: Box::new(changed),
		picked: Box::new(picked),
	})
	.width(Fill)
	.height(height)
	.into()
}

/// A color as hue (degrees), saturation and value, each of the last two 0–1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsv {
	pub h: f32,
	pub s: f32,
	pub v: f32,
}

impl Hsv {
	pub fn from_color(color: Color) -> Self {
		let max = color.r.max(color.g).max(color.b);
		let min = color.r.min(color.g).min(color.b);
		let delta = max - min;
		let h = if delta <= f32::EPSILON {
			0.0
		} else if max == color.r {
			60.0 * ((color.g - color.b) / delta).rem_euclid(6.0)
		} else if max == color.g {
			60.0 * ((color.b - color.r) / delta + 2.0)
		} else {
			60.0 * ((color.r - color.g) / delta + 4.0)
		};
		Self {
			h,
			s: if max <= f32::EPSILON {
				0.0
			} else {
				delta / max
			},
			v: max,
		}
	}

	pub fn color(self) -> Color {
		let h = self.h.rem_euclid(360.0) / 60.0;
		let c = self.v * self.s;
		let x = c * (1.0 - (h % 2.0 - 1.0).abs());
		let (r, g, b) = match h as u32 {
			0 => (c, x, 0.0),
			1 => (x, c, 0.0),
			2 => (0.0, c, x),
			3 => (0.0, x, c),
			4 => (x, 0.0, c),
			_ => (c, 0.0, x),
		};
		let m = self.v - c;
		Color::from_rgb(r + m, g + m, b + m)
	}
}

/// Colors as the 8-bit values they are saved as, so a color read back from
/// its hex code still counts as the one that was picked.
fn same(a: Color, b: Color) -> bool {
	a.into_rgba8() == b.into_rgba8()
}

struct Picker<'a> {
	color: Option<Color>,
	changed: Box<dyn Fn(Color) -> Message + 'a>,
	picked: Box<dyn Fn(Color) -> Message + 'a>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
	Plane,
	Hue,
}

/// The part being dragged, and the last color chosen here. Grays and black
/// have no hue of their own, so the hue is kept here for as long as it still
/// describes the color the item has.
#[derive(Default)]
struct Drag {
	part: Option<Part>,
	hsv: Option<Hsv>,
}

struct Areas {
	plane: Rectangle,
	hue: Rectangle,
}

fn areas(size: Size) -> Areas {
	let plane_height = (size.height - GAP - HUE_HEIGHT).max(0.0);
	Areas {
		plane: Rectangle::new(Point::ORIGIN, Size::new(size.width, plane_height)),
		hue: Rectangle::new(
			Point::new(0.0, plane_height + GAP),
			Size::new(size.width, HUE_HEIGHT),
		),
	}
}

impl Picker<'_> {
	fn current(&self, drag: &Drag) -> Hsv {
		match (drag.hsv, self.color) {
			(Some(hsv), _) if drag.part.is_some() => hsv,
			(Some(hsv), Some(color)) if same(hsv.color(), color) => hsv,
			(_, Some(color)) => Hsv::from_color(color),
			(_, None) => START,
		}
	}

	/// The color under `point` when `part` is being dragged.
	fn at(&self, mut hsv: Hsv, part: Part, point: Point, size: Size) -> Hsv {
		let areas = areas(size);
		let along = |area: Rectangle| ((point.x - area.x) / area.width.max(1.0)).clamp(0.0, 1.0);
		match part {
			Part::Plane => {
				hsv.s = along(areas.plane);
				hsv.v =
					1.0 - ((point.y - areas.plane.y) / areas.plane.height.max(1.0)).clamp(0.0, 1.0);
			}
			Part::Hue => hsv.h = along(areas.hue) * 360.0,
		}
		hsv
	}
}

impl canvas::Program<Message> for Picker<'_> {
	type State = Drag;

	fn update(
		&self,
		drag: &mut Drag,
		event: &iced::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		let iced::Event::Mouse(event) = event else {
			return None;
		};
		match event {
			mouse::Event::ButtonPressed(mouse::Button::Left) => {
				let point = cursor.position_in(bounds)?;
				let areas = areas(bounds.size());
				let part = if point.y <= areas.plane.y + areas.plane.height {
					Part::Plane
				} else if point.y >= areas.hue.y - GAP / 2.0 {
					Part::Hue
				} else {
					return None;
				};
				let hsv = self.at(self.current(drag), part, point, bounds.size());
				drag.part = Some(part);
				drag.hsv = Some(hsv);
				Some(canvas::Action::publish((self.changed)(hsv.color())).and_capture())
			}
			mouse::Event::CursorMoved { .. } => {
				let part = drag.part?;
				let position = cursor.position()?;
				let point = Point::new(position.x - bounds.x, position.y - bounds.y);
				let hsv = self.at(self.current(drag), part, point, bounds.size());
				drag.hsv = Some(hsv);
				Some(canvas::Action::publish((self.changed)(hsv.color())).and_capture())
			}
			mouse::Event::ButtonReleased(mouse::Button::Left) => {
				drag.part?;
				let color = self.current(drag).color();
				drag.part = None;
				Some(canvas::Action::publish((self.picked)(color)).and_capture())
			}
			_ => None,
		}
	}

	fn draw(
		&self,
		drag: &Drag,
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let areas = areas(bounds.size());
		let hsv = self.current(drag);

		// Each column runs from full brightness at the top to black at the
		// bottom, with the stops worked out here so it matches the saved color
		// however the renderer blends between them.
		let plane = areas.plane;
		let columns = (plane.width / COLUMN_WIDTH).ceil().max(1.0) as usize;
		for index in 0..columns {
			let x = index as f32 * COLUMN_WIDTH;
			let s = ((x + COLUMN_WIDTH / 2.0) / plane.width).clamp(0.0, 1.0);
			let mut fill = gradient::Linear::new(
				Point::new(0.0, plane.y),
				Point::new(0.0, plane.y + plane.height),
			);
			for stop in 0..8 {
				let t = stop as f32 / 7.0;
				fill = fill.add_stop(
					t,
					Hsv {
						s,
						v: 1.0 - t,
						..hsv
					}
					.color(),
				);
			}
			frame.fill_rectangle(
				Point::new(x, plane.y),
				// Overlap the next column so no seam shows between them.
				Size::new((COLUMN_WIDTH + 0.5).min(plane.width - x), plane.height),
				fill,
			);
		}

		let hue = areas.hue;
		let columns = (hue.width / COLUMN_WIDTH).ceil().max(1.0) as usize;
		for index in 0..columns {
			let x = index as f32 * COLUMN_WIDTH;
			let h = (x + COLUMN_WIDTH / 2.0) / hue.width * 360.0;
			frame.fill_rectangle(
				Point::new(x, hue.y),
				Size::new((COLUMN_WIDTH + 0.5).min(hue.width - x), hue.height),
				Hsv { h, s: 1.0, v: 1.0 }.color(),
			);
		}

		let card = crate::ui::controls::card_color(theme).color;
		let edge = crate::ui::controls::edge_color(theme);
		for area in [plane, hue] {
			round_corners(&mut frame, area, RADIUS, card);
			frame.stroke(
				&Path::rounded_rectangle(area.position(), area.size(), RADIUS.into()),
				Stroke::default().with_width(1.0).with_color(edge),
			);
		}

		// A ring on the plane where the color sits, filled with it.
		let center = Point::new(
			plane.x + hsv.s * plane.width,
			plane.y + (1.0 - hsv.v) * plane.height,
		);
		frame.fill(&Path::circle(center, 6.0), hsv.color());
		frame.stroke(
			&Path::circle(center, 7.0),
			Stroke::default()
				.with_width(1.0)
				.with_color(Color::BLACK.scale_alpha(0.45)),
		);
		frame.stroke(
			&Path::circle(center, 6.0),
			Stroke::default().with_width(2.0).with_color(Color::WHITE),
		);

		// A handle on the hue strip, a little taller than the strip.
		let x = (hue.x + hsv.h / 360.0 * hue.width).clamp(hue.x + 3.0, hue.x + hue.width - 3.0);
		let handle = Path::rounded_rectangle(
			Point::new(x - 3.0, hue.y - 2.0),
			Size::new(6.0, hue.height + 4.0),
			3.0.into(),
		);
		frame.fill(
			&handle,
			Hsv {
				s: 1.0,
				v: 1.0,
				..hsv
			}
			.color(),
		);
		frame.stroke(
			&handle,
			Stroke::default().with_width(2.0).with_color(Color::WHITE),
		);
		frame.stroke(
			&Path::rounded_rectangle(
				Point::new(x - 4.0, hue.y - 3.0),
				Size::new(8.0, hue.height + 6.0),
				4.0.into(),
			),
			Stroke::default()
				.with_width(1.0)
				.with_color(Color::BLACK.scale_alpha(0.45)),
		);

		vec![frame.into_geometry()]
	}

	fn mouse_interaction(
		&self,
		drag: &Drag,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> mouse::Interaction {
		if drag.part.is_some() {
			return mouse::Interaction::Grabbing;
		}
		let Some(point) = cursor.position_in(bounds) else {
			return mouse::Interaction::default();
		};
		let areas = areas(bounds.size());
		if point.y <= areas.plane.y + areas.plane.height {
			mouse::Interaction::Crosshair
		} else if point.y >= areas.hue.y - GAP / 2.0 {
			mouse::Interaction::Pointer
		} else {
			mouse::Interaction::default()
		}
	}
}

/// Paints the outside of each rounded corner of `area` in the card's color,
/// since a canvas cannot clip what it draws to a rounded shape.
fn round_corners(frame: &mut Frame, area: Rectangle, radius: f32, card: Color) {
	let radius = radius.min(area.width / 2.0).min(area.height / 2.0);
	let (left, top) = (area.x, area.y);
	let (right, bottom) = (area.x + area.width, area.y + area.height);
	// Each corner, with the points a radius away from it along its two edges.
	let corners = [
		(
			Point::new(left, top),
			Point::new(left + radius, top),
			Point::new(left, top + radius),
		),
		(
			Point::new(right, top),
			Point::new(right, top + radius),
			Point::new(right - radius, top),
		),
		(
			Point::new(right, bottom),
			Point::new(right - radius, bottom),
			Point::new(right, bottom - radius),
		),
		(
			Point::new(left, bottom),
			Point::new(left, bottom - radius),
			Point::new(left + radius, bottom),
		),
	];
	for (corner, from, to) in corners {
		let mask = Path::new(|path| {
			path.move_to(corner);
			path.line_to(from);
			path.arc_to(corner, to, radius);
			path.close();
		});
		frame.fill(&mask, card);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn colors_survive_the_round_trip_through_hsv() {
		for hex in [
			"#336699", "#DC2127", "#FBD75B", "#000000", "#FFFFFF", "#7AE7BF",
		] {
			let color = crate::hex::parse(hex).unwrap();
			assert!(same(Hsv::from_color(color).color(), color), "{hex}");
		}
	}

	#[test]
	fn the_plane_corners_are_white_and_black() {
		let size = Size::new(200.0, 124.0);
		let picker = Picker {
			color: None,
			changed: Box::new(|_| unreachable!()),
			picked: Box::new(|_| unreachable!()),
		};
		let top_left = picker.at(START, Part::Plane, Point::ORIGIN, size);
		assert!(same(top_left.color(), Color::WHITE));
		let bottom = picker.at(START, Part::Plane, Point::new(150.0, 100.0), size);
		assert!(same(bottom.color(), Color::BLACK));
	}
}
