//! The popover a time field opens: Day or Night, the hour and minute as large
//! numbers, and a round dial to pick either by pressing or dragging.
//!
//! The dial has twelve positions. A 24-hour clock shows the half of the day
//! that Day or Night picks, 00–11 or 12–23.

use super::controls::{Action, card_color, edge_color};
use crate::app::Message;
use crate::calendar::time_format::TimeFormat;
use chrono::{NaiveTime, Timelike};
use iced::widget::canvas::{self, Frame, LineCap, Path, Stroke};
use iced::widget::{Space, button, column, container, row, text};
use iced::{
	Alignment, Border, Color, Element, Fill, Font, Point, Rectangle, Renderer, Shadow, Theme,
	Vector, font::Weight, mouse, touch,
};

/// How wide the popover is, dial included.
pub const WIDTH: f32 = 228.0;
const DIAL: f32 = 184.0;

/// The popover for a field showing `time`, picking minutes rather than hours
/// when `minutes`. Each change is sent through `change` as `HH:MM`.
pub fn popover<'a>(
	time_format: TimeFormat,
	time: Option<NaiveTime>,
	minutes: bool,
	change: impl Fn(String) -> Message + Clone + 'a,
) -> Element<'a, Message> {
	let time = time.unwrap_or_else(|| NaiveTime::from_hms_opt(9, 0, 0).unwrap());
	let (hour, minute) = (time.hour(), time.minute());
	let at = {
		let change = change.clone();
		move |hour: u32, minute: u32| change(format!("{hour:02}:{minute:02}"))
	};
	let night = hour >= 12;
	let period = container(
		row![
			half(Half::Day, !night, at(hour % 12, minute)),
			half(Half::Night, night, at(hour % 12 + 12, minute)),
		]
		.spacing(4),
	)
	.padding(3)
	.width(Fill)
	.style(|theme: &Theme| container::Style {
		background: Some(soft(theme).into()),
		border: Border {
			radius: 999.0.into(),
			..Border::default()
		},
		..Default::default()
	});
	let shown_hour = if time_format.is_24_hour() {
		hour
	} else {
		(hour + 11) % 12 + 1
	};
	let step = |delta: i32| {
		let minute = (minute as i32 + delta).rem_euclid(60) as u32;
		button(canvas(Chevron { up: delta > 0 }).width(10).height(10))
			.padding([5, 7])
			.style(quiet)
			.on_press(at(hour, minute))
	};
	let steps = column![step(1), step(-1)].align_x(Alignment::Center);
	let readout = row![
		// Balances the minute arrows so the colon sits over the dial's center.
		Space::new().width(STEPS_WIDTH),
		number(
			format!("{shown_hour:02}"),
			!minutes,
			Message::Picker(Action::ClockMinutes(false)),
		),
		text(":").size(24).style(muted_text),
		number(
			format!("{minute:02}"),
			minutes,
			Message::Picker(Action::ClockMinutes(true)),
		),
		container(steps).width(STEPS_WIDTH),
	]
	.spacing(4)
	.align_y(Alignment::Center);
	let dial = iced::widget::canvas(Dial {
		hour,
		minute,
		minutes,
		twenty_four: time_format.is_24_hour(),
		change,
	})
	.width(DIAL)
	.height(DIAL);
	container(
		column![period, readout, dial]
			.spacing(10)
			.align_x(Alignment::Center),
	)
	.padding(12)
	.width(Fill)
	.style(super::controls::surface)
	.into()
}

const STEPS_WIDTH: f32 = 24.0;

#[derive(Clone, Copy, PartialEq)]
enum Half {
	Day,
	Night,
}

/// One side of the Day/Night switch. The chosen side is the raised thumb.
fn half<'a>(which: Half, chosen: bool, message: Message) -> Element<'a, Message> {
	let label = if which == Half::Day { "Day" } else { "Night" };
	button(
		container(
			row![
				canvas(SkyIcon(which, chosen)).width(14).height(14),
				text(label).size(13).font(Font {
					weight: Weight::Semibold,
					..Font::DEFAULT
				}),
			]
			.spacing(6)
			.align_y(Alignment::Center),
		)
		.center_x(Fill),
	)
	.padding([5, 0])
	.width(Fill)
	.style(move |theme: &Theme, status| {
		let palette = theme.extended_palette();
		let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
		button::Style {
			background: if chosen {
				Some(card_color(theme).color.into())
			} else if hovered {
				Some(palette.background.weaker.color.scale_alpha(0.6).into())
			} else {
				None
			},
			text_color: if chosen {
				card_color(theme).text
			} else {
				muted(theme)
			},
			border: Border {
				radius: 999.0.into(),
				color: if chosen {
					edge_color(theme)
				} else {
					Color::TRANSPARENT
				},
				width: 1.0,
			},
			shadow: if chosen {
				Shadow {
					color: Color::BLACK.scale_alpha(0.08),
					offset: Vector::new(0.0, 1.0),
					blur_radius: 3.0,
				}
			} else {
				Shadow::default()
			},
			..Default::default()
		}
	})
	.on_press_maybe((!chosen).then_some(message))
	.into()
}

/// The hour or minute in the readout, tinted while the dial is picking it.
fn number<'a>(value: String, on: bool, message: Message) -> Element<'a, Message> {
	button(
		text(value)
			.size(28)
			.font(Font {
				weight: Weight::Semibold,
				..Font::DEFAULT
			})
			.center()
			.width(Fill),
	)
	.padding([3, 0])
	.width(54)
	.style(move |theme: &Theme, status| {
		let palette = theme.extended_palette();
		let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
		button::Style {
			background: if on {
				Some(palette.primary.weak.color.into())
			} else if hovered {
				Some(soft(theme).into())
			} else {
				None
			},
			text_color: if on { accent(theme) } else { muted(theme) },
			border: Border {
				radius: 10.0.into(),
				..Border::default()
			},
			..Default::default()
		}
	})
	.on_press(message)
	.into()
}

/// A borderless button that only shades while the pointer is on it.
fn quiet(theme: &Theme, status: button::Status) -> button::Style {
	let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
	button::Style {
		background: hovered.then(|| soft(theme).into()),
		text_color: if hovered { accent(theme) } else { muted(theme) },
		border: Border {
			radius: 5.0.into(),
			..Border::default()
		},
		..Default::default()
	}
}

fn soft(theme: &Theme) -> Color {
	theme.extended_palette().background.weak.color
}

fn muted(theme: &Theme) -> Color {
	theme
		.extended_palette()
		.background
		.base
		.text
		.scale_alpha(0.62)
}

fn muted_text(theme: &Theme) -> text::Style {
	text::Style {
		color: Some(muted(theme)),
	}
}

/// The accent as text: the darker shade reads better on the tinted fill.
fn accent(theme: &Theme) -> Color {
	theme.extended_palette().primary.strong.color
}

fn canvas<P: canvas::Program<Message>>(program: P) -> iced::widget::Canvas<P, Message> {
	iced::widget::canvas(program)
}

/// An up or down chevron in the text color it sits on.
struct Chevron {
	up: bool,
}

impl canvas::Program<Message> for Chevron {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let (w, h) = (bounds.width, bounds.height);
		let (tip, base) = if self.up {
			(h * 0.3, h * 0.7)
		} else {
			(h * 0.7, h * 0.3)
		};
		let path = Path::new(|p| {
			p.move_to(Point::new(w * 0.15, base));
			p.line_to(Point::new(w * 0.5, tip));
			p.line_to(Point::new(w * 0.85, base));
		});
		frame.stroke(
			&path,
			Stroke::default()
				.with_color(muted(theme))
				.with_width(1.4)
				.with_line_cap(LineCap::Round),
		);
		vec![frame.into_geometry()]
	}
}

/// A sun for Day, a crescent moon for Night, on the raised thumb when chosen.
struct SkyIcon(Half, bool);

impl canvas::Program<Message> for SkyIcon {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let s = bounds.width.min(bounds.height) / 16.0;
		let center = Point::new(8.0 * s, 8.0 * s);
		let palette = theme.extended_palette();
		match self.0 {
			Half::Day => {
				// Warm, like the sun, in either theme.
				let color = Color::from_rgb8(0xe0, 0x9a, 0x2b);
				frame.fill(&Path::circle(center, 3.2 * s), color);
				let stroke = Stroke::default()
					.with_color(color)
					.with_width(1.4 * s)
					.with_line_cap(LineCap::Round);
				for i in 0..8 {
					let angle = i as f32 * std::f32::consts::FRAC_PI_4;
					let (sin, cos) = angle.sin_cos();
					frame.stroke(
						&Path::line(
							Point::new(center.x + 5.2 * s * cos, center.y + 5.2 * s * sin),
							Point::new(center.x + 7.0 * s * cos, center.y + 7.0 * s * sin),
						),
						stroke,
					);
				}
			}
			Half::Night => {
				let color = if palette.is_dark {
					Color::from_rgb8(0xc9, 0xc4, 0xf2)
				} else {
					Color::from_rgb8(0x4a, 0x48, 0x7a)
				};
				// A full moon with a disc of whatever is behind it taken out.
				let behind = if self.1 {
					card_color(theme).color
				} else {
					soft(theme)
				};
				frame.fill(&Path::circle(center, 6.0 * s), color);
				frame.fill(
					&Path::circle(Point::new(center.x + 3.4 * s, center.y - 2.6 * s), 5.2 * s),
					behind,
				);
			}
		}
		vec![frame.into_geometry()]
	}
}

/// The dial. Pressing or dragging on it picks the number nearest the
/// pointer; letting go of an hour moves on to the minutes.
struct Dial<F> {
	hour: u32,
	minute: u32,
	minutes: bool,
	twenty_four: bool,
	change: F,
}

// The dial is drawn on a 240-unit square and scaled to fit.
const CENTER: f32 = 120.0;
const R_FACE: f32 = 114.0;
const R_NUMBER: f32 = 84.0;
const R_HAND: f32 = 64.0;
const R_TICK_OUT: f32 = 110.0;
const R_TICK_IN: f32 = 102.0;

impl<F> Dial<F> {
	/// The hour or minute the dial position at `angle` degrees picks, as a
	/// new time.
	fn pick(&self, angle: f32) -> (u32, u32) {
		let index = (angle / 30.0).round() as u32 % 12;
		if self.minutes {
			(self.hour, index * 5)
		} else {
			// The dial keeps the half of the day Day or Night chose.
			(self.hour / 12 * 12 + index, self.minute)
		}
	}

	fn label(&self, index: u32) -> String {
		if self.minutes {
			format!("{:02}", index * 5)
		} else if self.twenty_four {
			format!("{:02}", self.hour / 12 * 12 + index)
		} else if index == 0 {
			"12".into()
		} else {
			index.to_string()
		}
	}
}

/// Degrees clockwise from twelve o'clock of `point` around the dial's center.
fn angle_of(point: Point, bounds: Rectangle) -> f32 {
	let k = bounds.width.min(bounds.height) / 240.0;
	let (x, y) = (point.x / k - CENTER, point.y / k - CENTER);
	x.atan2(-y).to_degrees().rem_euclid(360.0)
}

#[derive(Default)]
struct DialState {
	dragging: bool,
}

impl<F: Fn(String) -> Message> canvas::Program<Message> for Dial<F> {
	type State = DialState;

	fn update(
		&self,
		state: &mut DialState,
		event: &canvas::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		let pressed = matches!(
			event,
			canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
				| canvas::Event::Touch(touch::Event::FingerPressed { .. })
		);
		let moved = matches!(
			event,
			canvas::Event::Mouse(mouse::Event::CursorMoved { .. })
				| canvas::Event::Touch(touch::Event::FingerMoved { .. })
		);
		let released = matches!(
			event,
			canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
				| canvas::Event::Touch(
					touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. }
				)
		);
		if released && state.dragging {
			state.dragging = false;
			return Some(if self.minutes {
				canvas::Action::capture()
			} else {
				canvas::Action::publish(Message::Picker(Action::ClockMinutes(true))).and_capture()
			});
		}
		let point = match event {
			canvas::Event::Touch(
				touch::Event::FingerPressed { position, .. }
				| touch::Event::FingerMoved { position, .. },
			) => Some(*position - Vector::new(bounds.x, bounds.y)),
			_ => cursor.position_in(bounds),
		};
		if pressed {
			// A press elsewhere is not the dial's.
			point?;
			state.dragging = true;
		} else if !(moved && state.dragging) {
			return None;
		}
		let point = point.or_else(|| {
			cursor
				.position()
				.map(|p| p - Vector::new(bounds.x, bounds.y))
		})?;
		let (hour, minute) = self.pick(angle_of(point, bounds));
		if (hour, minute) == (self.hour, self.minute) {
			return Some(canvas::Action::capture());
		}
		Some(canvas::Action::publish((self.change)(format!("{hour:02}:{minute:02}"))).and_capture())
	}

	fn draw(
		&self,
		_state: &DialState,
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let k = bounds.width.min(bounds.height) / 240.0;
		let palette = theme.extended_palette();
		let at = |radius: f32, degrees: f32| {
			let (sin, cos) = degrees.to_radians().sin_cos();
			Point::new((CENTER + radius * sin) * k, (CENTER - radius * cos) * k)
		};
		let center = Point::new(CENTER * k, CENTER * k);
		frame.fill(&Path::circle(center, R_FACE * k), soft(theme));
		for tick in 0..60 {
			let major = tick % 5 == 0;
			let degrees = tick as f32 * 6.0;
			let inner = if major { R_TICK_IN } else { R_TICK_IN + 4.0 };
			frame.stroke(
				&Path::line(at(inner, degrees), at(R_TICK_OUT, degrees)),
				Stroke::default()
					.with_color(if major {
						muted(theme).scale_alpha(0.55)
					} else {
						edge_color(theme)
					})
					.with_width(if major { 1.5 } else { 1.2 } * k.max(0.8))
					.with_line_cap(LineCap::Round),
			);
		}
		let (degrees, chosen) = if self.minutes {
			(
				self.minute as f32 * 6.0,
				self.minute.is_multiple_of(5).then_some(self.minute / 5),
			)
		} else {
			((self.hour % 12) as f32 * 30.0, Some(self.hour % 12))
		};
		let accent_fill = palette.primary.base.color;
		if let Some(index) = chosen {
			let ring = Path::circle(at(R_NUMBER, index as f32 * 30.0), 15.0 * k);
			frame.fill(&ring, palette.primary.weak.color);
			frame.stroke(
				&ring,
				Stroke::default().with_color(accent_fill).with_width(1.0),
			);
		}
		for index in 0..12 {
			let on = chosen == Some(index);
			frame.fill_text(canvas::Text {
				content: self.label(index),
				position: at(R_NUMBER, index as f32 * 30.0),
				color: if on { accent(theme) } else { muted(theme) },
				size: iced::Pixels(13.5 * k.max(0.85)),
				font: Font {
					weight: if on { Weight::Bold } else { Weight::Medium },
					..Font::DEFAULT
				},
				align_x: iced::alignment::Horizontal::Center.into(),
				align_y: iced::alignment::Vertical::Center,
				..canvas::Text::default()
			});
		}
		let tip = at(R_HAND, degrees);
		frame.stroke(
			&Path::line(center, tip),
			Stroke::default()
				.with_color(accent_fill)
				.with_width(2.0 * k.max(0.8))
				.with_line_cap(LineCap::Round),
		);
		frame.fill(&Path::circle(tip, 5.5 * k), accent_fill);
		frame.fill(&Path::circle(center, 4.0 * k), accent_fill);
		vec![frame.into_geometry()]
	}

	fn mouse_interaction(
		&self,
		state: &DialState,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> mouse::Interaction {
		if state.dragging {
			mouse::Interaction::Grabbing
		} else if cursor.is_over(bounds) {
			mouse::Interaction::Pointer
		} else {
			mouse::Interaction::default()
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn dial(hour: u32, minutes: bool, twenty_four: bool) -> Dial<fn(String) -> Message> {
		Dial {
			hour,
			minute: 30,
			minutes,
			twenty_four,
			change: |_| Message::Ignored,
		}
	}

	#[test]
	fn the_dial_keeps_the_half_of_the_day() {
		// Three o'clock is three in the morning or fifteen in the afternoon.
		assert_eq!(dial(9, false, true).pick(90.0), (3, 30));
		assert_eq!(dial(21, false, true).pick(90.0), (15, 30));
		assert_eq!(dial(21, false, false).pick(0.0), (12, 30));
		assert_eq!(dial(9, false, false).pick(0.0), (0, 30));
	}

	#[test]
	fn minutes_snap_to_fives() {
		assert_eq!(dial(9, true, false).pick(100.0), (9, 15));
		assert_eq!(dial(9, true, false).pick(355.0), (9, 0));
	}

	#[test]
	fn a_24_hour_dial_labels_its_half_of_the_day() {
		assert_eq!(dial(9, false, true).label(0), "00");
		assert_eq!(dial(21, false, true).label(3), "15");
		assert_eq!(dial(21, false, false).label(0), "12");
		assert_eq!(dial(21, true, false).label(3), "15");
	}

	#[test]
	fn angles_run_clockwise_from_twelve() {
		let bounds = Rectangle::new(Point::ORIGIN, iced::Size::new(240.0, 240.0));
		assert_eq!(angle_of(Point::new(120.0, 0.0), bounds).round(), 0.0);
		assert_eq!(angle_of(Point::new(240.0, 120.0), bounds).round(), 90.0);
		assert_eq!(angle_of(Point::new(0.0, 120.0), bounds).round(), 270.0);
	}
}
