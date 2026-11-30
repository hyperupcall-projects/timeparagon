//! When something starts and ends, on a rail from a filled dot to a hollow
//! one, with its length between them.
//!
//! With room, each end is one line: label, day, then time. In a narrow pane
//! the day and time go under the label, and the time under the day when even
//! they do not fit side by side.

use super::layout::Metrics;
use crate::app::Message;
use crate::calendar::span;
use iced::widget::{Space, button, column, container, row, text};
use iced::{Alignment, Element, Fill, Font, Length, Theme, font::Weight};

/// One end of the span.
pub struct Endpoint<'a> {
	pub label: &'static str,
	/// The day it falls on, from [`super::controls::date_chip`], or already
	/// rendered text when the day is not chosen here.
	pub date: Option<Element<'a, Message>>,
	/// Its clock time, from [`super::controls::clock`].
	pub time: Option<Element<'a, Message>>,
}

/// The pane width from which each end fits on one line.
fn fits_inline(metrics: &Metrics) -> bool {
	metrics.size.width >= 320.0
}

const RAIL: f32 = 12.0;
const DOT: f32 = 9.0;
/// The vertical room around each line, kept inside the rows so the rail
/// runs unbroken between them.
const GAP: f32 = 4.0;

/// `start` and, when the span has one, its `length` stepper and `end`.
/// `all_day`, from [`all_day`], sits above them, in line with the fields.
pub fn view<'a>(
	start: Endpoint<'a>,
	length: Option<Element<'a, Message>>,
	end: Option<Endpoint<'a>>,
	all_day: Option<Element<'a, Message>>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let inline = fits_inline(metrics);
	let has_end = end.is_some();
	// Labels share a column so the days line up.
	let label_width = [Some(start.label), end.as_ref().map(|end| end.label)]
		.into_iter()
		.flatten()
		.map(|label| label.chars().count())
		.max()
		.unwrap_or(0) as f32
		* size
		* 0.62;
	let label = |name: &'static str| {
		text(name)
			.size(size)
			.font(Font {
				weight: Weight::Semibold,
				..Font::DEFAULT
			})
			.style(text::secondary)
			.width(label_width)
	};
	// Each line is a rail cell beside its content.
	let mut lines: Vec<(Element<'a, Message>, Element<'a, Message>)> = Vec::new();
	let endpoint = |lines: &mut Vec<_>, end: Endpoint<'a>, is_end: bool| {
		let (above, below) = (is_end, !is_end && has_end);
		let fields = row![]
			.push(end.date)
			.push(end.time)
			.spacing(8)
			.align_y(Alignment::Center);
		if inline {
			let line = row![label(end.label), fields]
				.spacing(8)
				.align_y(Alignment::Center);
			lines.push((dot(!is_end, above, below), line.into()));
		} else {
			lines.push((dot(!is_end, above, below), label(end.label).into()));
			let fields = fields.wrap().vertical_spacing(6);
			lines.push((if below { through() } else { blank() }, fields.into()));
		}
	};
	// What is not an end lines up with the days, beside the labels when the
	// ends are one line each.
	let indent = if inline { label_width + 8.0 } else { 0.0 };
	if let Some(all_day) = all_day {
		lines.push((blank(), row![Space::new().width(indent), all_day].into()));
	}
	endpoint(&mut lines, start, false);
	if let Some(length) = length {
		lines.push((through(), row![Space::new().width(indent), length].into()));
	}
	if let Some(end) = end {
		endpoint(&mut lines, end, true);
	}
	column(lines.into_iter().map(|(rail, content)| {
		row![
			rail,
			container(content)
				.padding([GAP, 0.0])
				.width(Fill)
				.align_y(Alignment::Center)
		]
		.spacing(if inline { 10 } else { 8 })
		.into()
	}))
	.width(Fill)
	.into()
}

/// The "All day" switch. Without `on_toggle` it cannot be changed.
pub fn all_day<'a>(
	on: bool,
	size: f32,
	on_toggle: Option<impl Fn(bool) -> Message + 'a>,
) -> Element<'a, Message> {
	// The label is its own text, so the whole control can be found and
	// pressed by it. The switch only shows the state.
	let enabled = on_toggle.is_some();
	button(
		row![
			super::controls::toggler(on).size(size + 5.0),
			text("All day").size(size),
		]
		.spacing(8)
		.align_y(Alignment::Center),
	)
	.padding(0)
	.style(move |theme: &Theme, _| {
		let palette = theme.extended_palette();
		button::Style {
			background: None,
			text_color: if enabled {
				palette.background.base.text
			} else {
				palette.secondary.base.color
			},
			..Default::default()
		}
	})
	.on_press_maybe(on_toggle.map(|toggle| toggle(!on)))
	.into()
}

/// The `− 40 min +` stepper. `on_change` gets the new length in minutes,
/// which never goes past `longest`.
pub fn length<'a>(
	minutes: i64,
	longest: Option<i64>,
	enabled: bool,
	size: f32,
	on_change: impl Fn(i64) -> Message,
) -> Element<'a, Message> {
	let step = |glyph: &'static str, message: Option<Message>| {
		button(text(glyph).size(size + 2.0).center().width(Fill))
			.padding([4, 0])
			.width(32)
			.style(super::controls::ghost)
			.on_press_maybe(message)
	};
	let shorter =
		(enabled && span::can_shorten(minutes)).then(|| on_change(span::step(minutes, false)));
	let longer = Some(span::step(minutes, true))
		.filter(|&next| enabled && longest.is_none_or(|longest| next <= longest))
		.map(&on_change);
	container(
		row![
			step("−", shorter),
			text(span::label(minutes))
				.size(size)
				.font(Font {
					weight: Weight::Semibold,
					..Font::DEFAULT
				})
				.center()
				.width(Fill),
			step("+", longer),
		]
		.align_y(Alignment::Center),
	)
	.padding(2)
	.width(size * 11.0)
	.style(|theme: &Theme| container::Style {
		background: Some(super::controls::card_color(theme).color.into()),
		border: iced::Border {
			color: super::controls::edge_color(theme),
			width: 1.0,
			radius: super::controls::RADIUS_CONTROL.into(),
		},
		..Default::default()
	})
	.into()
}

/// The start's filled dot or the end's hollow one, with the rail leaving it
/// upward or downward.
fn dot<'a>(filled: bool, above: bool, below: bool) -> Element<'a, Message> {
	let marker = container(Space::new().width(DOT).height(DOT)).style(move |theme: &Theme| {
		let ink = theme.extended_palette().background.base.text;
		container::Style {
			background: Some(
				if filled {
					ink
				} else {
					super::controls::card_color(theme).color
				}
				.into(),
			),
			border: iced::Border {
				color: ink,
				width: 2.0,
				radius: (DOT / 2.0).into(),
			},
			..Default::default()
		}
	});
	column![segment(above), marker, segment(below)]
		.align_x(Alignment::Center)
		.width(RAIL)
		.height(Fill)
		.into()
}

/// The rail running past a line with no end of its own.
fn through<'a>() -> Element<'a, Message> {
	container(segment(true)).center_x(RAIL).height(Fill).into()
}

fn blank<'a>() -> Element<'a, Message> {
	Space::new().width(RAIL).into()
}

fn segment<'a>(shown: bool) -> Element<'a, Message> {
	let line = container(Space::new().width(2).height(Fill)).height(Length::Fill);
	if !shown {
		return line.into();
	}
	line.style(|theme: &Theme| container::Style {
		background: Some(super::controls::edge_color(theme).into()),
		..Default::default()
	})
	.into()
}
