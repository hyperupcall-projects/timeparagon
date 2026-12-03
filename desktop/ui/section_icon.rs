//! The line icons beside the headings of an item editor's sections, drawn
//! independently of the installed fonts in the heading's own color.

use iced::widget::canvas::{self, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::{Element, Point, Rectangle, Renderer, Size, Theme, mouse};

use crate::app::Message;

/// A section of the editor for a calendar item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
	/// When it happens: a calendar page.
	Occurrence,
	/// Its calendar, description and location: a details sheet with lines.
	Details,
	/// Projects, labels and the like: a folder.
	Organization,
	/// Who joins and how: two people.
	Meeting,
}

impl Section {
	pub(crate) fn title(self) -> &'static str {
		match self {
			Self::Occurrence => "Occurrence",
			Self::Details => "Details",
			Self::Organization => "Organization",
			Self::Meeting => "Meeting",
		}
	}
}

/// Reusable line icons for editor controls, drawn on a 24-unit grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ActionIcon {
	Trash,
	ChevronUp,
	OpenExternal,
}

pub(crate) fn action<'a>(
	icon: ActionIcon,
	size: f32,
	color: fn(&Theme) -> iced::Color,
) -> Element<'a, Message> {
	iced::widget::canvas(ActionIconCanvas { icon, color })
		.width(size)
		.height(size)
		.into()
}

struct ActionIconCanvas {
	icon: ActionIcon,
	color: fn(&Theme) -> iced::Color,
}

impl canvas::Program<Message> for ActionIconCanvas {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let s = bounds.width.min(bounds.height) / 24.0;
		let p = |x: f32, y: f32| Point::new(x * s, y * s);
		let color = (self.color)(theme);
		let stroke = Stroke::default()
			.with_color(color)
			.with_width((2.0 * s).max(1.3))
			.with_line_cap(LineCap::Round)
			.with_line_join(LineJoin::Round);
		match self.icon {
			ActionIcon::Trash => {
				// Top lid bar and handle.
				frame.stroke(&Path::line(p(4.0, 6.5), p(20.0, 6.5)), stroke);
				let handle = Path::new(|b| {
					b.move_to(p(9.0, 6.5));
					b.line_to(p(9.0, 4.5));
					b.quadratic_curve_to(p(9.0, 3.5), p(10.0, 3.5));
					b.line_to(p(14.0, 3.5));
					b.quadratic_curve_to(p(15.0, 3.5), p(15.0, 4.5));
					b.line_to(p(15.0, 6.5));
				});
				frame.stroke(&handle, stroke);
				// Bin body.
				let bin = Path::new(|b| {
					b.move_to(p(6.0, 6.5));
					b.line_to(p(7.0, 19.0));
					b.quadratic_curve_to(p(7.2, 20.5), p(8.7, 20.5));
					b.line_to(p(15.3, 20.5));
					b.quadratic_curve_to(p(16.8, 20.5), p(17.0, 19.0));
					b.line_to(p(18.0, 6.5));
				});
				frame.stroke(&bin, stroke);
				// Vertical slats.
				frame.stroke(&Path::line(p(10.0, 10.5), p(10.0, 16.5)), stroke);
				frame.stroke(&Path::line(p(14.0, 10.5), p(14.0, 16.5)), stroke);
			}
			ActionIcon::ChevronUp => {
				let bold = Stroke {
					width: (2.6 * s).max(1.8),
					..stroke
				};
				let chevron = Path::new(|b| {
					b.move_to(p(4.5, 15.5));
					b.line_to(p(12.0, 8.0));
					b.line_to(p(19.5, 15.5));
				});
				frame.stroke(&chevron, bold);
			}
			ActionIcon::OpenExternal => {
				let box_path = Path::new(|b| {
					b.move_to(p(18.0, 13.0));
					b.line_to(p(18.0, 18.0));
					b.quadratic_curve_to(p(18.0, 19.5), p(16.5, 19.5));
					b.line_to(p(6.0, 19.5));
					b.quadratic_curve_to(p(4.5, 19.5), p(4.5, 18.0));
					b.line_to(p(4.5, 7.5));
					b.quadratic_curve_to(p(4.5, 6.0), p(6.0, 6.0));
					b.line_to(p(11.0, 6.0));
				});
				frame.stroke(&box_path, stroke);
				let arrow = Path::new(|b| {
					b.move_to(p(14.5, 4.5));
					b.line_to(p(19.5, 4.5));
					b.line_to(p(19.5, 9.5));
				});
				frame.stroke(&arrow, stroke);
				frame.stroke(&Path::line(p(10.5, 13.5), p(19.5, 4.5)), stroke);
			}
		}
		vec![frame.into_geometry()]
	}
}

/// The section's icon, `size` square, in the color `color` picks from the
/// theme so that it matches the heading beside it.
pub(crate) fn view<'a>(
	section: Section,
	size: f32,
	color: fn(&Theme) -> iced::Color,
) -> Element<'a, Message> {
	iced::widget::canvas(SectionIcon { section, color })
		.width(size)
		.height(size)
		.into()
}

struct SectionIcon {
	section: Section,
	color: fn(&Theme) -> iced::Color,
}

impl canvas::Program<Message> for SectionIcon {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		// Drawn on a 24-unit grid.
		let s = bounds.width.min(bounds.height) / 24.0;
		let p = |x: f32, y: f32| Point::new(x * s, y * s);
		let color = (self.color)(theme);
		let stroke = Stroke::default()
			.with_color(color)
			.with_width((2.0 * s).max(1.2))
			.with_line_cap(LineCap::Round)
			.with_line_join(LineJoin::Round);
		match self.section {
			Section::Occurrence => {
				frame.stroke(
					&Path::rounded_rectangle(
						p(3.0, 4.0),
						Size::new(18.0 * s, 17.0 * s),
						(2.5 * s).into(),
					),
					stroke,
				);
				for (from, to) in [
					((8.0, 2.0), (8.0, 6.0)),
					((16.0, 2.0), (16.0, 6.0)),
					((3.0, 10.0), (21.0, 10.0)),
				] {
					frame.stroke(&Path::line(p(from.0, from.1), p(to.0, to.1)), stroke);
				}
			}
			Section::Details => {
				frame.stroke(
					&Path::rounded_rectangle(
						p(4.0, 3.0),
						Size::new(16.0 * s, 18.0 * s),
						(2.5 * s).into(),
					),
					stroke,
				);
				for (from, to) in [
					((8.0, 8.5), (16.0, 8.5)),
					((8.0, 12.5), (16.0, 12.5)),
					((8.0, 16.5), (13.0, 16.5)),
				] {
					frame.stroke(&Path::line(p(from.0, from.1), p(to.0, to.1)), stroke);
				}
			}
			Section::Organization => {
				// A folder whose tab slopes down into its top edge.
				let folder = Path::new(|b| {
					b.move_to(p(4.5, 4.0));
					b.line_to(p(8.6, 4.0));
					b.line_to(p(10.6, 6.5));
					b.line_to(p(19.5, 6.5));
					b.quadratic_curve_to(p(21.5, 6.5), p(21.5, 8.5));
					b.line_to(p(21.5, 18.0));
					b.quadratic_curve_to(p(21.5, 20.0), p(19.5, 20.0));
					b.line_to(p(4.5, 20.0));
					b.quadratic_curve_to(p(2.5, 20.0), p(2.5, 18.0));
					b.line_to(p(2.5, 6.0));
					b.quadratic_curve_to(p(2.5, 4.0), p(4.5, 4.0));
					b.close();
				});
				frame.stroke(&folder, stroke);
			}
			Section::Meeting => {
				// One person in front, and the edge of another behind them.
				frame.stroke(&Path::circle(p(9.0, 7.5), 3.5 * s), stroke);
				let front = Path::new(|b| {
					b.move_to(p(2.5, 20.0));
					b.line_to(p(2.5, 19.0));
					b.quadratic_curve_to(p(2.5, 15.0), p(6.5, 15.0));
					b.line_to(p(11.5, 15.0));
					b.quadratic_curve_to(p(15.5, 15.0), p(15.5, 19.0));
					b.line_to(p(15.5, 20.0));
				});
				frame.stroke(&front, stroke);
				let behind = Path::new(|b| {
					b.move_to(p(15.5, 4.2));
					b.quadratic_curve_to(p(18.2, 4.9), p(18.2, 7.5));
					b.quadratic_curve_to(p(18.2, 10.1), p(15.5, 10.8));
					b.move_to(p(18.5, 15.2));
					b.quadratic_curve_to(p(21.5, 16.0), p(21.5, 19.0));
					b.line_to(p(21.5, 20.0));
				});
				frame.stroke(&behind, stroke);
			}
		}
		vec![frame.into_geometry()]
	}
}
