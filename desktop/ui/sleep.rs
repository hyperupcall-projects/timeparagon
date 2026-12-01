//! Timing a night's sleep, as on the phone: while sleep is being timed, a
//! strip under the navigation saying until when, and its details a click
//! away: how long so far against the target, the wake-up times, and Wake up.

use iced::widget::canvas::{self, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::widget::{Space, button, column, container, mouse_area, progress_bar, row, stack, text};
use iced::{Alignment, Element, Fill, Font, Point, Radians, Rectangle, Renderer, Theme, mouse};

use crate::app::{Message, SettingsMessage, State};
use crate::calendar::{sleep, time_format};
use crate::ui::layout::Metrics;

fn msg(message: SettingsMessage) -> Message {
	Message::Settings(message)
}

fn bold() -> Font {
	Font {
		weight: iced::font::Weight::Bold,
		..Font::DEFAULT
	}
}

/// While sleep is being timed, under the navigation: until when, and More
/// info. The whole bar opens the details, so it is easy to hit half asleep.
pub fn strip<'a>(state: &State) -> Option<Element<'a, Message>> {
	let event = state.calendar.active_sleep()?;
	let format = state.config.appearance.time_format;
	let title = sleep::sleeping_title(event, crate::clock::now(), format);
	let open = msg(SettingsMessage::SleepDetailsOpened(event.id.clone()));
	let more = button(text("More info").size(12))
		.padding([3, 10])
		.style(crate::ui::controls::secondary)
		.on_press(open.clone());
	Some(
		container(
			button(
				row![
					moon_icon(18.0),
					text(title)
						.size(14)
						.font(bold())
						.wrapping(text::Wrapping::None)
						.width(Fill),
					more,
				]
				.spacing(10)
				.align_y(Alignment::Center),
			)
			.width(Fill)
			.padding([6, 8])
			.style(crate::ui::controls::square)
			.on_press(open),
		)
		.id("sleep-status")
		.width(Fill)
		.into(),
	)
}

/// The running night in detail, while its details are open: how long so far
/// against the target, when to wake for 6 to 9 hours, and Wake up.
pub fn details<'a>(state: &'a State, metrics: &Metrics) -> Option<Element<'a, Message>> {
	let (event, open) = state.open_sleep_details()?;
	let start = event.details.sleep.as_ref()?.actual_start?;
	let format = state.config.appearance.time_format;
	let now = crate::clock::now();
	let progress = sleep::Progress::of(event, now)?;
	let close = msg(SettingsMessage::SleepDetailsClosed);
	let label = metrics.label();

	let head = row![
		column![
			text("Sleeping").size(label + 4.0).font(bold()),
			text(sleep::since_line(start, format))
				.size(label)
				.style(text::secondary),
		]
		.spacing(2)
		.width(Fill),
		button(text("×").size(label + 2.0).center())
			.padding([0, 8])
			.style(crate::ui::controls::ghost)
			.on_press(close.clone()),
	]
	.align_y(Alignment::Start);

	let summary = column![
		text("Asleep for").size(label).style(text::secondary),
		text(sleep::span_label(progress.slept))
			.size(30)
			.font(bold()),
		progress_bar(0.0..=1.0, progress.fraction())
			.girth(8)
			.style(|theme: &Theme| {
				let palette = theme.extended_palette();
				progress_bar::Style {
					background: palette.background.strong.color.into(),
					bar: palette.primary.base.color.into(),
					border: iced::Border {
						radius: 999.0.into(),
						..Default::default()
					},
				}
			}),
		text(progress.goal()).size(label).style(text::secondary),
	]
	.spacing(6);

	let mut rows = column![].width(Fill);
	let mut first = true;
	for option in sleep::wake_options(event) {
		let passed = option.at <= now;
		let mut amount = row![text(option.amount).size(label + 1.0)]
			.spacing(8)
			.align_y(Alignment::Center)
			.width(Fill);
		if option.target {
			amount = amount.push(
				container(text("Target").size(11).font(bold()))
					.padding([1, 8])
					.style(target_badge),
			);
		}
		let line = row![
			amount,
			text(sleep::wake_relative(option.at, now))
				.size(label - 1.0)
				.style(text::secondary),
			text(time_format::clock(option.at, format))
				.size(label + 2.0)
				.font(bold())
				.align_x(iced::alignment::Horizontal::Right)
				.width(72),
		]
		.spacing(10)
		.align_y(Alignment::Center);
		let target = option.target;
		if !first {
			rows = rows.push(container(Space::new()).width(Fill).height(1).style(
				|theme: &Theme| container::Style {
					background: Some(theme.extended_palette().background.strong.color.into()),
					..Default::default()
				},
			));
		}
		first = false;
		rows = rows.push(
			container(line)
				.padding([10, 12])
				.width(Fill)
				.style(move |theme: &Theme| wake_row(theme, target, passed)),
		);
	}
	let wake = column![
		text("Wake-up times")
			.size(label)
			.font(bold())
			.style(text::secondary),
		container(rows).width(Fill).clip(true).style(wake_list),
	]
	.spacing(6);

	let mut body = column![summary, wake].spacing(18).width(Fill);
	if let Some(error) = &open.error {
		body = body.push(text(error.as_str()).size(label).style(text::danger));
	}

	let finish = button(
		text(if open.saving {
			"Saving…"
		} else {
			sleep::Timer::Finish.label()
		})
		.size(label + 1.0)
		.center()
		.width(Fill),
	)
	.width(Fill)
	.padding([10, 12])
	.style(crate::ui::controls::primary)
	.on_press_maybe(
		(!open.saving && !event.details.sending)
			.then(|| msg(SettingsMessage::SleepTimerPressed(event.id.clone()))),
	);

	let chrome = 140.0 + metrics.padding * 4.0;
	let panel = column![
		head,
		container(crate::ui::controls::scrollable(body).width(Fill))
			.max_height((metrics.size.height - chrome).max(120.0)),
		finish,
	]
	.spacing(metrics.spacing + 4.0)
	.width(Fill);
	let card = mouse_area(
		container(panel)
			.id("sleep-details")
			.padding(metrics.padding + 4.0)
			.width(Fill)
			.max_width(420)
			.style(crate::ui::controls::card_surface),
	)
	.on_press(Message::Ignored);
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill)).on_press(close);
	Some(
		stack![
			dismiss,
			container(card)
				.padding(metrics.padding)
				.center_x(Fill)
				.center_y(Fill)
		]
		.into(),
	)
}

/// The list of wake-up times: one outlined box, the rows ruled apart.
fn wake_list(theme: &Theme) -> container::Style {
	container::Style {
		border: iced::Border {
			color: theme.extended_palette().background.strong.color,
			width: 1.0,
			radius: 8.0.into(),
		},
		..Default::default()
	}
}

/// A wake-up time: the target tinted with the accent, the ones gone by muted.
fn wake_row(theme: &Theme, target: bool, passed: bool) -> container::Style {
	let palette = theme.extended_palette();
	let mut style = container::Style::default();
	if target {
		style.background = Some(palette.primary.weak.color.into());
		style.text_color = Some(palette.primary.weak.text);
	} else if passed {
		style.text_color = Some(palette.secondary.base.color);
	}
	style
}

/// The "Target" pill, outlined in the row's own text color.
fn target_badge(theme: &Theme) -> container::Style {
	let color = theme.extended_palette().primary.weak.text;
	container::Style {
		text_color: Some(color),
		border: iced::Border {
			color,
			width: 1.0,
			radius: 999.0.into(),
		},
		..Default::default()
	}
}

/// A crescent moon, `size` square, in the secondary text color.
fn moon_icon<'a>(size: f32) -> Element<'a, Message> {
	iced::widget::canvas(Moon).width(size).height(size).into()
}

struct Moon;

impl canvas::Program<Message> for Moon {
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
		// Drawn on a 24-unit grid: the outer edge is a circle of radius 9
		// about the middle, the inner one a circle of radius 7 up and to the
		// right, meeting it at (21, 12.79) and (11.21, 3).
		let s = bounds.width.min(bounds.height) / 24.0;
		let p = |x: f32, y: f32| Point::new(x * s, y * s);
		let arc = |center: Point, radius: f32, from: f32, to: f32| {
			Path::new(|path| {
				path.arc(canvas::path::Arc {
					center,
					radius,
					start_angle: Radians(from),
					end_angle: Radians(to),
				});
			})
		};
		let stroke = Stroke::default()
			.with_color(theme.extended_palette().secondary.base.color)
			.with_width((2.0 * s).max(1.2))
			.with_line_cap(LineCap::Round)
			.with_line_join(LineJoin::Round);
		let outer = arc(p(12.0, 12.0), 9.0 * s, 0.0875, 4.625);
		let inner = arc(p(16.85, 7.15), 7.0 * s, 3.775, 0.936);
		frame.stroke(&outer, stroke);
		frame.stroke(&inner, stroke);
		vec![frame.into_geometry()]
	}
}
