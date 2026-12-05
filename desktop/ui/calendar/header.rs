//! The strip above the day and week grids, and the all-day row.

use super::*;
use iced::widget::column;

/// The top of the calendar: the month picker, back/today/forward, View (the
/// Calendars, Filter and Other tabs) and Actions (Sync now and Set alarm).
///
/// In the day view the picker is labelled with the day in view; in the week
/// view it is labelled with the range on screen, and the picker is the way to
/// move through weeks. Every button sits at the left. The settings are reached
/// through View and Actions rather than from here, because a narrow window has
/// room for few buttons.
pub(super) fn header<'a>(
	state: &'a State,
	metrics: &Metrics,
	weekly: bool,
) -> Element<'a, Message> {
	let today = calendar::day_at(crate::clock::now(), state.config.calendar.day_start_hour());
	let (label, shows_today) = if weekly {
		let days = state.config.calendar.week_dates(state.week_anchor);
		let first = *days.first().unwrap();
		let last = *days.last().unwrap();
		let label = if metrics.breakpoint.is_compact() {
			format!("{} – {}", first.format("%-m/%-d"), last.format("%-m/%-d"))
		} else {
			format!(
				"{} – {}",
				calendar::month_day_label(first),
				calendar::month_day_label(last)
			)
		};
		(label, days.contains(&today))
	} else {
		// Several days are labelled by the first, as on the phone.
		let days = state.day_dates();
		(
			calendar::weekday_month_day_label(days[0]),
			days.contains(&today),
		)
	};

	let month_open = if weekly {
		state.overview_month_open
	} else {
		state.calendar.month_open
	};
	let month = header_button(format!("{label} ▾"), metrics)
		.on_press(Message::Calendar(CalendarMessage::CalendarMonthToggled(
			if weekly {
				MonthPicker::Overview
			} else {
				MonthPicker::Panel
			},
		)))
		.style(if shows_today {
			crate::ui::controls::subtle_primary
		} else if month_open {
			crate::ui::controls::primary
		} else {
			crate::ui::controls::secondary
		});

	let view = view_button(state, metrics);
	let actions = actions_button(state, metrics);

	let steps = step_buttons(metrics);
	// The day view chooses how many days it shows; the week view's range is
	// set in Settings.
	let days = (!weekly).then(|| day_columns_picker(state, metrics));

	let lines = if weekly {
		header_lines(metrics, true)
	} else {
		day_header_lines(metrics)
	};
	if lines == 1 {
		row![month, steps, view, actions]
			.push(days)
			.push(Space::new().width(Fill))
			.spacing(metrics.spacing)
			.align_y(Alignment::Center)
			.into()
	} else {
		column![
			row![month, steps, Space::new().width(Fill)]
				.spacing(metrics.spacing)
				.align_y(Alignment::Center),
			row![view, actions]
				.push(days)
				.push(Space::new().width(Fill))
				.spacing(metrics.spacing)
				.align_y(Alignment::Center),
		]
		.spacing(metrics.spacing)
		.into()
	}
}

/// One of the day view's choices of how many days to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DayColumns(u32);

impl std::fmt::Display for DayColumns {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self.0 {
			1 => write!(f, "1 day"),
			count => write!(f, "{count} days"),
		}
	}
}

/// The "1 day", "2 days", "3 days" dropdown, as tall as the buttons beside it.
fn day_columns_picker<'a>(state: &State, metrics: &Metrics) -> Element<'a, Message> {
	let options: Vec<_> = (1..=crate::config::CalendarSettings::MAX_DAY_COLUMNS)
		.map(DayColumns)
		.collect();
	let selected = DayColumns(state.config.calendar.day_columns());
	crate::ui::controls::pick_list(options, Some(selected), |DayColumns(count)| {
		Message::Calendar(CalendarMessage::CalendarDayColumns(count))
	})
	.text_size(metrics.label())
	.text_line_height(text::LineHeight::Absolute(
		header_button_height(metrics).into(),
	))
	.padding([0, 8])
	.into()
}

/// The narrowest a week view can be and still hold the range picker, View
/// and Actions on one line, with back, today and forward beside the picker.
const SINGLE_LINE_HEADER: f32 = 500.0;
/// The narrowest a calendar can be and still hold its header on one line.
const TWO_LINE_HEADER: f32 = 360.0;
/// The narrowest the day view can be and still hold its header on one line,
/// with the dropdown of how many days it shows beside View and Actions.
const DAY_SINGLE_LINE_HEADER: f32 = 420.0;

/// How many lines the header takes. The week view's picker carries a whole
/// range, so its buttons split onto two lines sooner than the day view's.
pub(super) fn header_lines(metrics: &Metrics, weekly: bool) -> u8 {
	let single = if weekly {
		SINGLE_LINE_HEADER
	} else {
		TWO_LINE_HEADER
	};
	if metrics.size.width >= single { 1 } else { 2 }
}

/// How many lines the day view's header takes.
fn day_header_lines(metrics: &Metrics) -> u8 {
	if metrics.size.width >= DAY_SINGLE_LINE_HEADER {
		1
	} else {
		2
	}
}

fn header_button_height(metrics: &Metrics) -> f32 {
	metrics.icon_button() - 6.0
}

pub(super) fn header_button<'a>(
	label: impl iced::widget::text::IntoFragment<'a>,
	metrics: &Metrics,
) -> button::Button<'a, Message> {
	let height = header_button_height(metrics);
	button(text(label).size(metrics.label()).height(height).center())
		.height(height)
		.padding([0, 10])
}

/// A square button for stepping back, to today or forward, `size` across.
pub(super) fn step_button<'a>(
	step: crate::ui::step_icon::Step,
	message: Message,
	size: f32,
) -> Element<'a, Message> {
	let icon = (size * 0.5).round();
	iced::widget::tooltip(
		container(
			button(
				container(crate::ui::step_icon::view(step, icon))
					.center_x(Fill)
					.center_y(Fill),
			)
			.width(Length::Fixed(size))
			.height(Length::Fixed(size))
			.padding(0.0)
			.on_press(message)
			.style(crate::ui::controls::secondary),
		)
		.id(iced::widget::Id::new(step.id())),
		container(text(step.label()).size(12))
			.padding([2, 6])
			.style(crate::ui::controls::surface),
		iced::widget::tooltip::Position::Bottom,
	)
	.into()
}

/// Back, today and forward beside the picker. They step by whatever the view
/// shows: a day, a week, two weeks, a month or the schedule's page.
pub(super) fn step_buttons<'a>(metrics: &Metrics) -> Element<'a, Message> {
	use crate::ui::step_icon::Step;
	let size = header_button_height(metrics);
	row![
		step_button(
			Step::Back,
			Message::Calendar(CalendarMessage::CalendarStep(-1)),
			size
		),
		step_button(
			Step::Today,
			Message::Calendar(CalendarMessage::CalendarToday),
			size
		),
		step_button(
			Step::Forward,
			Message::Calendar(CalendarMessage::CalendarStep(1)),
			size
		),
	]
	.spacing(2)
	.align_y(Alignment::Center)
	.into()
}

/// The vertical space the header row takes, so an overlay can start below
/// it rather than over it.
pub(super) fn header_offset(state: &State, metrics: &Metrics) -> f32 {
	let lines = f32::from(if state.range_view_active() {
		header_lines(metrics, state.weekly())
	} else {
		day_header_lines(metrics)
	});

	metrics.padding + (header_button_height(metrics) + metrics.spacing) * lines
}

/// Keep the heading's position stable when alarm setting mode changes.
pub(super) fn heading_with_alarm_hint<'a>(
	state: &'a State,
	metrics: &Metrics,
	weekly: bool,
) -> Element<'a, Message> {
	// Loading shows at the foot of the panel, where it moves nothing.
	let mut hint = column![];
	if state.alarms.mode {
		hint = hint.push(
			text("Click a time to set an alarm. Esc cancels.")
				.size(metrics.label() - 1.0)
				.color(colors::ALARM),
		);
	}
	column![header(state, metrics, weekly), hint].into()
}

/// The foot of the calendar while an alarm is ringing: the way to silence it.
///
/// An alarm can go off with any view on screen, so this stays until it has
/// been dismissed. With nothing ringing there is no foot at all.
pub(super) fn dismiss_bar<'a>(state: &'a State, metrics: &Metrics) -> Option<Element<'a, Message>> {
	state.alarm_active.then(|| {
		button(text("Dismiss").size(metrics.label()).center().width(Fill))
			.width(Fill)
			.height(metrics.icon_button())
			.on_press(Message::System(SystemMessage::Dismiss))
			.style(crate::ui::controls::danger)
			.into()
	})
}

pub(super) fn all_day_row<'a>(state: &'a State, metrics: &Metrics) -> Option<Element<'a, Message>> {
	all_day_row_on(state, metrics, state.calendar.day, false)
}

/// A day task needs a slot unless its linked block is present on that day.
pub(super) fn task_needs_slot(state: &State, event: &Event, _day: NaiveDate) -> bool {
	crate::timeblocking::needs_slot(
		event,
		&state.calendar.events,
		crate::timeblocking::day_start_hour(state),
	)
}

/// What an all-day row is for, which decides what it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AllDayRow {
	/// The single day view's: the task summary over the day's all-day items.
	Day,
	/// A week column's: tasks shown as cards too.
	Week,
	/// A column of the day view showing several days: what the single day
	/// shows, with the summary given once above all the columns instead.
	Column,
}

pub(super) fn all_day_row_on<'a>(
	state: &'a State,
	metrics: &Metrics,
	day: NaiveDate,
	weekly: bool,
) -> Option<Element<'a, Message>> {
	all_day_row_as(
		state,
		metrics,
		day,
		if weekly {
			AllDayRow::Week
		} else {
			AllDayRow::Day
		},
	)
}

/// The day view's line counting unfinished tasks, the inbox, and the tasks on
/// `days` that are not slotted in yet.
pub(super) fn task_summary<'a>(
	state: &State,
	metrics: &Metrics,
	days: &[NaiveDate],
) -> Element<'a, Message> {
	let now = crate::clock::now();
	let unslotted: usize = days
		.iter()
		.map(|&day| {
			state
				.calendar
				.events_on(day)
				.into_iter()
				.filter(|event| crate::timeblocking::unslotted_on(event, day, now))
				.count()
		})
		.sum();
	let unfinished = crate::inbox::unfinished_tasks(state).len();
	let inbox = crate::inbox::tasks(state).len() + state.inbox.invitations.len();
	let mut summary = text(format!(
		"{unfinished} unfinished.  {inbox} in inbox.  {unslotted} not slotted in"
	))
	.size(metrics.label());
	if unfinished > 0 || inbox > 0 || unslotted > 0 {
		summary = summary
			.font(Font {
				weight: Weight::Bold,
				..Font::DEFAULT
			})
			.style(text::danger);
	}
	summary.into()
}

pub(super) fn all_day_row_as<'a>(
	state: &'a State,
	metrics: &Metrics,
	day: NaiveDate,
	kind: AllDayRow,
) -> Option<Element<'a, Message>> {
	let weekly = kind == AllDayRow::Week;
	let deadlines = state
		.calendar
		.deadline_markers_on(day, &state.config.calendar);
	let mut events: Vec<_> = state
		.calendar
		.all_day_events_on(day, &state.config.calendar)
		.chain(deadlines.iter().filter(|event| event.all_day))
		.collect();
	let sources = state.calendar.display_sources(&state.config.calendar);
	events.sort_by_key(|e| {
		(
			sources
				.iter()
				.position(|source| source.id == e.source_id())
				.unwrap_or(usize::MAX),
			!crate::timeblocking::overdue(e),
			crate::timeblocking::metadata(e).order,
		)
	});
	events.retain(|event| {
		calendar::deadline::is_marker(event)
			|| !event.is_task()
			|| task_needs_slot(state, event, day)
			|| crate::timeblocking::overdue(event)
			// A task on "All-day combined" shows here as well as at its time.
			|| event.all_day_combined()
	});
	events.retain(|event| {
		state
			.calendar
			.search_shows(event, day, &state.config.calendar)
	});
	// The task in the air, shown first so it is in sight however full the
	// day already is.
	let preview = crate::ui::drop_preview::on_day(state, day)
		.map(|task| crate::ui::drop_preview::chip(state, &task, metrics.label()));
	let chips: Vec<Element<'a, Message>> = preview
		.into_iter()
		.chain(
			events
				.into_iter()
				.filter(|event| weekly || !event.is_task() || calendar::deadline::is_marker(event))
				.map(|event| {
					if event.is_task() && !calendar::deadline::is_marker(event) {
						weekly_task_chip(state, event, metrics)
					} else {
						all_day_chip(state, event, metrics)
					}
				}),
		)
		.collect();

	if kind != AllDayRow::Day && chips.is_empty() {
		return None;
	}

	let mut content = column![].spacing(4.0).width(Fill);
	if kind == AllDayRow::Day {
		// Use the Today list's rule, independently of calendar visibility
		// and search. Overdue tasks have their own count and do not also
		// need a slot here.
		content = content.push(task_summary(state, metrics, &[day]));
	}
	content = content.extend(chips);

	let dragging = state.timeblocking.dragging.is_some();
	Some(
		mouse_area(
			container(crate::ui::controls::scrollable(content))
				.max_height(180)
				.style(move |theme: &Theme| drop_zone_style(theme, dragging)),
		)
		.on_release(Message::TimeBlocking(crate::timeblocking::Action::DropDay))
		.into(),
	)
}

/// Outlines a place a task in the air can be dropped, in the theme's primary
/// color, so the destination is clear while dragging.
pub(super) fn drop_zone_style(theme: &Theme, active: bool) -> container::Style {
	let palette = theme.extended_palette();
	container::Style {
		background: Some(
			if active {
				palette.primary.weak.color
			} else {
				Color::TRANSPARENT
			}
			.into(),
		),
		border: iced::Border {
			color: if active {
				palette.primary.strong.color
			} else {
				Color::TRANSPARENT
			},
			width: if active { 1.0 } else { 0.0 },
			radius: crate::ui::controls::RADIUS_ROW.into(),
		},
		..container::Style::default()
	}
}

pub(crate) fn weekly_task_chip<'a>(
	state: &'a State,
	task: &Event,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let hidden = state.calendar.search.hides_details(task);
	let style = |theme: &Theme, status| button::Style {
		background: None,
		..crate::ui::controls::ghost(theme, status)
	};
	let mut check = button(
		text(if task.completed && !hidden {
			"●"
		} else {
			"○"
		})
		.size(metrics.label()),
	)
	.padding(2)
	.style(style);
	if state.task_operations.busy.is_empty() && !hidden {
		check = check.on_press(Message::Task(TaskMessage::TaskToggled(task.id.clone())));
	}
	let label = if hidden {
		PRIVATE_TITLE.to_owned()
	} else {
		crate::timeblocking::task_label(task)
	};
	let title = button(
		text(label)
			.size(metrics.label())
			.font(crate::ui::controls::pending_font(
				iced::Font::DEFAULT,
				task.details.sending,
			)),
	)
	.padding([3, 2])
	.width(Fill)
	.on_press(Message::Event(EventMessage::EventOpened(task.id.clone())))
	.style(style);
	let chip = super::super::task_drag::task_drag(
		button(row![check, title].spacing(2).align_y(Alignment::Center))
			.padding(0)
			.width(Fill)
			.on_press(Message::Event(EventMessage::EventOpened(task.id.clone())))
			.style(|theme: &Theme, status| {
				let color = theme.extended_palette().background.weakest.color;
				event_chip_style(color, on_color(color), status)
			}),
		&task.id,
		state.timeblocking.dragging.as_deref(),
	);
	crate::ui::controls::locked(chip, task.details.sending)
}

pub(super) fn all_day_chip<'a>(
	state: &State,
	event: &Event,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let hidden = state.calendar.search.hides_details(event);
	let color = if hidden {
		PRIVATE_COLOR
	} else {
		event.display_color(&state.config.calendar, &state.calendar.calendars)
	};
	let ink = on_color(color);

	let title = if hidden {
		PRIVATE_TITLE.to_owned()
	} else if event.completed && !event.details.habit {
		format!("✓ {}", event.title)
	} else {
		event.title.clone()
	};

	let id = event.id.clone();
	// An invitation waiting for an answer looks as it does on the grid, in the
	// theme's soft primary. A widget border cannot be dotted, so its edge is
	// a solid line of the strong primary instead.
	let invitation = !hidden && state.calendar.shows_invitation(event);
	crate::ui::controls::locked(
		button(event_label(state, event, title, metrics.label()))
			.padding([4.0, 8.0])
			.width(Fill)
			.on_press(Message::Event(EventMessage::EventOpened(id)))
			.style(move |theme: &Theme, status| {
				if invitation {
					let primary = theme.extended_palette().primary;
					let mut style = event_chip_style(primary.weak.color, primary.weak.text, status);
					style.border.color = primary.strong.color;
					style.border.width = style.border.width.max(1.5);
					style
				} else {
					event_chip_style(color, ink, status)
				}
			}),
		event.details.sending || state.calendar.reply_pending(event).is_some(),
	)
}

pub(super) fn event_chip_style(color: Color, ink: Color, status: button::Status) -> button::Style {
	let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
	button::Style {
		background: Some(color.into()),
		text_color: ink,
		border: event_border(hovered),
		shadow: iced::Shadow {
			color: Color::BLACK.scale_alpha(if hovered { 0.2 } else { 0.12 }),
			offset: iced::Vector::new(0.0, if hovered { 3.0 } else { 1.0 }),
			blur_radius: if hovered { 8.0 } else { 3.0 },
		},
		..button::Style::default()
	}
}

/// Pulls a color toward white so a hovered chip reads as raised.
pub(super) fn lift(color: Color) -> Color {
	Color {
		r: color.r + (1.0 - color.r) * 0.28,
		g: color.g + (1.0 - color.g) * 0.28,
		b: color.b + (1.0 - color.b) * 0.28,
		a: color.a,
	}
}

/// A swatch that can be tapped, used for a task list's color and in the
/// picker itself. `selected` draws a brighter ring so the current color reads.
pub(crate) fn swatch_button<'a>(
	color: Color,
	selected: bool,
	on_press: Message,
) -> Element<'a, Message> {
	button(iced::widget::Space::new())
		.width(Length::Fixed(14.0))
		.height(Length::Fixed(14.0))
		.padding(0.0)
		.on_press(on_press)
		.style(move |_theme, status| swatch_style(color, selected, status))
		.into()
}

pub(super) fn swatch_style(color: Color, selected: bool, status: button::Status) -> button::Style {
	let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
	button::Style {
		background: Some(if hovered { lift(color) } else { color }.into()),
		text_color: on_color(color),
		border: iced::Border {
			color: if selected {
				Color::WHITE
			} else {
				Color::BLACK.scale_alpha(0.45)
			},
			width: if selected { 2.0 } else { 1.0 },
			radius: crate::ui::controls::RADIUS_SMALL.into(),
		},
		..button::Style::default()
	}
}
