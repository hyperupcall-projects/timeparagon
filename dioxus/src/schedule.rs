//! Phone calendar: a date picker above day grids, a month, or a schedule list.
use chrono::{Datelike, Duration, Months, NaiveDate};
use dioxus::prelude::*;
use timeparagon_core::calendar::first_day::FirstDayOfWeek;
use timeparagon_core::calendar::search::Search;
use timeparagon_core::calendar::time_format::{self, TimeFormat};
use timeparagon_core::calendar::{self, Event, Snapshot};
use timeparagon_core::config::{CalendarSettings, Config};

use crate::{HOUR_HEIGHT, day, plan::PlanView};

fn schedule_dates(
	view: PlanView,
	anchor: NaiveDate,
	count: u8,
	first: FirstDayOfWeek,
) -> Vec<NaiveDate> {
	match view {
		PlanView::Month => calendar::month_grid(anchor, first),
		PlanView::Schedule => calendar::schedule::dates(anchor),
		PlanView::MultiDay => (0..count)
			.map(|offset| anchor + Duration::days(i64::from(offset)))
			.collect(),
	}
}

/// Where the arrows go from `anchor`: a day or a month.
fn step(period: PlanView, anchor: NaiveDate, forward: bool) -> NaiveDate {
	match period {
		PlanView::MultiDay => anchor + Duration::days(if forward { 1 } else { -1 }),
		PlanView::Month | PlanView::Schedule => {
			let month = Months::new(1);
			let moved = if forward {
				anchor.checked_add_months(month)
			} else {
				anchor.checked_sub_months(month)
			};
			moved.unwrap_or(anchor)
		}
	}
}

/// The arrows' names, which say how far they go.
fn step_labels(period: PlanView) -> (&'static str, &'static str) {
	match period {
		PlanView::MultiDay => ("Previous day", "Next day"),
		PlanView::Month | PlanView::Schedule => ("Previous month", "Next month"),
	}
}

fn strip_dates(anchor: NaiveDate, expanded: bool, first: FirstDayOfWeek) -> Vec<NaiveDate> {
	if expanded {
		calendar::month_grid(anchor, first)
	} else {
		let start = first.week_start(anchor);
		(0..7)
			.map(|offset| start + Duration::days(offset))
			.collect()
	}
}

#[component]
pub fn Planner(
	config: Signal<Config>,
	zoom: Signal<f32>,
	settings: CalendarSettings,
	mut view: Signal<PlanView>,
	mut anchor: Signal<NaiveDate>,
	today: NaiveDate,
	mut revision: Signal<u32>,
	time_format: TimeFormat,
	search: Search,
	#[props(default)] header_actions: Option<Element>,
	on_day: EventHandler<NaiveDate>,
	on_open: EventHandler<Event>,
	on_block: EventHandler<Event>,
) -> Element {
	let crate::habits::EventNames(names) = use_context();
	let notes_store = try_use_context::<crate::notes::NotesStore>();
	let mut count = use_signal(|| 3u8);
	let mut expanded = use_signal(|| false);
	let month_open = use_signal(|| false);
	let month_shown = use_signal(|| calendar::first_of_month(*anchor.peek()));
	// Fewer columns can remove the one holding a range being chosen.
	let draft = try_use_context::<crate::calendar_gestures::DraftRange>();
	use_effect(move || {
		count();
		if let Some(crate::calendar_gestures::DraftRange(mut draft)) = draft {
			draft.set(None);
		}
	});
	let selected = anchor();
	let period = view();
	let days_count = count();
	let full_month = period == PlanView::Month;
	let agenda_mode = period == PlanView::Schedule;
	let dates = schedule_dates(period, selected, days_count, settings.first_day_of_week);
	let (loaded, disk_view) =
		crate::calendar_data::use_calendar(dates.clone(), settings.clone(), revision, true);
	// Keep Add and event sheets anchored to the date selected in the strip.
	use_effect(move || {
		on_day.call(anchor());
	});
	// Scroll a newly displayed schedule once, leaving later refreshes alone.
	let mut scrolled_for = use_signal(|| None::<(NaiveDate, PlanView, u8)>);
	use_effect(move || {
		let key = (anchor(), view(), count());
		if matches!(key.1, PlanView::Month | PlanView::Schedule) || scrolled_for() == Some(key) {
			return;
		}
		let ready = loaded.read().as_ref().is_some_and(|result| {
			result
				.as_ref()
				.is_ok_and(|(dates, _)| dates.first() == Some(&key.0))
		});
		if ready {
			spawn(async move {
				if matches!(
					document::eval(crate::SCROLL_SCRIPT).join::<bool>().await,
					Ok(true)
				) {
					scrolled_for.set(Some(key));
				}
			});
		}
	});
	let strip = strip_dates(
		selected,
		expanded() || full_month || agenda_mode,
		settings.first_day_of_week,
	);
	let heading = calendar::month_heading(calendar::first_of_month(selected));
	let (back_label, forward_label) = step_labels(period);
	let raw_snapshot = use_memo(use_reactive!(|dates| loaded
		.read()
		.as_ref()
		.and_then(|result| result.as_ref().ok())
		.filter(|(wanted, _)| *wanted == dates)
		.map(|(_, snapshot)| snapshot.clone())
		.or_else(|| {
			disk_view
				.read()
				.as_ref()
				.filter(|(wanted, _)| *wanted == dates)
				.map(|(_, snapshot)| snapshot.clone())
		})));
	// Cached grids remain interactive while refreshing or offline. Keep the
	// complete snapshot for edits, before narrowing what is drawn to a search.
	let snapshot = use_memo(use_reactive!(|search, settings| {
		raw_snapshot.read().as_ref().map(|snapshot| {
			let mut snapshot = snapshot.clone();
			let names = names.read();
			for event in &mut snapshot.events {
				names.name_event(event);
			}
			day::filter_snapshot(&snapshot, &search, &settings)
		})
	}));
	let error = loaded
		.read()
		.as_ref()
		.and_then(|result| result.as_ref().err())
		.cloned();
	let month_rows = use_memo(use_reactive!(|dates, settings, full_month| {
		snapshot
			.read()
			.as_ref()
			.filter(|_| full_month)
			.map(|snapshot| day::month_previews(snapshot, &dates, &settings))
			.unwrap_or_default()
	}));
	let agenda_days = use_memo(use_reactive!(|dates, settings, agenda_mode| {
		snapshot
			.read()
			.as_ref()
			.filter(|_| agenda_mode)
			.map(|snapshot| day::schedule_agenda(snapshot, &dates, &settings))
			.unwrap_or_default()
	}));
	let snapshot = snapshot.read();
	let month_rows = month_rows.read();
	let shown_count = days_count;

	// The notes connected to events, for the icons on their blocks.
	let notes_read = notes_store.as_ref().map(|store| store.library.read());
	let no_notes = timeparagon_core::notes::Library::default();
	let notes_library = notes_read.as_deref().unwrap_or(&no_notes);
	rsx! {
		section { class: if full_month { "mobile-planner month-mode" } else { "mobile-planner" }, aria_label: "Planning calendar",
			if full_month || agenda_mode {
				div { class: "planner-toolbar",
					button {
						class: "planner-heading",
						aria_label: if agenda_mode { "Jump to date" } else { "Show full month" },
						onclick: move |_| { if agenda_mode { expanded.set(!expanded()); } else { view.set(PlanView::Month); } },
						"{heading} ▾"
					}
					div { class: "spacer" }
					div { class: "step-group", role: "group", aria_label: "Move through the calendar",
						button { class: "btn step", aria_label: "{back_label}", title: "{back_label}",
							onclick: move |_| anchor.set(step(period, anchor(), false)),
							{crate::step_icon(crate::Step::Back)}
						}
						button { class: "btn step", aria_label: "Today", title: "Today",
							onclick: move |_| anchor.set(today),
							{crate::step_icon(crate::Step::Today)}
						}
						button { class: "btn step", aria_label: "{forward_label}", title: "{forward_label}",
							onclick: move |_| anchor.set(step(period, anchor(), true)),
							{crate::step_icon(crate::Step::Forward)}
						}
					}
				}
			} else {
				div { class: "day-header",
					div { class: "day-controls",
						{crate::month_picker(
							calendar::weekday_month_day_label(selected),
							selected,
							dates.clone(),
							dates.contains(&today),
							today,
							settings.first_day_of_week,
							month_open,
							month_shown,
							crate::Pick::Anchor(anchor),
						)}
						div { class: "step-group", role: "group", aria_label: "Move through the calendar",
							button { class: "btn step", aria_label: "{back_label}", title: "{back_label}",
								onclick: move |_| anchor.set(step(period, anchor(), false)),
								{crate::step_icon(crate::Step::Back)}
							}
							button { class: "btn step", aria_label: "Today", title: "Today",
								onclick: move |_| anchor.set(today),
								{crate::step_icon(crate::Step::Today)}
							}
							button { class: "btn step", aria_label: "{forward_label}", title: "{forward_label}",
								onclick: move |_| anchor.set(step(period, anchor(), true)),
								{crate::step_icon(crate::Step::Forward)}
							}
						}
						if let Some(actions) = header_actions {
							{actions}
						}
						select {
							class: "btn planner-days-select",
							aria_label: "Days to show",
							onchange: move |event: FormEvent| {
								if let Ok(number) = event.value().parse::<u8>()
									&& matches!(number, 1..=3)
								{
									count.set(number);
								}
							},
							option { value: "1", selected: days_count == 1, "1 day" }
							option { value: "2", selected: days_count == 2, "2 days" }
							option { value: "3", selected: days_count == 3, "3 days" }
						}
					}
				}
			}
			if !agenda_mode || expanded() {
			div { class: "planner-weekdays",
				for weekday in settings.first_day_of_week.short_labels() {
					span { key: "{weekday}", "{weekday}" }
				}
			}
			div { class: if full_month { "planner-dates full-month" } else { "planner-dates" },
				for date in strip {
					{
						let mut class = String::from("planner-date");
						if date.month() != selected.month() { class.push_str(" outside"); }
						if date == today { class.push_str(" today"); }
						let in_range = !full_month && !agenda_mode && dates.contains(&date);
						if date == selected { class.push_str(" selected"); }
						else if in_range { class.push_str(" in-range"); }
						let preview = month_rows.iter().find(|(day, _)| *day == date).map(|(_, preview)| preview);
						rsx! {
							button {
								key: "{date}", class: "{class}",
								aria_label: date.format("%A, %B %-d, %Y").to_string(),
								aria_pressed: (date == selected || in_range).to_string(),
								aria_current: if date == today { "date" } else { "false" },
								onclick: move |_| {
									anchor.set(date);
									if agenda_mode { expanded.set(false); }
									if full_month { view.set(PlanView::MultiDay); }
								},
								span { class: "planner-number", "{date.day()}" }
								if full_month {
									for row in preview.into_iter().flat_map(|preview| &preview.rows) {
										{
											let color = if search.hides_details(&row.event) { calendar::search::PRIVATE_COLOR } else { row.color };
											rsx! { span { class: "month-preview", style: "border-left-color: {crate::css_color(color)};", "{day::display_title(&row.event, &search)}" } }
										}
									}
									if let Some(preview) = preview.filter(|preview| preview.total > 2) { span { class: "month-more", "+{preview.total - 2} more" } }
								}
							}
						}
					}
				}
			}
			}
			if let Some(message) = error {
				div { class: "planner-message", role: "alert",
					p { "{message}" }
					button { class: "btn", onclick: move |_| revision.set(revision() + 1), "Try again" }
				}
			} else if snapshot.is_none() {
				p { class: "planner-message hint", role: "status", "Loading calendar…" }
			}
			if agenda_mode {
				if snapshot.is_some() {
					ScheduleList { days: agenda_days, format: time_format, search: search.clone(), on_open, anchor }
				}
			}
			if !full_month && !agenda_mode {
				if let Some(context) = raw_snapshot.read().as_ref().map(|snapshot| day::EditContext::new(&config.read(), snapshot)) {
					crate::calendar_gestures::Gestures { context, zoom, on_saved: move |_| revision.set(revision() + 1) }
				}
				if let Some(snapshot) = snapshot.as_ref() {
					{schedule_grid(snapshot, &dates, &settings, crate::Marks { notes: notes_library, habits: &names.read(), places: &config.read().travel.places }, time_format, zoom(), shown_count, on_open, on_block, (!search.is_modified()).then(|| config.read().clone()).as_ref(), &search)}
				}
			}
		}
	}
}

#[allow(clippy::too_many_arguments)]
fn schedule_grid(
	snapshot: &Snapshot,
	dates: &[NaiveDate],
	settings: &CalendarSettings,
	marks: crate::Marks,
	time_format: TimeFormat,
	zoom: f32,
	count: u8,
	on_open: EventHandler<Event>,
	on_block: EventHandler<Event>,
	travel_config: Option<&Config>,
	search: &Search,
) -> Element {
	let models: Vec<_> = dates
		.iter()
		.map(|date| {
			let mut snapshot = snapshot.clone();
			snapshot.day = *date;
			day::build_model(&snapshot, settings)
		})
		.collect();
	// Each day's trips, and the corners where its events and trips meet.
	let days: Vec<_> = models
		.iter()
		.map(|model| {
			let trips = travel_config
				.map_or_else(Vec::new, |config| day::travel_boxes(model, &config.travel));
			let (event_joins, trip_joins) = day::joined_corners(&model.timed, &trips);
			(
				model,
				event_joins,
				trips.into_iter().zip(trip_joins).collect::<Vec<_>>(),
			)
		})
		.collect();
	let height = crate::scaled_px(24.0 * HOUR_HEIGHT);
	let hour_start = settings.day_start_hour();
	rsx! {
		div { class: "planner-schedule", "data-days": "{count}",
			div { class: "planner-column-heads", style: "grid-template-columns:var(--gutter) repeat({count}, minmax(0, 1fr));",
				span { class: "hint planner-all-label", "All day" }
				for model in &models {
					div { class: "planner-column-head",
						span { class: "planner-day-title", "{model.day.format(\"%a %-d\")}" }
						for event in &model.all_day {
							{
								let opened = event.clone();
								let color = day::display_color(event, settings, &model.calendars, search);
								let title = day::display_title(event, search);
								let completable = crate::shows_completion(event, search);
								let task = event.clone();
								let open_task = opened.clone();
								rsx! {
									if completable {
										div { class: "all-day-chip has-check", "data-sending": event.details.sending, style: "{crate::event_colors(color)}",
											button { class: "event-open", r#type: "button", disabled: event.details.sending,
												onclick: move |_| on_open.call(open_task.clone()), "{title}"
											}
											{crate::completion_control(&task)}
										}
									} else {
										button { class: "all-day-chip", "data-sending": event.details.sending, disabled: event.details.sending, style: "{crate::event_colors(color)}",
											onclick: move |_| on_open.call(opened.clone()), "{title}"
										}
									}
								}
							}
						}
					}
				}
			}
			div { class: "timeline-scroll",
				div { class: "timeline planner-timeline", style: "height:{height};grid-template-columns:var(--gutter) repeat({count}, minmax(0, 1fr));",
					div { class: "gutter",
						for row in 0..24u32 {
							span { class: "hour-label", style: "top:calc({crate::scaled_px(row as f32 * HOUR_HEIGHT)} + 2px);",
								"{time_format::hour(day::hour_at(hour_start, row), time_format)}"
							}
						}
					}
					for (index, (model, event_joins, trips)) in days.iter().enumerate() {
						div { key: "{model.day}", class: "grid planner-day-grid", aria_label: model.day.to_string(),
							"data-calendar-day": model.day.to_string(),
							"data-hour-start": model.hour_start,
							"data-clock": crate::calendar_gestures::clock_attr(time_format),
							for row in 0..48 {
								div { class: if row % 2 == 0 { "hour-line" } else { "hour-line half-hour" }, style: "top:{crate::scaled_px(row as f32 * HOUR_HEIGHT / 2.0)};" }
							}
							crate::alarms::AlarmLines { day: model.day, hour_start: model.hour_start }
							for (timed, joined) in model.timed.iter().zip(event_joins) {
								{
									let opened = timed.event.clone();
									let is_block = timed.time_block;
									let is_habit = timed.event.is_habit() && !search.hides_details(&timed.event);
									let edit_habit = timed.event.clone();
									let marked = marks.of(&timed.event, settings, search);
									let completable = !is_block && !is_habit && crate::shows_completion(&timed.event, search);
									let task = timed.event.clone();
									let open_task = opened.clone();
									rsx! {
										if completable {
											div { key: "{timed.event.id}", class: "grid-event has-check", "data-sending": timed.event.details.sending,
												style: "{crate::event_style(timed, *joined, search)}",
												"data-calendar-event": timed.event.id.clone(),
												"data-event-calendar": timed.event.calendar_id.clone(),
												"data-draggable": crate::calendar_gestures::can_drag(&timed.event).to_string(),
												"data-start-min": timed.scheduled_start_min,
												"data-end-min": timed.scheduled_end_min,
												"data-duration": (timed.event.end - timed.event.start).num_minutes(),
												"data-before-start": timed.event.start.timestamp(),
												"data-before-end": timed.event.end.timestamp(),
												title: "{day::display_title(&timed.event, search)}\n{crate::event_when(&timed.event, time_format)}",
												button { class: "event-open", r#type: "button", disabled: timed.event.details.sending,
													onclick: move |_| on_open.call(open_task.clone()),
													{crate::event_label(timed, crate::event_height(timed, zoom), time_format, search, marked)}
												}
												{crate::completion_control(&task)}
											}
										} else {
											button { key: "{timed.event.id}", class: if is_block { "grid-event block" } else if is_habit { "grid-event habit" } else { "grid-event" }, "data-sending": timed.event.details.sending, disabled: timed.event.details.sending,
												style: "{crate::event_style(timed, *joined, search)}",
												"data-calendar-event": timed.event.id.clone(),
												"data-event-calendar": timed.event.calendar_id.clone(),
												"data-draggable": crate::calendar_gestures::can_drag(&timed.event).to_string(),
												"data-start-min": timed.scheduled_start_min,
												"data-end-min": timed.scheduled_end_min,
												"data-duration": (timed.event.end - timed.event.start).num_minutes(),
												"data-before-start": timed.event.start.timestamp(),
												"data-before-end": timed.event.end.timestamp(),
												title: "{day::display_title(&timed.event, search)}\n{crate::event_when(&timed.event, time_format)}",
												onclick: move |_| { if is_block || is_habit { on_block.call(opened.clone()); } else { on_open.call(opened.clone()); } },
												if is_habit {
													div { class: "block-label", onclick: move |event| { event.stop_propagation(); on_open.call(edit_habit.clone()); },
														{crate::event_label(timed, crate::event_height(timed, zoom), time_format, search, marked)}
													}
												} else if is_block {
													div { class: "block-label",
														{crate::event_label(timed, crate::event_height(timed, zoom), time_format, search, marked)}
													}
												} else {
													{crate::event_label(timed, crate::event_height(timed, zoom), time_format, search, marked)}
												}
												if is_block { span { class: "block-plan", "Plan" } }
												if is_habit { span { class: "block-plan", "Record" } }
											}
										}
									}
								}
							}
							for (trip, joined) in trips {
								div { class: "grid-travel", style: "{crate::travel_style(trip, *joined)}", "{trip.label}" }
							}
							if let Some(minutes) = model.now_min {
								div { id: "now-line", class: "now-line", style: "top:{crate::scaled_px(minutes as f32 * HOUR_HEIGHT / 60.0)};", span { class: "now-dot" } }
							}
							if index == 0 {
								div { id: "timeline-anchor", class: "anchor", style: "top:{crate::scaled_px(8.0 * HOUR_HEIGHT)};" }
							}
							crate::alarms::AlarmMarks { day: model.day, hour_start: model.hour_start, time_format }
							crate::alarms::AlarmNeedle { day: model.day, hour_start: model.hour_start, time_format }
						}
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	fn date(year: i32, month: u32, day: u32) -> NaiveDate {
		NaiveDate::from_ymd_opt(year, month, day).unwrap()
	}

	fn preview<const MODE: u8>() -> Element {
		use_context_provider(crate::calendar_data::Loader::default);
		let names = use_signal(timeparagon_core::habits::Library::default);
		use_context_provider(|| crate::habits::EventNames(names));
		let changes = use_signal(|| 0);
		use_context_provider(|| crate::calendar_data::Changes(changes));
		let day = date(2026, 11, 8);
		let view = use_signal(|| {
			if MODE == 0 {
				PlanView::Month
			} else {
				PlanView::MultiDay
			}
		});
		let anchor = use_signal(move || day);
		let revision = use_signal(|| 0);
		let zoom = use_signal(|| 1.0f32);
		let config = use_signal(Config::default);
		rsx! { Planner {
			config, zoom, settings: CalendarSettings::default(), view, anchor, today: day,
			revision, time_format: TimeFormat::TwelveHour, search: Search::default(),
			on_day: |_| {}, on_open: |_| {}, on_block: |_| {},
		} }
	}

	#[test]
	fn calendar_controls_and_full_month_render_without_calendar_data() {
		for (mode, app) in [
			("month", preview::<0> as fn() -> Element),
			("multi", preview::<1>),
		] {
			let mut dom = VirtualDom::new(app);
			dom.rebuild_in_place();
			let html = dioxus_ssr::render(&dom);
			if mode == "month" {
				assert!(html.contains("Previous month"));
				assert!(html.contains("Next month"));
			} else {
				assert!(html.contains("Sun, Nov 8"));
				assert!(html.contains("Previous day"));
				assert!(html.contains("Next day"));
			}
			assert!(html.contains("Sunday, November 8, 2026"));
			if mode == "month" {
				assert!(html.contains("November 1, 2026"));
				assert!(html.contains("November 30, 2026"));
				assert!(!html.contains("Expand to month"));
			} else {
				assert!(html.contains("1 day"));
				assert!(html.contains("2 days"));
				assert!(html.contains("3 days"));
				assert!(!html.contains("Expand month"));
				assert!(!html.contains(">Month<"));
			}
			if let Ok(directory) = std::env::var("TIMEPARAGON_PLANNER_PREVIEW_DIR") {
				let day = date(2026, 11, 8);
				let snapshot = Snapshot {
					revision: 0,
					calendars: vec![],
					events: vec![],
					day,
					fetched_at: timeparagon_core::clock::now(),
					notice: None,
				};
				let settings = CalendarSettings::default();
				let dates = schedule_dates(PlanView::MultiDay, day, 3, settings.first_day_of_week);
				let mut grid_dom =
					VirtualDom::new_with_props(grid_preview, (snapshot, dates, settings));
				grid_dom.rebuild_in_place();
				let grid = dioxus_ssr::render(&grid_dom);
				let html = if mode == "multi" {
					html.replace("</section>", &format!("{grid}</section>"))
				} else {
					html
				};
				let page = format!(
					"<!doctype html><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style><div class=\"app\">{html}</div>",
					crate::style::STYLESHEET.as_str()
				);
				std::fs::write(format!("{directory}/{mode}.html"), page).unwrap();
			}
		}
	}

	#[test]
	fn clock_state_changes_only_at_an_event_boundary_or_midnight() {
		let mut snapshot = calendar::sample_snapshot();
		snapshot.events.truncate(1);
		let event = &mut snapshot.events[0];
		event.all_day = false;
		event.start = calendar::at_clock(snapshot.day, 10, 0);
		event.end = calendar::at_clock(snapshot.day, 11, 0);
		let rows = vec![day::AgendaRow {
			event: event.clone(),
			time: String::new(),
			color: event.color,
		}];
		let now = calendar::at_clock(snapshot.day, 9, 0);
		assert!(
			schedule_time(snapshot.day, &rows, now)
				== schedule_time(snapshot.day, &rows, now + Duration::seconds(30))
		);
		assert!(
			schedule_time(snapshot.day, &rows, now)
				!= schedule_time(snapshot.day, &rows, event.start)
		);
		assert!(
			schedule_time(snapshot.day, &rows, event.start)
				!= schedule_time(snapshot.day, &rows, event.end)
		);
		assert!(
			schedule_time(snapshot.day, &rows, event.end)
				!= schedule_time(snapshot.day, &rows, now + Duration::days(1))
		);
	}

	#[derive(Props, Clone, PartialEq)]
	struct ClockHarnessProps {
		clock: std::rc::Rc<std::cell::Cell<Option<Signal<chrono::DateTime<chrono::Local>>>>>,
	}

	fn clock_harness(props: ClockHarnessProps) -> Element {
		let date = date(2026, 11, 8);
		let clock = use_signal(move || calendar::at_clock(date, 9, 0));
		props.clock.set(Some(clock));
		let anchor = use_signal(move || date);
		let rows = use_hook(move || {
			let mut event = calendar::sample_snapshot().events.remove(0);
			event.title = "Clock test meeting".into();
			event.all_day = false;
			event.start = calendar::at_clock(date, 10, 0);
			event.end = calendar::at_clock(date, 11, 0);
			vec![day::AgendaRow {
				color: event.color,
				event,
				time: String::new(),
			}]
		});
		rsx! { ScheduleDay { date, rows, clock, format: TimeFormat::TwentyFourHour, search: Search::default(), on_open: |_| {}, anchor } }
	}

	#[test]
	fn schedule_day_keeps_rows_until_the_clock_crosses_their_boundary() {
		let clock = std::rc::Rc::new(std::cell::Cell::new(None));
		let mut dom = VirtualDom::new_with_props(
			clock_harness,
			ClockHarnessProps {
				clock: clock.clone(),
			},
		);
		dom.rebuild_in_place();
		let before = dioxus_ssr::render(&dom);
		assert!(before.contains("Clock test meeting"));
		assert!(!before.contains("schedule-row past"));
		let mut signal = clock.get().unwrap();
		dom.in_runtime(|| signal.set(signal() + Duration::seconds(30)));
		dom.render_immediate_to_vec();
		assert_eq!(dioxus_ssr::render(&dom), before);
		dom.in_runtime(|| signal.set(calendar::at_clock(date(2026, 11, 8), 11, 0)));
		dom.render_immediate_to_vec();
		assert!(dioxus_ssr::render(&dom).contains("schedule-row past"));
	}

	fn grid_preview(
		(snapshot, dates, settings): (Snapshot, Vec<NaiveDate>, CalendarSettings),
	) -> Element {
		schedule_grid(
			&snapshot,
			&dates,
			&settings,
			crate::Marks {
				notes: &Default::default(),
				habits: &Default::default(),
				places: &[],
			},
			TimeFormat::TwelveHour,
			1.0,
			dates.len() as u8,
			EventHandler::new(|_| {}),
			EventHandler::new(|_| {}),
			None,
			&Search::default(),
		)
	}

	#[test]
	fn shared_grid_places_events_in_their_own_days_and_clips_overnight_events() {
		use chrono::{Local, TimeZone};
		let first = date(2026, 11, 8);
		let at = |day: NaiveDate, hour| {
			Local
				.from_local_datetime(&day.and_hms_opt(hour, 0, 0).unwrap())
				.single()
				.unwrap()
		};
		let event = |title: &str, start, end, all_day| Event {
			id: title.into(),
			calendar_id: "work".into(),
			title: title.into(),
			start,
			end,
			all_day,
			color: calendar::colors::DEFAULT_EVENT,
			completed: false,
			details: calendar::Details::default(),
		};
		let second = first + Duration::days(1);
		let third = second + Duration::days(1);
		let snapshot = Snapshot {
			revision: 0,
			calendars: vec![calendar::Calendar {
				id: "work".into(),
				name: "Work".into(),
				color: calendar::colors::DEFAULT_EVENT,
				primary: false,
				selected_by_google: true,
			}],
			events: vec![
				event("Sunday meeting", at(first, 9), at(first, 10), false),
				event("Monday meeting", at(second, 9), at(second, 10), false),
				event("Overnight", at(first, 23), at(second, 1), false),
				event("Sunday holiday", at(first, 0), at(second, 0), true),
				event("Monday holiday", at(second, 0), at(third, 0), true),
				event("Two-day holiday", at(first, 0), at(third, 0), true),
				event(
					"Tuesday holiday",
					at(third, 0),
					at(third + Duration::days(1), 0),
					true,
				),
			],
			day: first,
			fetched_at: at(first, 12),
			notice: None,
		};
		let mut dom = VirtualDom::new_with_props(
			grid_preview,
			(
				snapshot,
				vec![first, second, third],
				CalendarSettings::default(),
			),
		);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let heads = html
			.split("class=\"planner-column-head\"")
			.skip(1)
			.collect::<Vec<_>>();
		assert_eq!(heads.len(), 3);
		for (head, expected, absent) in [
			(
				heads[0],
				vec!["Sunday holiday", "Two-day holiday"],
				vec!["Monday holiday", "Tuesday holiday"],
			),
			(
				heads[1],
				vec!["Monday holiday", "Two-day holiday"],
				vec!["Sunday holiday", "Tuesday holiday"],
			),
			(
				heads[2].split("class=\"timeline-scroll\"").next().unwrap(),
				vec!["Tuesday holiday"],
				vec!["Sunday holiday", "Monday holiday", "Two-day holiday"],
			),
		] {
			for title in expected {
				assert!(head.contains(title), "{title} missing from its column");
			}
			for title in absent {
				assert!(!head.contains(title), "{title} repeated in another column");
			}
		}
		assert_eq!(html.matches("class=\"gutter\"").count(), 1);
		let sunday = html
			.split("aria-label=\"2026-11-08\"")
			.nth(1)
			.unwrap()
			.split("aria-label=\"2026-11-09\"")
			.next()
			.unwrap();
		let monday = html
			.split("aria-label=\"2026-11-09\"")
			.nth(1)
			.unwrap()
			.split("aria-label=\"2026-11-10\"")
			.next()
			.unwrap();
		let tuesday = html.split("aria-label=\"2026-11-10\"").nth(1).unwrap();
		assert!(sunday.contains("Sunday meeting") && sunday.contains("Overnight"));
		assert!(!sunday.contains("Monday meeting"));
		assert!(monday.contains("Monday meeting") && monday.contains("Overnight"));
		assert!(!monday.contains("Sunday meeting"));
		assert!(!tuesday.contains("meeting") && !tuesday.contains("Overnight"));
	}

	#[test]
	fn schedule_list_renders_all_day_first_with_overnight_rows_and_current_time() {
		fn app() -> Element {
			use chrono::{Local, TimeZone};
			let first = date(2026, 11, 8);
			let second = date(2026, 11, 9);
			let at = |day: NaiveDate, hour| {
				Local
					.from_local_datetime(&day.and_hms_opt(hour, 0, 0).unwrap())
					.single()
					.unwrap()
			};
			let event = |title: &str, start, end, all_day| Event {
				id: title.into(),
				calendar_id: "work".into(),
				title: title.into(),
				start,
				end,
				all_day,
				color: calendar::colors::DEFAULT_EVENT,
				completed: false,
				details: calendar::Details::default(),
			};
			let snapshot = Snapshot {
				revision: 0,
				calendars: vec![],
				events: vec![
					event("Evening work", at(first, 18), at(first, 19), false),
					event("All-day work", at(first, 0), at(second, 0), true),
					event("Morning work", at(first, 9), at(first, 10), false),
					event("Sleep", at(first, 22), at(second, 6), false),
				],
				day: first,
				fetched_at: at(first, 12),
				notice: None,
			};
			let anchor = use_signal(move || first);
			schedule_list(
				&snapshot,
				&[first, second],
				&CalendarSettings::default(),
				TimeFormat::TwentyFourHour,
				&Search::default(),
				at(first, 12),
				EventHandler::new(|_| {}),
				anchor,
			)
		}
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert!(html.find("All-day work").unwrap() < html.find("Morning work").unwrap());
		assert!(html.find("Morning work").unwrap() < html.find("Current time").unwrap());
		assert!(html.find("Current time").unwrap() < html.find("Evening work").unwrap());
		assert!(html.contains("Sleep (Day 1/2)"));
		assert!(html.contains("Sleep (Day 2/2)"));
		assert!(html.contains("schedule-row past"));
		assert!(html.contains("22:00 – 06:00"));
	}

	#[test]
	fn strip_keeps_selection_for_every_week_start() {
		for first in FirstDayOfWeek::ALL {
			for offset in 0..40 {
				let selected = date(2026, 10, 25) + Duration::days(offset);
				let week = strip_dates(selected, false, first);
				let month = strip_dates(selected, true, first);
				assert_eq!(week.len(), 7);
				assert_eq!(week[0], first.week_start(selected));
				assert!(week.contains(&selected));
				assert!(month.contains(&selected));
				assert_eq!(month.len() % 7, 0);
				assert!(week.iter().all(|day| month.contains(day)));
			}
		}
	}

	#[test]
	fn multi_day_selection_continues_across_month_and_year() {
		let first = CalendarSettings::default().first_day_of_week;
		let anchor = date(2026, 12, 31);
		assert_eq!(
			schedule_dates(PlanView::MultiDay, anchor, 1, first),
			vec![anchor]
		);
		assert_eq!(
			schedule_dates(PlanView::MultiDay, anchor, 2, first),
			vec![anchor, date(2027, 1, 1)]
		);
		assert_eq!(
			schedule_dates(PlanView::MultiDay, anchor, 3, first),
			vec![anchor, date(2027, 1, 1), date(2027, 1, 2)]
		);
		let month = schedule_dates(PlanView::Month, anchor, 3, first);
		assert!(month.contains(&date(2026, 12, 1)));
		assert!(month.contains(&date(2026, 12, 31)));
	}
}

/// Only this small clock-dependent state changes while the user reads a
/// schedule. Unchanged days do not recreate their rows on a clock tick.
#[derive(Clone, PartialEq)]
struct ScheduleTime {
	today: bool,
	needle: Option<usize>,
	past: Vec<bool>,
}

fn schedule_time(
	date: NaiveDate,
	rows: &[day::AgendaRow],
	now: chrono::DateTime<chrono::Local>,
) -> ScheduleTime {
	let today = date == now.date_naive();
	ScheduleTime {
		today,
		needle: today.then(|| {
			rows.iter()
				.position(|row| !row.event.all_day && row.event.start > now)
				.unwrap_or(rows.len())
		}),
		past: rows
			.iter()
			.map(|row| !row.event.all_day && row.event.end <= now)
			.collect(),
	}
}

#[component]
fn ScheduleList(
	days: Memo<Vec<(NaiveDate, Vec<day::AgendaRow>)>>,
	format: TimeFormat,
	search: Search,
	on_open: EventHandler<Event>,
	anchor: Signal<NaiveDate>,
) -> Element {
	let mut clock = use_signal(chrono::Local::now);
	use_future(move || async move {
		loop {
			tokio::time::sleep(std::time::Duration::from_secs(30)).await;
			clock.set(chrono::Local::now());
		}
	});
	let days = days.read();
	rsx! {
		div { key: "{days.first().map(|(date, _)| date):?}", class: "schedule-list", aria_label: "Schedule",
			for (date, rows) in days.iter() {
				ScheduleDay { key: "{date}", date: *date, rows: rows.clone(), clock, format, search: search.clone(), on_open, anchor }
			}
		}
	}
}

#[component]
fn ScheduleDay(
	date: NaiveDate,
	rows: Vec<day::AgendaRow>,
	clock: Signal<chrono::DateTime<chrono::Local>>,
	format: TimeFormat,
	search: Search,
	on_open: EventHandler<Event>,
	anchor: Signal<NaiveDate>,
) -> Element {
	let time = use_memo(use_reactive!(|date, rows| schedule_time(
		date,
		&rows,
		clock()
	)));
	schedule_day(date, &rows, format, &search, &time.read(), on_open, anchor)
}

#[allow(clippy::too_many_arguments)]
fn schedule_day(
	date: NaiveDate,
	rows: &[day::AgendaRow],
	format: TimeFormat,
	search: &Search,
	time: &ScheduleTime,
	on_open: EventHandler<Event>,
	mut anchor: Signal<NaiveDate>,
) -> Element {
	let needle = time.needle;
	rsx! {
		section { key: "{date}", class: "schedule-day",
			button {
				class: if time.today { "schedule-date today" } else { "schedule-date" },
				aria_label: date.format("%A, %B %-d, %Y").to_string(),
				onclick: move |_| anchor.set(date),
				span { class: "schedule-day-number", {date.format("%-d").to_string()} }
				span { {date.format("%b, %a").to_string()} }
			}
			div { class: "schedule-rows",
				if rows.is_empty() { p { class: "schedule-empty hint", "No events" } }
				for (index, row) in rows.iter().enumerate() {
					{
						let event = row.event.clone();
						let hidden = search.hides_details(&event);
						let title = if hidden { calendar::search::PRIVATE_TITLE.into() } else { calendar::schedule::title(&event, date) };
						let dot = crate::css_color(if hidden { calendar::search::PRIVATE_COLOR } else { row.color });
						let past = time.past[index];
						let label = calendar::schedule::time_label(&event, format);
						let completable = crate::shows_completion(&event, search);
						let opened = event.clone();
						let task = event.clone();
						let entry_id = event.id.clone();
						let sending = event.details.sending;
						rsx! {
							div { key: "{entry_id}", class: "schedule-entry", "data-sending": sending,
								if needle == Some(index) { div { class: "schedule-now", role: "separator", aria_label: "Current time" } }
								if completable {
									div { class: "schedule-line",
										button {
											class: if past { "schedule-row past" } else { "schedule-row" },
											onclick: move |_| on_open.call(opened.clone()),
											span { class: "schedule-dot", style: "background:{dot}" }
											span { class: "schedule-time", "{label}" }
											span { class: "schedule-title", "{title}" }
										}
										{crate::completion_control(&task)}
									}
								} else {
									button {
										class: if past { "schedule-row past" } else { "schedule-row" },
										onclick: move |_| on_open.call(event.clone()),
										span { class: "schedule-dot", style: "background:{dot}" }
										span { class: "schedule-time", "{label}" }
										span { class: "schedule-title", "{title}" }
									}
								}
							}
						}
					}
				}
				if needle == Some(rows.len()) { div { class: "schedule-now", role: "separator", aria_label: "Current time" } }
			}
		}
	}
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn schedule_list(
	snapshot: &Snapshot,
	dates: &[NaiveDate],
	settings: &CalendarSettings,
	format: TimeFormat,
	search: &Search,
	now: chrono::DateTime<chrono::Local>,
	on_open: EventHandler<Event>,
	anchor: Signal<NaiveDate>,
) -> Element {
	let days = day::schedule_agenda(snapshot, dates, settings);
	rsx! {
		div { class: "schedule-list", aria_label: "Schedule",
			for (date, rows) in days {
				{schedule_day(date, &rows, format, search, &schedule_time(date, &rows, now), on_open, anchor)}
			}
		}
	}
}
