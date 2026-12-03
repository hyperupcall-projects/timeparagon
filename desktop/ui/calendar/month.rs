//! The month grid and the small month picker.

use super::*;
use iced::widget::{column, svg, tooltip};
use timeparagon_core::calendar::holidays;

/// How tall a day is in the month grid. At the default zoom the weeks share the
/// window unless that would squeeze them; zooming scales from there, and the
/// grid scrolls or leaves space below once it stops matching the window.
pub(super) fn month_cell_height(window_height: f32, weeks: usize, zoom: f32) -> f32 {
	((window_height - 160.0) / weeks as f32).max(135.0) * zoom
}

/// A month overview with whole weeks. Selecting a date updates
/// the day panel while keeping the month overview anchored in place.
pub fn monthly_view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let first_day = state.config.calendar.first_day_of_week;
	let dates = calendar::month_grid(state.week_anchor, first_day);
	let today = calendar::day_at(crate::clock::now(), state.config.calendar.day_start_hour());
	let grid_width = (metrics.size.width - metrics.padding * 2.0).max(840.0);
	let cell_width = grid_width / 7.0;
	let cell_height = month_cell_height(
		metrics.size.height,
		dates.len() / 7,
		state.calendar.zoom_ratio(),
	);
	let cell_metrics = Metrics::of(Size::new(cell_width - 12.0, cell_height));
	// Worked out once for the grid rather than once for each of its days.
	let markers = state.calendar.deadline_markers(&state.config.calendar);
	let day_start_hour = state.config.calendar.day_start_hour();
	let weekdays = row(first_day.short_labels().map(|day| {
		container(text(day).size(cell_metrics.label()).center().width(Fill))
			.width(Length::Fixed(cell_width))
			.into()
	}));
	let weeks = dates.chunks(7).map(|week| {
		row(week.iter().map(|&day| {
			let in_month = day.month() == state.week_anchor.month();
			let label = if in_month {
				day.format("%-d").to_string()
			} else {
				day.format("%b %-d").to_string()
			};
			let heading = button(text(label).size(cell_metrics.label()).center().width(Fill))
				.width(Fill)
				.padding(2)
				.on_press(Message::Calendar(CalendarMessage::CalendarDayOpened(day)))
				.style(if day == today {
					crate::ui::controls::primary
				} else if day == state.calendar.day {
					crate::ui::controls::secondary
				} else {
					button::text
				});
			let deadlines: Vec<&Event> = markers
				.iter()
				.filter(|marker| calendar::deadline::on_day(marker, day, day_start_hour))
				.collect();
			use crate::ui::drop_preview::{self, Slot};
			let mut rows: Vec<(Option<Slot>, Element<'a, Message>)> = Vec::new();
			for event in state
				.calendar
				.all_day_events_on(day, &state.config.calendar)
				.chain(deadlines.iter().copied().filter(|event| event.all_day))
			{
				if !state.habits.matches_calendar_habit(event)
					|| !state
						.calendar
						.search_shows(event, day, &state.config.calendar)
				{
					continue;
				}
				// Overdue and undated tasks belong in the pending list rather
				// than appearing in every date of a month.
				if event.is_task() && !calendar::deadline::is_marker(event) {
					if event.start.date_naive() == day {
						rows.push((
							Some(Slot::of(event)),
							weekly_task_chip(state, event, &cell_metrics),
						));
					}
				} else {
					rows.push((
						Some(Slot::of(event)),
						all_day_chip(state, event, &cell_metrics),
					));
				}
			}
			for event in state.calendar.timed_events_on(day, &state.config.calendar) {
				if event.details.sleep.is_some() {
					continue;
				}
				if !state.habits.matches_calendar_habit(event)
					|| !state
						.calendar
						.search_shows(event, day, &state.config.calendar)
				{
					continue;
				}
				if state.habits.calendar_habit.is_some() {
					rows.push((
						Some(Slot::of(event)),
						habit_occurrence(state, event, &cell_metrics),
					));
					continue;
				}
				rows.push((
					Some(Slot::of(event)),
					crate::ui::controls::locked(
						timed_chip(state, event, &cell_metrics),
						event.details.sending,
					),
				));
			}
			for marker in deadlines.iter().copied().filter(|event| !event.all_day) {
				if !state.habits.matches_calendar_habit(marker) {
					continue;
				}
				let label = if state.calendar.search.hides_details(marker) {
					PRIVATE_TITLE.to_owned()
				} else {
					format!(
						"{} {}",
						calendar::time_format::clock(
							marker.start,
							state.config.appearance.time_format
						),
						marker.title
					)
				};
				rows.push((
					Some(Slot::of(marker)),
					button(text(label).size(cell_metrics.label()))
						.width(Fill)
						.padding([3, 4])
						.on_press(Message::Event(EventMessage::EventOpened(marker.id.clone())))
						.style(crate::ui::controls::secondary)
						.into(),
				));
			}
			let mut events = column![].spacing(3).width(Fill);
			// Dropped on the day as a whole, the task in the air goes first,
			// so it stays in sight in a full cell.
			if let Some(task) = drop_preview::on_day(state, day) {
				events = events.push(drop_preview::chip(state, &task, cell_metrics.label()));
			}
			events = events.extend(drop_preview::day_list(
				state,
				day,
				rows,
				// The cell gives its messages their day.
				|message| message,
				|task| {
					if task.all_day {
						drop_preview::chip(state, task, cell_metrics.label())
					} else {
						drop_preview::outlined(timed_chip(state, task, &cell_metrics))
					}
				},
			));
			if state.habits.calendar_habit.is_some()
				&& !state
					.calendar
					.events_on(day)
					.into_iter()
					.any(|event| state.habits.matches_calendar_habit(event))
			{
				events = events.push(
					text(if state.calendar_loading() {
						"Loading…"
					} else {
						"Not scheduled"
					})
					.size(cell_metrics.label() - 1.0)
					.style(text::secondary),
				);
			}
			let cell: Element<'a, Message> = container(
				column![
					heading,
					crate::ui::controls::scrollable(events).height(Fill),
				]
				.spacing(3),
			)
			.padding(5)
			.width(Length::Fixed(cell_width))
			.height(Length::Fixed(cell_height))
			.style(move |theme: &Theme| {
				let palette = theme.extended_palette();
				container::Style {
					background: Some(
						if in_month {
							palette.background.weakest.color
						} else {
							palette.background.weak.color
						}
						.into(),
					),
					border: iced::Border {
						color: if state.timeblocking.dragging.is_some() {
							palette.primary.strong.color
						} else {
							palette.background.strong.color
						},
						width: if state.timeblocking.dragging.is_some() {
							1.5
						} else {
							0.5
						},
						..Default::default()
					},
					..Default::default()
				}
			})
			.into();
			Element::from(
				mouse_area(cell)
					.on_release(Message::TimeBlocking(crate::timeblocking::Action::DropDay)),
			)
			.map(move |message| {
				Message::Calendar(CalendarMessage::WeekDayAction(day, Box::new(message)))
			})
		}))
		.into()
	});
	let grid = crate::ui::controls::scrollable(
		column![weekdays, column(weeks)].width(Length::Fixed(grid_width)),
	)
	.id(iced::widget::Id::new(RANGE_SCROLL))
	.on_scroll(grid_scrolled)
	.direction(scrollable::Direction::Both {
		vertical: scrollable::Scrollbar::new(),
		horizontal: scrollable::Scrollbar::new(),
	})
	.width(Fill)
	.height(Fill);
	let grid = zoom_wheel_layer(grid.into(), state.grid_scroll.0);
	let heading = range_heading(
		state,
		state.week_anchor.format("%B %Y ▾").to_string(),
		metrics,
	);
	let mut content = column![
		heading,
		text("Select a date to open its timeline.")
			.size(metrics.label() - 1.0)
			.style(text::secondary),
		grid,
	]
	.spacing(metrics.spacing)
	.padding(metrics.padding)
	.width(Fill)
	.height(Fill);
	if let Some(name) = state.habits.calendar_habit_name() {
		content = content.push(
			row![
				text(name).size(metrics.label()),
				crate::ui::controls::quiet_button(
					text("Close habit calendar").size(metrics.label())
				)
				.on_press(Message::Habits(crate::habits::Action::CloseCalendar)),
			]
			.spacing(metrics.spacing),
		);
	}
	if let Some(dismiss) = dismiss_bar(state, metrics) {
		content = content.push(dismiss);
	}
	range_layers(state, metrics, content.into())
}

/// The month picker, back/today/forward, View and Actions above a
/// month-shaped grid, all at the left.
pub(super) fn range_heading<'a>(
	state: &'a State,
	label: String,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let title = header_button(label, metrics)
		.on_press(Message::Calendar(CalendarMessage::CalendarMonthToggled(
			MonthPicker::Overview,
		)))
		.style(crate::ui::controls::secondary);
	let steps = step_buttons(metrics);
	let view = view_button(state, metrics);
	let actions = actions_button(state, metrics);
	if header_lines(metrics, false) == 2 {
		column![
			row![title, steps, Space::new().width(Fill)]
				.spacing(metrics.spacing)
				.align_y(Alignment::Center),
			row![view, actions, Space::new().width(Fill)]
				.spacing(metrics.spacing)
				.align_y(Alignment::Center),
		]
		.spacing(metrics.spacing)
		.into()
	} else {
		row![title, steps, view, actions, Space::new().width(Fill)]
			.spacing(metrics.spacing)
			.align_y(Alignment::Center)
			.into()
	}
}

/// What floats over a month-shaped grid: the details pane or time block panel,
/// the new-event popup, the month picker and the menu.
pub(super) fn range_layers<'a>(
	state: &'a State,
	metrics: &Metrics,
	content: Element<'a, Message>,
) -> Element<'a, Message> {
	let mut layers: Vec<Element<'a, Message>> = vec![content];
	if state.calendar_details_open() || state.timeblocking.block.is_some() {
		let details = state.calendar_details_open();
		let dismiss = if details {
			Message::Event(EventMessage::EventClosed)
		} else {
			Message::TimeBlocking(crate::timeblocking::Action::Close)
		};
		layers.push(
			mouse_area(container(Space::new()).width(Fill).height(Fill).style(|_| {
				container::Style {
					background: Some(crate::ui::controls::SCRIM.into()),
					..Default::default()
				}
			}))
			.on_press(dismiss)
			.into(),
		);
		let width = (if details {
			state.config.views.detail_width()
		} else {
			state.config.views.time_block_width()
		})
		.min(metrics.size.width);
		let pane_metrics = Metrics::of(Size::new(width, metrics.size.height));
		let pane = if details {
			crate::ui::controls::scrollable(details_pane(state, &pane_metrics))
				.height(Fill)
				.into()
		} else {
			super::super::timeblocking::panel(state, &pane_metrics)
		};
		layers.push(
			row![
				Space::new().width(Fill),
				container(pane)
					.width(Length::Fixed(width))
					.height(Fill)
					.style(crate::ui::controls::surface)
			]
			.height(Fill)
			.into(),
		);
	}
	let overlay = if state.calendar.draft.is_some() {
		draft_overlay(state, metrics, false)
	} else if state.overview_month_open {
		month_overlay(state, MonthPicker::Overview, metrics)
	} else {
		popup_overlay(state, metrics, false)
	};
	layers.push(overlay);
	iced::widget::Stack::with_children(layers).into()
}

pub(crate) fn scroll_week_drag(state: &State) -> iced::Task<Message> {
	super::super::weekly_task_list::auto_scroll(state)
}

pub(crate) fn weekly_view_width(settings: &crate::config::CalendarSettings) -> f32 {
	let columns = settings.weekly_days() as f32 * weekly_column_width(settings);
	let padding = if settings.weekly_task_list {
		0.0
	} else {
		Metrics::of(Size::new(columns, 0.0)).padding
	};
	columns + padding * 2.0
}

/// How wide a day is in the month picker, unless the window is narrower.
const PICKER_CELL_WIDTH: f32 = 36.0;
const PICKER_CELL_GAP: f32 = 2.0;

/// The month picker: a grid of the month's days, with arrows to step a month
/// at a time. Tapping a day jumps whatever `picker` belongs to there, and the
/// card is only as wide as its seven columns.
pub(super) fn month_overlay<'a>(
	state: &'a State,
	picker: MonthPicker,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let dismiss = mouse_area(
		container(iced::widget::Space::new())
			.width(Fill)
			.height(Fill),
	)
	.on_press(Message::Calendar(CalendarMessage::CalendarMonthToggled(
		picker,
	)));

	let month = match picker {
		MonthPicker::Panel => state.calendar.month,
		MonthPicker::Overview => state.overview_month,
	};
	let first_day = state.config.calendar.first_day_of_week;
	let today = calendar::day_at(crate::clock::now(), state.config.calendar.day_start_hour());
	let selected = match picker {
		MonthPicker::Panel => state.calendar.day,
		MonthPicker::Overview if state.monthly() => state.week_anchor,
		MonthPicker::Overview => state.week_hover.unwrap_or(state.week_anchor),
	};
	let preview = match picker {
		MonthPicker::Overview if state.weekly() => Some(state.config.calendar.week_dates(selected)),
		MonthPicker::Overview if state.two_weekly() => {
			Some(calendar::two_week_dates(selected, first_day))
		}
		_ => None,
	};

	// The month on the left; on the right a month back, today, and a month
	// forward. The dot picks today just as tapping its cell would.
	let title = row![
		text(calendar::month_heading(month))
			.size(metrics.label() + 1.0)
			.font(Font {
				weight: Weight::Bold,
				..Font::DEFAULT
			})
			.width(Fill),
		row![
			step_button(
				crate::ui::step_icon::Step::Back,
				Message::Calendar(CalendarMessage::CalendarMonthShift(picker, -1)),
				metrics.icon_button(),
			),
			step_button(
				crate::ui::step_icon::Step::Today,
				Message::Calendar(CalendarMessage::CalendarMonthDayPicked(picker, today)),
				metrics.icon_button(),
			),
			step_button(
				crate::ui::step_icon::Step::Forward,
				Message::Calendar(CalendarMessage::CalendarMonthShift(picker, 1)),
				metrics.icon_button(),
			),
		]
		.spacing(2),
	]
	.spacing(metrics.spacing)
	.align_y(Alignment::Center);

	let weekdays = row(first_day.short_labels().map(|label| {
		text(label)
			.size(metrics.label() - 1.0)
			.font(Font {
				weight: Weight::Bold,
				..Font::DEFAULT
			})
			.width(Fill)
			.center()
			.style(text::secondary)
			.into()
	}))
	.spacing(PICKER_CELL_GAP)
	.width(Fill);

	let days = calendar::month_grid(month, first_day);
	let mut weeks: Vec<Element<'a, Message>> = Vec::new();
	for week in days.chunks(7) {
		let cells: Vec<Element<'a, Message>> = week
			.iter()
			.map(|&date| {
				day_cell(
					date,
					month,
					selected,
					today,
					preview.as_deref(),
					picker,
					metrics,
				)
			})
			.collect();
		weeks.push(row(cells).spacing(PICKER_CELL_GAP).width(Fill).into());
	}

	let mut grid: Element<'a, Message> = column(weeks).spacing(PICKER_CELL_GAP).width(Fill).into();
	if preview.is_some() {
		// Pointing at the weekday labels, the title or off the card goes
		// back to the range in view.
		grid = mouse_area(grid)
			.on_exit(Message::Calendar(CalendarMessage::WeekHover(None)))
			.into();
	}
	let panel = column![title, weekdays, grid]
		.spacing(metrics.spacing)
		.width(Fill);

	let width = PICKER_CELL_WIDTH * 7.0 + PICKER_CELL_GAP * 6.0 + metrics.padding * 2.0;
	let card = container(panel)
		.padding(metrics.padding)
		.width(width.min(metrics.size.width - metrics.padding * 2.0))
		.style(crate::ui::controls::surface);

	let aligned = column![
		// Keep the header row tappable; the sheet starts below it.
		iced::widget::Space::new().height(header_offset(state, metrics)),
		container(iced::widget::opaque(card))
			.padding(metrics.padding)
			.width(Fill),
	]
	.width(Fill);

	stack![dismiss, aligned].into()
}

/// One day in the month grid. The selected day is filled, today is outlined,
/// and days from the neighbouring months are dimmed.
pub(super) fn day_cell<'a>(
	date: NaiveDate,
	month: NaiveDate,
	selected: NaiveDate,
	today: NaiveDate,
	preview: Option<&[NaiveDate]>,
	picker: MonthPicker,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let in_month = date.month() == month.month() && date.year() == month.year();
	let is_selected = date == selected;
	let is_today = date == today;
	let in_preview = preview.is_some_and(|days| days.contains(&date));
	let mut holidays = holidays::on(date);
	let holiday = holidays.next();
	let label = text(date.day().to_string())
		.size(metrics.label())
		.center()
		.width(Fill);
	let content: Element<'_, Message> = if let Some(holiday) = holiday {
		let icon = svg(svg::Handle::from_memory(holiday.svg.as_bytes()))
			.width(26)
			.height(26)
			.opacity(if is_selected {
				0.27_f32
			} else if in_month {
				0.32
			} else {
				0.21
			})
			.style(move |theme, _| svg::Style {
				color: Some(if is_selected {
					crate::ui::controls::primary(theme, button::Status::Active).text_color
				} else {
					holiday.color
				}),
			});
		stack![label.height(Fill)]
			.push_under(container(icon).center_x(Fill).center_y(Fill))
			.into()
	} else {
		label.into()
	};

	let cell = button(content)
		.width(Fill)
		.height(32)
		.padding(0)
		.on_press(Message::Calendar(CalendarMessage::CalendarMonthDayPicked(
			picker, date,
		)))
		.style(move |theme, status| {
			if is_selected {
				crate::ui::controls::primary(theme, status)
			} else if in_preview {
				crate::ui::controls::secondary(theme, status)
			} else {
				let mut style = crate::ui::controls::ghost(theme, status);
				if is_today {
					style.border = iced::Border {
						color: theme.palette().primary,
						width: 1.0,
						radius: crate::ui::controls::RADIUS_SMALL.into(),
					};
				}
				if !in_month {
					style.text_color = style.text_color.scale_alpha(0.4);
				}
				style
			}
		});
	let cell: Element<'_, Message> = if let Some(holiday) = holiday {
		let details = column(std::iter::once(holiday).chain(holidays).map(|holiday| {
			column![
				text(holiday.name).size(metrics.label()).font(Font {
					weight: Weight::Bold,
					..Font::DEFAULT
				}),
				text(holiday.category)
					.size(metrics.label() - 2.0)
					.color(Color::from_rgb8(0xe0, 0xdb, 0xd3)),
			]
			.spacing(2)
			.into()
		}))
		.spacing(6)
		.max_width(220);
		tooltip(cell, details, tooltip::Position::Top)
			.gap(6)
			.padding(8)
			.style(|theme| container::Style {
				background: Some(Color::from_rgb8(0x30, 0x2d, 0x29).into()),
				text_color: Some(Color::WHITE),
				..crate::ui::controls::surface(theme)
			})
			.into()
	} else {
		cell.into()
	};
	if preview.is_some() {
		// Leaving a cell keeps its range: the gaps between cells are not a
		// place to point at. Leaving the grid as a whole clears it.
		mouse_area(cell)
			.on_enter(Message::Calendar(CalendarMessage::WeekHover(Some(date))))
			.into()
	} else {
		cell
	}
}

/// The app-specific kind of an item ("Habit", "Task", …) and the color
/// configured for that kind, or for an event on another calendar, that
/// calendar's name and the event's color.
pub(crate) fn event_kind(state: &State, event: &Event) -> (String, Color) {
	let settings = &state.config.calendar;
	let calendars = &state.calendar.calendars;
	event
		.kind(settings, calendars)
		.chip(event, settings, calendars)
}

/// A small pill naming an item's kind, in that kind's configured color.
pub(crate) fn kind_chip<'a>(kind: String, color: Color, metrics: &Metrics) -> Element<'a, Message> {
	let ink = on_color(color);
	container(
		text(kind)
			.size(metrics.label() - 1.0)
			.color(ink)
			.wrapping(text::Wrapping::None),
	)
	.padding([2.0, 8.0])
	.style(move |_| container::Style {
		background: Some(color.into()),
		border: iced::Border {
			color: timeparagon_core::theme::EVENT_EDGE,
			width: 1.0,
			radius: 999.0.into(),
		},
		..container::Style::default()
	})
	.into()
}

/// The width of the color dropdown under a kind chip: six swatches and the
/// gaps between them, inside the card's padding.
const COLOR_MENU_WIDTH: f32 = 6.0 * SWATCH_SIZE + 5.0 * SWATCH_GAP + 2.0 * COLOR_MENU_PADDING;
const COLOR_MENU_PADDING: f32 = 12.0;

/// A kind chip that opens `menu`, the item's color controls, below it. It
/// takes the same heavier edge as an event on the grid when pointed at.
/// `toggle` opens and closes the menu; `dismiss` closes it.
pub(crate) fn color_chip<'a>(
	kind: String,
	color: Color,
	open: bool,
	toggle: Message,
	dismiss: Message,
	menu: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let ink = on_color(color);
	let chip = button(
		text(kind)
			.size(metrics.label() - 1.0)
			.color(ink)
			.wrapping(text::Wrapping::None),
	)
	.padding([2.0, 8.0])
	.on_press(toggle)
	.style(move |_, status| {
		let hovered = open || matches!(status, button::Status::Hovered | button::Status::Pressed);
		button::Style {
			background: Some(color.into()),
			text_color: ink,
			border: iced::Border {
				radius: 999.0.into(),
				..event_border(hovered)
			},
			..button::Style::default()
		}
	});
	let card = container(menu)
		.width(Fill)
		.padding(COLOR_MENU_PADDING)
		.style(crate::ui::controls::surface);
	crate::ui::anchored_menu::anchored_dropdown(
		chip,
		iced::widget::opaque(card),
		open,
		dismiss,
		COLOR_MENU_WIDTH,
	)
}

/// An item's title with its kind chip pinned to the top-right, so the chip
/// stays put however many lines the title wraps onto. With `color_menu`, the
/// chip opens it as a dropdown for choosing the item's color. Events with a
/// Google Calendar link also get an "Open in Google Calendar" icon button to
/// the left of the chip.
pub(crate) fn titled<'a>(
	state: &State,
	event: &Event,
	title: impl Into<Element<'a, Message>>,
	color_menu: Option<Element<'a, Message>>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let (kind, color) = event_kind(state, event);
	let chip = match color_menu {
		Some(menu) => color_chip(
			kind,
			color,
			state.color_menu.as_deref() == Some(event.id.as_str()),
			Message::EventEdit(EventEditMessage::ColorMenuToggled(event.id.clone())),
			Message::EventEdit(EventEditMessage::ColorMenuClosed),
			menu,
			metrics,
		),
		None => kind_chip(kind, color, metrics),
	};
	let mut trailing = row![].spacing(6).align_y(Alignment::Center);
	if event.task_ref().is_none() && event.details.sleep.is_none() && !event.details.link.is_empty()
	{
		let link = event.details.link.clone();
		let open_btn = container(
			button(
				container(crate::ui::section_icon::action(
					crate::ui::section_icon::ActionIcon::OpenExternal,
					15.0,
					|theme| theme.extended_palette().secondary.base.color,
				))
				.center_x(Fill)
				.center_y(Fill),
			)
			.width(24.0)
			.height(24.0)
			.padding(0)
			.on_press(Message::OpenEventLink(link))
			.style(crate::ui::controls::ghost),
		)
		.id(iced::widget::Id::new("open-in-google-calendar"));
		let tipped = iced::widget::tooltip(
			open_btn,
			container(text("Open in Google Calendar").size(12))
				.padding([2, 6])
				.style(crate::ui::controls::surface),
			iced::widget::tooltip::Position::Bottom,
		)
		.gap(4);
		trailing = trailing.push(tipped);
	}
	trailing = trailing.push(chip);
	row![container(title).width(Fill), trailing]
		.spacing(8)
		.align_y(Alignment::Start)
		.width(Fill)
		.into()
}

/// An item being created, titled as [`titled`] titles one that exists: its
/// kind chip pinned to the right opens `color_menu`. The chip takes the color
/// chosen so far, `color_input`, before the kind's own.
pub(crate) fn creation_titled<'a>(
	state: &State,
	event: &Event,
	title: impl Into<Element<'a, Message>>,
	color_input: &str,
	color_menu: Element<'a, Message>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let (kind, kind_color) = event_kind(state, event);
	let color = calendar::colors::resolve(color_input).unwrap_or(kind_color);
	let chip = color_chip(
		kind,
		color,
		state.color_menu.as_deref() == Some(event.id.as_str()),
		Message::EventEdit(EventEditMessage::ColorMenuToggled(event.id.clone())),
		Message::EventEdit(EventEditMessage::ColorMenuClosed),
		color_menu,
		metrics,
	);
	row![container(title).width(Fill), chip]
		.spacing(8)
		.align_y(Alignment::Center)
		.width(Fill)
		.into()
}

/// A timed event in a month cell: its start time and title, edged in its
/// color.
fn timed_chip<'a>(state: &State, event: &Event, metrics: &Metrics) -> Element<'a, Message> {
	let hidden = state.calendar.search.hides_details(event);
	let label = if hidden {
		PRIVATE_TITLE.to_owned()
	} else {
		format!(
			"{} {}",
			calendar::time_format::clock(event.start, state.config.appearance.time_format),
			event.title
		)
	};
	let color = if hidden {
		PRIVATE_COLOR
	} else {
		event.display_color(&state.config.calendar, &state.calendar.calendars)
	};
	button(event_label(state, event, label, metrics.label()))
		.width(Fill)
		.padding([3, 4])
		.on_press(Message::Event(EventMessage::EventOpened(event.id.clone())))
		.style(move |theme, status| {
			let mut style = crate::ui::controls::secondary(theme, status);
			style.border = iced::Border {
				color,
				width: 1.0,
				radius: crate::ui::controls::RADIUS_SMALL.into(),
			};
			style
		})
		.into()
}
