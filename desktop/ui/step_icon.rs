//! The back, today and forward icons for stepping through the calendar,
//! drawn independently of the installed fonts so they look the same at every
//! size: rounded chevrons either side of a ring with a dot at its centre,
//! "you are here".

use iced::widget::canvas::{self, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::{Element, Point, Rectangle, Renderer, Theme, mouse};

use crate::app::Message;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
	Back,
	Today,
	Forward,
}

impl Step {
	/// What the button does, for tooltips and tests.
	pub fn label(self) -> &'static str {
		match self {
			Self::Back => "Back",
			Self::Today => "Today",
			Self::Forward => "Forward",
		}
	}

	/// The widget id of the button, so tests can find a button with no text.
	pub fn id(self) -> &'static str {
		match self {
			Self::Back => "calendar-step-back",
			Self::Today => "calendar-step-today",
			Self::Forward => "calendar-step-forward",
		}
	}
}

pub fn view<'a>(step: Step, size: f32) -> Element<'a, Message> {
	iced::widget::canvas(StepIcon(step))
		.width(size)
		.height(size)
		.into()
}

struct StepIcon(Step);

impl canvas::Program<Message> for StepIcon {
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
		let scale = bounds.width.min(bounds.height) / 24.0;
		let point = |x: f32, y: f32| Point::new(x * scale, y * scale);
		let color = theme.extended_palette().background.base.text;
		let stroke = Stroke {
			style: canvas::Style::Solid(color),
			width: 2.4 * scale,
			line_cap: LineCap::Round,
			line_join: LineJoin::Round,
			..Default::default()
		};
		match self.0 {
			Step::Back | Step::Forward => {
				let (tip, tail) = if self.0 == Step::Back {
					(8.0, 15.0)
				} else {
					(16.0, 9.0)
				};
				let chevron = Path::new(|path| {
					path.move_to(point(tail, 5.0));
					path.line_to(point(tip, 12.0));
					path.line_to(point(tail, 19.0));
				});
				frame.stroke(&chevron, stroke);
			}
			Step::Today => {
				let centre = point(12.0, 12.0);
				frame.stroke(
					&Path::circle(centre, 7.5 * scale),
					Stroke {
						width: 2.0 * scale,
						..stroke
					},
				);
				frame.fill(&Path::circle(centre, 3.0 * scale), color);
			}
		}
		vec![frame.into_geometry()]
	}
}
