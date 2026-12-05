//! The day grid and scrolling it.

use super::*;

pub(super) fn day_grid<'a>(
	state: &'a State,
	metrics: &Metrics,
	now: DateTime<Local>,
) -> Element<'a, Message> {
	grid_card(day_canvas(state, metrics, now, state.calendar.day, false))
}

/// The day grid's scrolling card around `content`, the hours of one day or of
/// several side by side.
fn grid_card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
	let edge = || {
		iced::widget::rule::horizontal(1).style(|theme: &Theme| iced::widget::rule::Style {
			color: crate::ui::controls::edge_color(theme),
			radius: 0.0.into(),
			fill_mode: iced::widget::rule::FillMode::Full,
			snap: true,
		})
	};
	container(iced::widget::column![
		edge(),
		crate::ui::controls::scrollable(content)
			.direction(scrollable::Direction::Vertical(grid_scrollbar()))
			.id(iced::widget::Id::new(DAY_SCROLL))
			.on_scroll(grid_scrolled)
			.height(Fill)
			.width(Fill),
	])
	.height(Fill)
	.width(Fill)
	.style(|theme: &Theme| container::Style {
		border: iced::Border::default(),
		shadow: iced::Shadow::default(),
		..crate::ui::controls::card_surface(theme)
	})
	.into()
}

/// The day view showing several days: the task summary once, then a column
/// per day with its heading and all-day items over its hours, the way the
/// phone shows them.
///
/// Each column is drawn as a week column is, and its messages carry its day
/// the same way, so picking something in another column selects that day
/// without moving the columns.
pub(super) fn multi_day_body<'a>(
	state: &'a State,
	metrics: &Metrics,
	days: Vec<NaiveDate>,
) -> Element<'a, Message> {
	let summary = container(task_summary(state, metrics, &days)).padding([0.0, metrics.padding]);
	let all_day_height = all_day_band_height(state, metrics, &days);
	let metrics = *metrics;
	let columns = responsive(move |size| {
		let now = crate::clock::now();
		let today = calendar::day_at(now, state.config.calendar.day_start_hour());
		// Only the first column labels the hours; the rest share them. Each
		// column gets the same room for events, and the columns keep fixed
		// widths so the headings line up with the hours whether or not the
		// grid's scrollbar is showing.
		let first_gutter = day_gutter(state);
		let gutters = first_gutter + BARE_GUTTER * (days.len() - 1) as f32;
		let events_width = ((size.width - GRID_SCROLLBAR_SPACE - gutters) / days.len() as f32)
			.floor()
			.max(1.0);
		let gutter = |index: usize| {
			if index == 0 {
				first_gutter
			} else {
				BARE_GUTTER
			}
		};
		let width = |index: usize| events_width + gutter(index);
		let day_metrics = Metrics::of(Size::new(events_width, metrics.size.height));
		let dragging = state.timeblocking.dragging.is_some();
		let in_day = |day: NaiveDate, element: Element<'a, Message>| {
			element.map(move |message| {
				Message::Calendar(CalendarMessage::WeekDayAction(day, Box::new(message)))
			})
		};

		let headings = days.iter().enumerate().map(|(index, &day)| {
			let mut heading = text(day.format("%a %b %-d").to_string())
				.size(day_metrics.label())
				.wrapping(text::Wrapping::None)
				.center()
				.width(Fill);
			if day == today {
				heading = heading
					.font(Font {
						weight: Weight::Bold,
						..Font::DEFAULT
					})
					.style(text::primary);
			}
			let all_day = all_day_row_as(state, &day_metrics, day, AllDayRow::Column)
				.unwrap_or_else(|| Space::new().width(Fill).into());
			// The grid starts below the tallest column, so the items only take
			// the room they need. While a task is in the air every column
			// opens the same band, for an even place to drop on a day.
			let all_day = container(all_day).width(Fill);
			let all_day = if dragging {
				all_day.height(Length::Fixed(all_day_height))
			} else {
				all_day.max_height(all_day_height.max(110.0))
			};
			let content = iced::widget::column![heading, all_day].spacing(2);
			// The heading sits over the column's events, not its gutter.
			let content = row![Space::new().width(gutter(index)), content];
			in_day(
				day,
				mouse_area(
					container(content)
						.width(Length::Fixed(width(index)))
						.style(move |theme| drop_zone_style(theme, dragging)),
				)
				.on_release(if dragging {
					Message::TimeBlocking(crate::timeblocking::Action::DropDay)
				} else {
					Message::Ignored
				})
				.into(),
			)
		});
		let grids = days.iter().enumerate().map(|(index, &day)| {
			in_day(
				day,
				container(day_canvas_with_gutter(
					state,
					&day_metrics,
					now,
					day,
					gutter(index),
				))
				.width(Length::Fixed(width(index)))
				.into(),
			)
		});
		let total = events_width * days.len() as f32 + gutters;
		iced::widget::column![
			row(headings).width(Length::Fixed(total)),
			grid_card(row(grids).width(Length::Fixed(total))),
		]
		.spacing(metrics.spacing)
		.height(Fill)
		.width(Fill)
		.into()
	});
	iced::widget::column![summary, columns]
		.spacing(metrics.spacing)
		.height(Fill)
		.width(Fill)
		.into()
}

pub(super) fn day_canvas<'a>(
	state: &'a State,
	metrics: &Metrics,
	now: DateTime<Local>,
	day: NaiveDate,
	weekly: bool,
) -> Element<'a, Message> {
	let gutter = if weekly { 32.0 } else { day_gutter(state) };
	day_canvas_with_gutter(state, metrics, now, day, gutter)
}

/// The room the day view leaves for the hour labels left of its grid.
fn day_gutter(state: &State) -> f32 {
	if state.config.appearance.time_format.is_compact() {
		COMPACT_GUTTER
	} else {
		GUTTER
	}
}

/// A day's grid with `gutter` left of it for the hour labels. A gutter of
/// [`BARE_GUTTER`] has no labels, for a column beside one that has them.
pub(super) fn day_canvas_with_gutter<'a>(
	state: &'a State,
	metrics: &Metrics,
	now: DateTime<Local>,
	day: NaiveDate,
	gutter: f32,
) -> Element<'a, Message> {
	let hour_height = state.calendar.hour_height;

	let offset = state.config.calendar.day_end_minutes();
	let day_start_hour = state.config.calendar.day_start_hour();

	let deadlines = state
		.calendar
		.deadline_markers_on(day, &state.config.calendar);
	let timed: Vec<_> = state
		.calendar
		.timed_events_on(day, &state.config.calendar)
		.into_iter()
		.chain(deadlines.iter().filter(|event| !event.all_day))
		.filter(|event| {
			state
				.calendar
				.search_shows(event, day, &state.config.calendar)
		})
		.collect();
	let spans: Vec<Span> = timed
		.iter()
		.map(|event| {
			let start = minutes_into_day(event.start, day, offset);
			let end = minutes_into_day(event.end, day, offset);
			let (start_min, end_min) = layout::clamp_day(start, end).unwrap_or_else(|| {
				let start = start.clamp(0, DAY_MINUTES);
				(start, (start + 15).min(DAY_MINUTES))
			});
			Span { start_min, end_min }
		})
		.collect();
	let sources = state.calendar.display_sources(&state.config.calendar);
	let priorities: Vec<_> = timed
		.iter()
		.map(|event| {
			sources
				.iter()
				.position(|source| source.id == event.source_id())
				.unwrap_or(usize::MAX)
		})
		.collect();
	let packed = layout::pack_prioritized(&spans, &priorities);

	let mut blocks: Vec<Block> = timed
		.iter()
		.zip(packed.iter())
		.map(|(event, slot)| {
			let hidden = state.calendar.search.hides_details(event);
			let time_block =
				crate::timeblocking::is_block(event, &state.config.calendar) && !hidden;
			let editable = !calendar::deadline::is_marker(event)
				&& !hidden
				&& (!event.is_task() || event.is_calendar_task());
			Block {
				id: event.id.clone(),
				title: if hidden {
					PRIVATE_TITLE.to_owned()
				} else if event.details.sleep.is_some() {
					calendar::sleep::title(event)
				} else if event.is_task() {
					crate::timeblocking::task_label(event)
				} else {
					event.title.clone()
				},
				when: if hidden {
					String::new()
				} else if event.details.sleep.is_some() {
					calendar::sleep::time_label(event, state.config.appearance.time_format)
				} else {
					calendar::time_format::event(event, state.config.appearance.time_format)
				},
				// Packing uses the visible slice; editing needs the entire interval.
				start_min: minutes_into_day(event.start, day, offset),
				end_min: minutes_into_day(event.end, day, offset),
				column: slot.column,
				columns: slot.columns,
				column_span: slot.column_span,
				color: if hidden {
					PRIVATE_COLOR
				} else {
					event.display_color(&state.config.calendar, &state.calendar.calendars)
				},
				editable,
				pending: event.details.sending
					|| state.calendar.pending_time(&event.id).is_some()
					|| state.task_operations.busy.contains_task(&event.id)
					|| (event.is_task() && !state.task_operations.busy.is_empty())
					|| state.habits.completing.contains(&event.id)
					|| state.calendar.reply_pending(event).is_some(),
				invitation: !hidden && state.calendar.shows_invitation(event),
				time_block,
				block_minutes: (!hidden && editable)
					.then(|| crate::timeblocking::minutes_in_block(state, event))
					.flatten(),
				habit: (event.is_habit() && !hidden)
					.then(|| state.habits.habit_of(event))
					.flatten()
					.map(|id| (id.to_owned(), event.start.date_naive())),
				completion: event_completion(state, event),
				sleep_timer: (!hidden)
					.then(|| calendar::sleep::timer(event, now))
					.flatten(),
				note: (!hidden).then(|| newest_note(state, event)).flatten(),
				location: (!hidden)
					.then(|| state.config.travel.location_url(event))
					.flatten(),
				joined: layout::Joined::default(),
				// Planned capacity is independent of standalone task visibility.
				tasks: if time_block {
					crate::timeblocking::tasks_in(
						event,
						&state.calendar.events,
						crate::timeblocking::day_start_hour(state),
					)
					.into_iter()
					.filter(|e| state.calendar.search_shows_in_block(e, event))
					.collect::<Vec<_>>()
					.into_iter()
					.map(|e| {
						if state.calendar.search.hides_details(e) {
							(e.id.clone(), PRIVATE_TITLE.to_owned(), 0)
						} else {
							(
								e.id.clone(),
								crate::timeblocking::task_label(e),
								crate::timeblocking::metadata(e).minutes,
							)
						}
					})
					.collect()
				} else {
					Vec::new()
				},
			}
		})
		.collect();

	// The needle only belongs to the day whose window holds "now".
	let needle = (day == calendar::day_at(now, day_start_hour))
		.then(|| minutes_into_day(now, day, offset).clamp(0, DAY_MINUTES));

	// Alarms sit on the day their time falls in, whichever day is in view
	// when they are set.
	let alarm_marks: Vec<AlarmMark> = state
		.alarms
		.items()
		.iter()
		.filter_map(|alarm| {
			let minutes = minutes_into_day(alarm.at, day, offset);
			(0..=DAY_MINUTES).contains(&minutes).then(|| AlarmMark {
				id: alarm.id,
				minutes,
				label: alarm.needle_label(state.config.appearance.time_format),
			})
		})
		.collect();

	// Trips join up the whole day's events, so they stop making sense once a
	// search has taken some of those events away, and they name the events
	// and places that hidden details are meant to keep out of sight.
	let mut travel = if state.travel.show && !state.calendar.search.is_modified() {
		travel_boxes(state, &blocks, day)
	} else {
		Vec::new()
	};
	join_corners(&spans, &mut blocks, &mut travel, hour_height / 60.0);

	let height = hour_height * 24.0;
	let compact = metrics.breakpoint.is_compact();

	// Empty grid space draws out a new event, unless a card is already open:
	// then a click there is how the card is dismissed.
	let can_create =
		!state.calendar_details_open() && state.calendar.draft.is_none() && !state.alarms.mode;
	let clamp_span = |(start, end): (DateTime<Local>, DateTime<Local>)| {
		let start = minutes_into_day(start, day, offset);
		let end = minutes_into_day(end, day, offset).min(DAY_MINUTES);
		(0..DAY_MINUTES)
			.contains(&start)
			.then_some((start, end.max(start + 1)))
	};
	let draft_selection = state
		.calendar
		.draft
		.as_ref()
		.map(|d| (d.start, d.end))
		.and_then(clamp_span);
	// The range stays marked while the new event is filled in.
	let selection = state
		.calendar
		.edit_draft
		.as_ref()
		.filter(|draft| {
			(draft.id == crate::inbox::NEW_EVENT_ID || draft.id == crate::inbox::ENTRY_EVENT_ID)
				&& !draft.all_day
		})
		.map(|draft| (draft.start, draft.end))
		.and_then(clamp_span);

	// While a task is in the air, show it where letting go would put it.
	let dragged = state
		.timeblocking
		.dragging
		.as_deref()
		.and_then(|id| state.calendar.event(id));
	let drop_preview = crate::ui::drop_preview::timed(state).and_then(|event| {
		let (start_min, end_min) = layout::clamp_day(
			minutes_into_day(event.start, day, offset),
			minutes_into_day(event.end, day, offset),
		)?;
		Some(Block {
			id: event.id.clone(),
			title: crate::timeblocking::task_label(&event),
			when: calendar::time_format::event(&event, state.config.appearance.time_format),
			start_min,
			end_min,
			column: 0,
			columns: 1,
			column_span: 1,
			color: event.display_color(&state.config.calendar, &state.calendar.calendars),
			editable: false,
			pending: false,
			invitation: false,
			tasks: Vec::new(),
			time_block: false,
			block_minutes: None,
			habit: None,
			completion: event_completion(state, &event),
			sleep_timer: None,
			note: None,
			location: None,
			joined: layout::Joined::default(),
		})
	});
	let drop_block = crate::ui::drop_preview::block_or_row(state)
		.and_then(|target| {
			dragged.filter(|task| task.id != target)?;
			let block = blocks.iter().find(|block| {
				block.time_block
					&& (block.id == target || block.tasks.iter().any(|row| row.0 == target))
			})?;
			Some(block.id.clone())
		})
		// A repeating task or habit dragged onto a block is asked about
		// before it goes in, and the block stays marked meanwhile.
		.or_else(|| {
			let pending = state.timeblocking.pending_into.as_ref()?;
			blocks
				.iter()
				.any(|block| block.id == pending.block)
				.then(|| pending.block.clone())
		});

	layered_canvas(DayCanvas {
		time_format: state.config.appearance.time_format,
		blocks,
		travel,
		needle,
		alarms: alarm_marks,
		alarm_mode: state.alarms.mode,
		hour_height,
		gutter,
		compact,
		day_start_hour,
		day,
		can_create,
		draft_open: state.calendar.draft.is_some(),
		draft_selection,
		selection,
		planned_block: state.timeblocking.block.clone(),
		external_drag: state.timeblocking.dragging.is_some(),
		cancel_token: state.drag_cancel,
		drop_preview,
		drop_block,
	})
	.width(Fill)
	.height(Length::Fixed(height))
	.into()
}

/// The note the icon on an event's block opens, when notes are connected to
/// the event: the most recently changed of them. A habit's events share the
/// habit's notes.
pub(super) fn newest_note(state: &State, event: &Event) -> Option<String> {
	let link = crate::notes::target_of(state, event)?;
	let note = state.notes.library.linked(&link).into_iter().next()?;
	Some(note.id.clone())
}

/// Minutes in a day, the height of the grid in minutes.
pub(super) const DAY_MINUTES: i32 = 24 * 60;

/// Minutes from the start of the displayed day.
///
/// The day's window opens at the configured end-of-day hour, so an event at
/// 1am lands at the foot of the day that ends at 3am. The event's own date and
/// time are never touched; only this offset moves. Values outside the window
/// come back negative or past 24h and are clamped away by the caller.
pub(super) fn minutes_into_day(when: DateTime<Local>, day: chrono::NaiveDate, offset: i32) -> i32 {
	let days = (when.date_naive() - day).num_days() as i32;
	days * DAY_MINUTES + calendar::minutes_from_midnight(when) - offset
}

pub(super) const DAY_SCROLL: &str = "cal-day";
pub(super) const WEEK_DAY_SCROLL: &str = "cal-week-day";
pub(super) const WEEK_SCROLL: &str = "cal-week";
/// The grid of the month and two-week views. Only one of them shows at a time.
pub(super) const RANGE_SCROLL: &str = "cal-range";

/// Reports a grid's scroll, so a zoom knows which row is in the middle of it.
pub(super) fn grid_scrolled(viewport: scrollable::Viewport) -> Message {
	Message::Calendar(CalendarMessage::CalendarGridScrolled(
		viewport.absolute_offset().y,
		viewport.bounds().height,
	))
}

pub fn scroll_week_to_start() -> iced::Task<Message> {
	iced::Task::batch([WEEK_SCROLL, RANGE_SCROLL].map(|id| {
		iced::widget::operation::scroll_to(
			iced::widget::Id::new(id),
			iced::widget::operation::AbsoluteOffset { x: 0.0, y: 0.0 },
		)
	}))
}

/// Scrolls the day grid so the needle sits a little below the top, the way
/// Google Calendar opens on "now" rather than the start of the day.
pub fn scroll_to_now(hour_height: f32, day_end_minutes: i32) -> iced::Task<Message> {
	scroll_now(DAY_SCROLL, hour_height, day_end_minutes)
}

/// Scrolls the day grid to a pixel offset from its top.
pub fn scroll_day_to(y: f32) -> iced::Task<Message> {
	iced::widget::operation::scroll_to(
		iced::widget::Id::new(DAY_SCROLL),
		iced::widget::operation::AbsoluteOffset { x: 0.0, y },
	)
}

pub fn scroll_week_to_now(hour_height: f32, day_end_minutes: i32) -> iced::Task<Message> {
	scroll_now(WEEK_DAY_SCROLL, hour_height, day_end_minutes)
}

pub(super) fn scroll_now(
	id: &'static str,
	hour_height: f32,
	day_end_minutes: i32,
) -> iced::Task<Message> {
	let minutes = (calendar::minutes_from_midnight(crate::clock::now()) - day_end_minutes)
		.rem_euclid(DAY_MINUTES);
	let y = ((minutes - 90) as f32 * (hour_height / 60.0)).max(0.0);

	iced::widget::operation::scroll_to(
		iced::widget::Id::new(id),
		iced::widget::operation::AbsoluteOffset { x: 0.0, y },
	)
}

/// Scrolls the grid of a calendar view by a pixel amount.
///
/// Used after a zoom to keep a row still: the grid grows or shrinks around that
/// row, so the scroll follows it by the same delta.
pub fn scroll_by(view: crate::app::CalendarView, delta: f32) -> iced::Task<Message> {
	use crate::app::CalendarView;
	let id = match view {
		CalendarView::Day => DAY_SCROLL,
		CalendarView::Week => WEEK_DAY_SCROLL,
		CalendarView::TwoWeek | CalendarView::Month | CalendarView::Schedule => RANGE_SCROLL,
	};
	iced::widget::operation::scroll_by(
		iced::widget::Id::new(id),
		iced::widget::operation::AbsoluteOffset { x: 0.0, y: delta },
	)
}

/// The scroll adjustment that keeps a row still while the
/// hour height changes from `before` to `after`.
///
/// `anchor` is the row measured from the top of the grid. The grid grows by
/// `after / before`, so that row slides down by `anchor * (ratio - 1)` and the
/// scroll has to follow it by the same amount for it to stay put on screen.
pub fn zoom_scroll_delta(anchor: f32, before: f32, after: f32) -> f32 {
	if !before.is_finite() || !after.is_finite() || before <= 0.0 {
		return 0.0;
	}

	anchor * (after / before - 1.0)
}
