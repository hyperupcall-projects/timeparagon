//! Adding things: a task with the quick-add keywords, an event, a time block,
//! or a night's sleep.

use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use dioxus::prelude::*;
use timeparagon_core::calendar::all_day::Mode;
use timeparagon_core::calendar::time_format::TimeFormat;
use timeparagon_core::calendar::{self, Calendar, Details, Event, sleep};
use timeparagon_core::config::{CalendarSettings, ProjectsSettings};
use timeparagon_core::task_input::{self, Value};
use timeparagon_core::timeblocking as tb;

use crate::ai_input::{self, Capture, TaskDraft};
use crate::calendar_gestures::TimeRange;
use crate::day::{self, NewEvent};
use crate::editor::{DescriptionField, Field, FormSection, LabelsField, ProjectsField, worker};
use crate::time_span::{AllDay, DateChip, Length, TimeChip, TimeSpan};
use serde_json::json;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
	Task,
	Event,
	Block,
	Sleep,
}

/// When a new event starts by default: the next hour today, or 9 on another day.
fn default_times(day: NaiveDate, today: NaiveDate, now_hour: u32) -> (String, String) {
	let hour = if day == today {
		(now_hour + 1).min(22)
	} else {
		9
	};
	(format!("{hour:02}:00"), format!("{:02}:00", hour + 1))
}

/// A night ending on `day`, starting from the weekly schedule: (start date,
/// wake-up date, bedtime, wake-up).
fn sleep_defaults(day: NaiveDate, settings: &CalendarSettings) -> (String, String, String, String) {
	let mut schedule = settings.sleep_schedule;
	schedule[day.weekday().num_days_from_monday() as usize] = sleep::times_for(settings, day);
	let (start, end) = sleep::plan(day, &schedule);
	(
		start.date_naive().to_string(),
		end.date_naive().to_string(),
		start.format("%H:%M").to_string(),
		end.format("%H:%M").to_string(),
	)
}

/// `date` (`YYYY-MM-DD`) at `time` (`HH:MM`), when both read.
fn date_time(date: &str, time: &str) -> Option<NaiveDateTime> {
	let day = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok()?;
	let (hour, minute) = calendar::parse_clock(time)?;
	day.and_hms_opt(hour, minute, 0)
}

/// A typed deadline's day and, when it has one, its time.
fn deadline_parts(deadline: &str) -> (String, String) {
	let mut parts = deadline.trim().splitn(2, char::is_whitespace);
	let day = parts.next().unwrap_or_default().to_owned();
	let time = parts.next().unwrap_or_default().trim().to_owned();
	(day, time)
}

/// The deadline text for a day and an optional time. No day means none.
fn deadline_text(day: &str, time: &str) -> String {
	match (day.trim(), time.trim()) {
		("", _) => String::new(),
		(day, "") => day.to_owned(),
		(day, time) => format!("{day} {time}"),
	}
}

/// A task chosen for a time on the grid is due then, for that long.
fn task_in_range(range: TimeRange) -> TaskDraft {
	let mut task = TaskDraft {
		due: range.start.date().to_string(),
		due_time: range.start.format("%H:%M").to_string(),
		..TaskDraft::default()
	};
	task.metadata.minutes = range.minutes();
	task
}

/// Records a night typed in by hand. Blocking: callers run it on a worker.
fn create_sleep(new: &NewEvent, settings: &CalendarSettings) -> Result<(), String> {
	let (start, end) = NewEvent {
		title: "Sleep".to_owned(),
		..new.clone()
	}
	.range()?;
	let event = Event {
		id: sleep::NEW_ID.into(),
		calendar_id: settings.app_calendar.clone().unwrap_or_default(),
		title: "Sleep".into(),
		start,
		end,
		all_day: false,
		color: sleep::COLOR,
		completed: false,
		details: Details {
			sleep: Some(sleep::Record {
				automatic: false,
				estimated_start: false,
				estimated_end: false,
				..sleep::Record::planned(end.date_naive())
			}),
			..Default::default()
		},
	};
	sleep::save(settings, event, true).map(|_| ())
}

/// What a recognized keyword will set, in words.
fn token_label(value: &Value, projects: &ProjectsSettings) -> String {
	match value {
		Value::Due(day) => format!("Due {}", day.format("%b %-d")),
		Value::Deadline(day) => format!("Deadline {}", day.format("%b %-d")),
		Value::Label(label) => format!("Label {label}"),
		Value::Project(id) => format!(
			"Project {}",
			projects
				.get(*id)
				.map_or("?", |project| project.name.as_str())
		),
		Value::Priority(priority) => format!("Priority {priority:?}"),
		Value::Minutes(minutes) => format!("Estimate {}", day::duration_label(*minutes)),
	}
}

#[component]
pub fn CreateSheet(
	settings: CalendarSettings,
	#[props(default)] models: timeparagon_core::ai_input::Settings,
	projects: ProjectsSettings,
	calendars: Vec<Calendar>,
	default_calendar: Option<String>,
	day: NaiveDate,
	/// The time already chosen on the grid, which every kind starts from.
	#[props(default)]
	range: Option<TimeRange>,
	/// Manual entry shows the type tabs. Anything else opens the multimedia menu.
	#[props(default)]
	capture: Capture,
	/// What is loaded, from which label suggestions are drawn.
	#[props(default)]
	events: Vec<Event>,
	#[props(default = TimeFormat::TwentyFourHour)] time_format: TimeFormat,
	on_created: EventHandler<()>,
	on_close: EventHandler<()>,
) -> Element {
	let today = day::today(&settings);
	let (start, end) = range.map_or_else(
		|| default_times(day, today, timeparagon_core::clock::now().hour()),
		|range| {
			(
				range.start.format("%H:%M").to_string(),
				range.end.format("%H:%M").to_string(),
			)
		},
	);
	let mut kind = use_signal(|| {
		if range.is_some() {
			Kind::Event
		} else {
			Kind::Task
		}
	});
	let mut title = use_signal(String::new);
	let mut description = use_signal(String::new);
	let mut color_input = use_signal(String::new);
	let mut date = use_signal(|| range.map_or(day, |range| range.start.date()).to_string());
	let mut end_date = use_signal(|| range.map_or(day, |range| range.end.date()).to_string());
	let mut all_day = use_signal(|| false);
	let mut combined = use_signal(|| false);
	let mut start = use_signal(move || start);
	let mut end = use_signal(move || end);
	let event_default = default_calendar
		.filter(|id| {
			calendars.iter().any(|calendar| {
				&calendar.id == id
					&& !calendar.is_task_list()
					&& !calendar.is_app_calendar(&settings)
			})
		})
		.or_else(|| {
			calendars
				.iter()
				.find(|calendar| !calendar.is_task_list() && !calendar.is_app_calendar(&settings))
				.map(|calendar| calendar.id.clone())
		});
	let mut calendar_id = use_signal(move || event_default.unwrap_or_default());
	let mut busy = use_signal(|| false);
	let mut error = use_signal(|| None::<String>);
	let ai_active = use_signal(|| false);
	let mut task_details = use_signal(|| range.map(task_in_range).unwrap_or_default());
	let mut proposals = use_signal(Vec::<NewEvent>::new);
	let mut selected = use_signal(|| None::<usize>);
	let capture = use_signal(move || capture);
	let form = EventForm {
		title,
		description,
		date,
		end_date,
		start,
		end,
		all_day,
		combined,
		color_input,
	};
	let mut review = Review {
		proposals,
		selected,
		form,
	};
	let (context_title, context_task) = task_details().merge(&title(), today, &projects);
	let ai_context = json!({"title":context_title,"description":description(),"due":context_task.due,"due_time":context_task.due_time,"deadline":context_task.deadline,"metadata":context_task.metadata,"projects":projects.items,"today":today.to_string()});
	let patch_projects = projects.clone();

	let targets: Vec<Calendar> = calendars
		.into_iter()
		.filter(|calendar| !calendar.is_task_list() && !calendar.is_app_calendar(&settings))
		.collect();
	// The kind chip beside the title, in the color chosen so far or else the
	// kind's own, as an item that exists shows it.
	let chip = {
		use timeparagon_core::calendar::colors;
		let (name, color) = match kind() {
			Kind::Task => ("Task", colors::TASK),
			Kind::Event => (
				"Event",
				targets
					.iter()
					.find(|calendar| calendar.id == calendar_id())
					.map_or(colors::DEFAULT_EVENT, |calendar| calendar.color),
			),
			Kind::Block => ("Time block", settings.time_block_color()),
			Kind::Sleep => ("Sleep", settings.sleep_color()),
		};
		day::Source {
			name: name.to_owned(),
			color: colors::resolve(&color_input()).unwrap_or(color),
		}
	};
	// Read events wait for one to be chosen before anything can be added.
	let awaiting = capture().reads_events() && selected().is_none();
	let tokens: Vec<String> = if kind() == Kind::Task {
		task_input::detect(&title(), today, &projects)
			.iter()
			.map(|token| token_label(&token.value, &projects))
			.collect()
	} else {
		Vec::new()
	};
	// Whether the span has clock times, and how long it lasts when it does.
	let timed = !(kind() == Kind::Event && all_day());
	let span_minutes = date_time(&date(), &start())
		.zip(date_time(&end_date(), &end()))
		.map(|(from, to)| (to - from).num_minutes())
		.filter(|minutes| *minutes > 0);
	// The clocks alone have to place a night within a day.
	let span_longest = (kind() == Kind::Sleep).then_some(24 * 60 - calendar::span::STEP_MINUTES);
	let (start_label, end_label, start_time_label, end_time_label) = if kind() == Kind::Sleep {
		("Bedtime", "Wake-up", "Bedtime", "Wake-up")
	} else {
		("Start", "End", "Start time", "End time")
	};
	let sleep_settings = settings.clone();
	let tab = |label: &'static str, this: Kind| {
		let sleep_settings = sleep_settings.clone();
		rsx! {
			button {
				class: "nav-tab",
				r#type: "button",
				disabled: busy() || ai_active(),
				aria_pressed: (kind() == this).to_string(),
				onclick: move |_| {
					if kind() == Kind::Event { review.stash(); selected.set(None); }
					if this == Kind::Sleep && kind() != Kind::Sleep && range.is_none() {
						let (first, last, bedtime, wakeup) = sleep_defaults(day, &sleep_settings);
						date.set(first);
						end_date.set(last);
						start.set(bedtime);
						end.set(wakeup);
					}
					kind.set(this);
					error.set(None);
				},
				"{label}"
			}
		}
	};

	let submit_projects = projects.clone();
	let submit = move |event: FormEvent| {
		event.prevent_default();
		if busy() || ai_active() || capture().reads_events() && selected().is_none() {
			return;
		}
		let settings = settings.clone();
		let projects = submit_projects.clone();
		// A time block is always timed.
		let chosen_all_day = kind() == Kind::Event && all_day();
		let new = NewEvent {
			color_input: color_input(),
			title: title(),
			description: description(),
			date: date(),
			end_date: end_date(),
			start: start(),
			end: end(),
			all_day: chosen_all_day,
			combined: kind() == Kind::Event && combined(),
		};
		let target = calendar_id();
		let chosen = kind();
		let text = title();
		let (task_title, mut task) = task_details().merge(&text, today, &projects);
		let saving_proposal = if chosen == Kind::Event {
			selected()
		} else {
			None
		};
		busy.set(true);
		error.set(None);
		spawn(async move {
			let result = worker(move || match chosen {
				Kind::Task => {
					task.metadata.color =
						timeparagon_core::calendar::colors::selection(&new.color_input)?;
					task.save(&task_title, &new.description, &settings)
				}
				Kind::Event if target.is_empty() => Err("Choose a calendar".to_owned()),
				Kind::Event => day::create_event(&new, &target),
				Kind::Block => day::create_time_block(&new, &settings),
				Kind::Sleep => create_sleep(&new, &settings),
			})
			.await;
			busy.set(false);
			match result {
				Ok(()) => {
					on_created.call(());
					if let Some(index) = saving_proposal {
						proposals.write().remove(index);
						selected.set(None);
						if !proposals.read().is_empty() {
							review.select(index.min(proposals.read().len() - 1));
							return;
						}
					}
					on_close.call(());
				}
				Err(message) => error.set(Some(message)),
			}
		});
	};

	rsx! {
		div { class: "modal-backdrop editor-backdrop",
			form { class: "modal editor", role: "dialog", aria_label: "Add", onsubmit: submit,
				div { class: "modal-head create-head",
					// How the item is being taken in, as chosen from the footer's New buttons.
					span { class: "capture-heading",
						{capture().icon()}
						span { class: "capture-label", "{capture().label()}" }
					}
					div { class: "modal-titles" }
					button {
						class: "modal-close",
						r#type: "button",
						title: "Close",
						disabled: busy(),
						onclick: move |_| on_close.call(()),
						"×"
					}
				}
				if capture() == Capture::Manual {
					div { class: "sheet-tabs",
						{tab("Task", Kind::Task)}
						{tab("Event", Kind::Event)}
						{tab("Time block", Kind::Block)}
						{tab("Sleep", Kind::Sleep)}
					}
				}
				div { class: "modal-body editor-body",
					if let Some(message) = error() {
						p { class: "editor-error", role: "alert", "{message}" }
					}
					if capture() != Capture::Manual {
						ai_input::Controls {
							settings: models, context: ai_context, capture: capture(), disabled: busy(), active: ai_active,
							on_patch: move |patch: timeparagon_core::ai_input::voice::Patch| {
								let (plain_title, mut draft) = task_details().merge(&title(), today, &patch_projects);
								draft.apply(&patch);
								title.set(patch.title.unwrap_or(plain_title));
								if let Some(value) = patch.description { description.set(value); }
								task_details.set(draft);
							},
							on_events: move |(found, source): (Vec<timeparagon_core::ai_input::events::Found>, &'static str)| {
								match found.into_iter().map(|found| found_draft(found, source)).collect::<Result<Vec<_>,_>>() {
									Ok(events) => {
										if kind() == Kind::Event { review.stash(); }
										selected.set(None);
										let first = proposals.read().len();
										proposals.write().extend(events);
										review.select(first); kind.set(Kind::Event);
									},
									Err(message) => error.set(Some(message)),
								}
							},
						}
					}
					if capture().reads_events() && !proposals.read().is_empty() {
						div { class: "ai-review",
							p { class:"hint", "Detected events — select one to review, or remove it." }
							for (index, proposal) in proposals().iter().enumerate() {
								div { class:"ai-proposal",
									button { class:"btn", r#type:"button",disabled:busy() || ai_active(),aria_pressed:(selected() == Some(index)).to_string(),
										onclick:move |_| { review.select(index); kind.set(Kind::Event); }, "{proposal.title}" }
									button {class:"btn",r#type:"button",aria_label:"Remove event proposal",disabled:busy() || ai_active(),onclick:move |_|review.remove(index), "×"}
								}
							}
						}
					}
					if !awaiting && kind() != Kind::Sleep {
						div { class: "create-title-row",
							input {
								class: "client-input create-title",
								r#type: "text",
								placeholder: if kind() == Kind::Task { "Pay rent tomorrow p1 @home ~30m" } else { "Title" },
								aria_label: "Title",
								value: "{title}",
								oninput: move |event| title.set(event.value()),
							}
							crate::editor::ColorChip { source: chip, value: color_input(), busy: busy(),
								on_input: move |v| color_input.set(v),
								on_pick: move |v| color_input.set(v),
							}
						}
					}
					if awaiting {}
					else if kind() == Kind::Task {
						div { class: "token-row",
							for token in tokens {
								span { key: "{token}", class: "meta-pill", "{token}" }
							}
						}
						TaskDetails {
							draft: task_details,
							description,
							projects: projects.clone(),
							events: events.clone(),
							time_format,
							today,
							disabled: busy(),
						}
					} else {
						FormSection { title: "Occurrence",
							TimeSpan {
								// Time blocks and nights are always timed.
								all_day: (kind() == Kind::Event).then(|| rsx! {
									AllDay {
										mode: if combined() {
											Mode::Combined
										} else if all_day() {
											Mode::Only
										} else {
											Mode::Intraday
										},
										disabled: busy(),
										on_select: move |mode: Mode| {
											all_day.set(mode == Mode::Only);
											combined.set(mode == Mode::Combined);
										},
									}
								}),
								start_label,
								start: rsx! {
									DateChip {
										value: date(),
										label: "Start date",
										disabled: busy(),
										on_change: move |value: String| {
											// Keep the end from falling before the start.
											if end_date() < value {
												end_date.set(value.clone());
											}
											date.set(value);
										},
									}
									if timed {
										TimeChip {
											value: start(),
											label: start_time_label,
											format: time_format,
											disabled: busy(),
											on_change: move |value| start.set(value),
										}
									}
								},
								length: span_minutes.filter(|_| timed).map(|minutes| rsx! {
									Length {
										minutes,
										longest: span_longest,
										disabled: busy(),
										on_change: move |minutes: i64| {
											if let Some(from) = date_time(&date(), &start()) {
												let to = from + chrono::Duration::minutes(minutes);
												end_date.set(to.date().to_string());
												end.set(to.format("%H:%M").to_string());
											}
										},
									}
								}),
								// An all-day end date is the last day covered.
								end_label,
								end: rsx! {
									DateChip {
										value: end_date(),
										label: "End date",
										disabled: busy(),
										on_change: move |value| end_date.set(value),
									}
									if timed {
										TimeChip {
											value: end(),
											label: end_time_label,
											format: time_format,
											disabled: busy(),
											on_change: move |value| end.set(value),
										}
									}
								},
							}
							if kind() == Kind::Sleep {
								p { class: "hint",
									if range.is_none() { "Bedtime and wake-up, from your weekly schedule. " }
									"A night added here is kept when the schedule changes."
								}
							}
						}
						if kind() != Kind::Sleep {
							FormSection { title: "Details",
								if kind() == Kind::Event {
									Field { label: "Calendar",
										select {
											class: "client-input",
											aria_label: "Calendar",
											disabled: busy(),
											onchange: move |event: FormEvent| calendar_id.set(event.value()),
											for target in targets {
												option {
													key: "{target.id}",
													value: "{target.id}",
													selected: target.id == calendar_id(),
													"{target.name}"
												}
											}
										}
									}
								}
								DescriptionField {
									value: description(),
									busy: busy(),
									on_input: move |value| description.set(value),
									on_commit: move |value| description.set(value),
								}
							}
						}
					}
				}
				div { class: "editor-footer",
					button { class: "btn primary editor-wide", r#type: "submit", disabled: busy() || ai_active() || awaiting,
						if busy() { "Adding…" } else { "Add" }
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_new_event_starts_at_the_next_hour_today_and_at_nine_otherwise() {
		let today = NaiveDate::from_ymd_opt(2026, 11, 4).unwrap();
		let other = today.succ_opt().unwrap();
		assert_eq!(
			default_times(today, today, 13),
			("14:00".into(), "15:00".into())
		);
		assert_eq!(
			default_times(other, today, 13),
			("09:00".into(), "10:00".into())
		);
		// Late at night it still ends on the same day.
		assert_eq!(
			default_times(today, today, 23),
			("22:00".into(), "23:00".into())
		);
	}
}

#[derive(Clone, Copy)]
struct EventForm {
	title: Signal<String>,
	description: Signal<String>,
	date: Signal<String>,
	end_date: Signal<String>,
	start: Signal<String>,
	end: Signal<String>,
	all_day: Signal<bool>,
	combined: Signal<bool>,
	color_input: Signal<String>,
}
impl EventForm {
	fn get(self) -> NewEvent {
		NewEvent {
			title: (self.title)(),
			description: (self.description)(),
			date: (self.date)(),
			end_date: (self.end_date)(),
			start: (self.start)(),
			end: (self.end)(),
			all_day: (self.all_day)(),
			combined: (self.combined)(),
			color_input: (self.color_input)(),
		}
	}
	fn set(mut self, value: NewEvent) {
		self.title.set(value.title);
		self.description.set(value.description);
		self.date.set(value.date);
		self.end_date.set(value.end_date);
		self.start.set(value.start);
		self.end.set(value.end);
		self.all_day.set(value.all_day);
		self.combined.set(value.combined);
		self.color_input.set(value.color_input);
	}
}
#[derive(Clone, Copy)]
struct Review {
	proposals: Signal<Vec<NewEvent>>,
	selected: Signal<Option<usize>>,
	form: EventForm,
}
impl Review {
	fn stash(&mut self) {
		if let Some(index) = (self.selected)()
			&& let Some(slot) = self.proposals.write().get_mut(index)
		{
			*slot = self.form.get();
		}
	}
	fn select(&mut self, index: usize) {
		self.stash();
		let value = self.proposals.read().get(index).cloned();
		if let Some(value) = value {
			self.selected.set(Some(index));
			self.form.set(value);
		}
	}
	fn remove(&mut self, index: usize) {
		self.stash();
		self.proposals.write().remove(index);
		let old = (self.selected)();
		self.selected.set(None);
		if let Some(old) = old {
			if !self.proposals.read().is_empty() {
				self.select(if old > index {
					old - 1
				} else {
					old.min(self.proposals.read().len() - 1)
				});
			} else {
				self.form.title.set(String::new());
				self.form.description.set(String::new());
			}
		}
	}
}

/// An event read from a `source` ("picture" or "text"), as a proposal to review.
fn found_draft(
	found: timeparagon_core::ai_input::events::Found,
	source: &str,
) -> Result<NewEvent, String> {
	use chrono::{NaiveDate, NaiveTime};
	let parse_date = |v: &str| {
		NaiveDate::parse_from_str(v, "%Y-%m-%d")
			.map_err(|_| "The model returned an invalid date".to_owned())
	};
	let parse_time = |v: &str| {
		NaiveTime::parse_from_str(v, "%H:%M")
			.map_err(|_| "The model returned an invalid time".to_owned())
	};
	let date = found.date.as_deref().map(parse_date).transpose()?;
	let end_date = found
		.end_date
		.as_deref()
		.map(parse_date)
		.transpose()?
		.or(date);
	let start = found.start_time.as_deref().map(parse_time).transpose()?;
	let end = found.end_time.as_deref().map(parse_time).transpose()?;

	if let Some(date) = date {
		use chrono::TimeZone;
		for (day, time) in [
			(date, start.unwrap_or_default()),
			(end_date.unwrap_or(date), end.unwrap_or_default()),
		] {
			if chrono::Local
				.from_local_datetime(&day.and_time(time))
				.single()
				.is_none()
			{
				return Err(format!(
					"The {source} has an ambiguous or nonexistent local time; edit it and try again"
				));
			}
		}
		if let (Some(start), Some(end)) = (start, end)
			&& end_date.unwrap_or(date).and_time(end) <= date.and_time(start)
		{
			return Err("The model returned an event ending before it starts".into());
		}
	}
	let mut description = found.description.unwrap_or_default();
	if let Some(location) = found.location.filter(|v| !v.is_empty()) {
		description.push_str(&format!("\nLocation: {location}"));
	}
	if date.is_none() {
		description.push_str(&format!(
			"\nDate not found in {source}; enter a date before adding."
		));
	}
	let mut draft = NewEvent {
		title: found.title,
		description,
		date: date.map(|v| v.to_string()).unwrap_or_default(),
		end_date: end_date.map(|v| v.to_string()).unwrap_or_default(),
		start: start
			.map(|v| v.format("%H:%M").to_string())
			.unwrap_or_default(),
		end: end
			.map(|v| v.format("%H:%M").to_string())
			.unwrap_or_default(),
		all_day: start.is_none(),
		combined: false,
		color_input: String::new(),
	};
	if let Some(start) = start
		&& end.is_none()
	{
		let (end, rollover) = start.overflowing_add_signed(chrono::Duration::hours(1));
		draft.end = end.format("%H:%M").to_string();
		if rollover > 0 {
			draft.end_date = end_date
				.and_then(|v| v.succ_opt())
				.map(|v| v.to_string())
				.unwrap_or_default();
		}
	}
	if date.is_some() {
		draft.range()?;
	}
	Ok(draft)
}

/// A new task's fields, with the controls and sections of the task editor.
/// Nothing is saved until Add.
#[component]
fn TaskDetails(
	mut draft: Signal<TaskDraft>,
	mut description: Signal<String>,
	projects: ProjectsSettings,
	events: Vec<Event>,
	time_format: TimeFormat,
	today: NaiveDate,
	disabled: bool,
) -> Element {
	let values = draft();
	let metadata = values.metadata.clone();
	let dated = !values.due.trim().is_empty();
	// Without a day, or for all of it, a task has no clock times.
	let timed = dated && !values.due_time.trim().is_empty();
	let start = calendar::parse_clock(&values.due_time)
		.filter(|_| timed)
		.map(|(hour, minute)| i64::from(hour * 60 + minute));
	// The estimate sets how long it lasts, half an hour without one.
	let length = i64::from(if metadata.minutes == 0 {
		30
	} else {
		metadata.minutes
	});
	let end_text = start.map(|start| {
		let end = (start + length).min(24 * 60 - 1);
		format!("{:02}:{:02}", end / 60, end % 60)
	});
	let (deadline_day, deadline_time) = deadline_parts(&values.deadline);
	let has_deadline = !deadline_day.is_empty();
	// A length chosen on the span is the estimate.
	let set_minutes = move |minutes: i64| {
		let mut draft = draft;
		draft.write().metadata.minutes = u32::try_from(minutes.clamp(1, 10080)).unwrap_or(30);
	};

	rsx! {
		FormSection { title: "Occurrence",
			Field { label: "Due Date",
				TimeSpan {
					all_day: dated.then(|| rsx! {
						AllDay {
							mode: if !timed {
								Mode::Only
							} else if metadata.all_day_combined {
								Mode::Combined
							} else {
								Mode::Intraday
							},
							disabled,
							on_select: move |mode: Mode| {
								let mut draft = draft.write();
								// One task, shown at its time and among the all-day items.
								draft.metadata.all_day_combined = mode == Mode::Combined;
								if mode == Mode::Only {
									draft.due_time.clear();
								} else if draft.due_time.trim().is_empty() {
									let due = NaiveDate::parse_from_str(&draft.due, "%Y-%m-%d").unwrap_or(today);
									draft.due_time = default_times(due, today, timeparagon_core::clock::now().hour()).0;
								}
							},
						}
					}),
					start_label: "Start",
					start: rsx! {
						DateChip {
							value: values.due.clone(),
							label: "Due date",
							disabled,
							on_change: move |value: String| {
								let mut draft = draft.write();
								if value.is_empty() {
									draft.due_time.clear();
								}
								draft.due = value;
							},
						}
						if timed {
							TimeChip {
								value: values.due_time.clone(),
								label: "Start time",
								format: time_format,
								disabled,
								on_change: move |value| draft.write().due_time = value,
							}
						}
						if dated {
							button {
								class: "modal-close",
								r#type: "button",
								aria_label: "Clear due date",
								title: "Clear due date",
								disabled,
								onclick: move |_| {
									let mut draft = draft.write();
									draft.due.clear();
									draft.due_time.clear();
								},
								"×"
							}
						}
					},
					length: start.map(|start| rsx! {
						Length {
							minutes: length,
							// A task starts and ends on its one day.
							longest: Some(24 * 60 - 1 - start),
							disabled,
							on_change: set_minutes,
						}
					}),
					end_label: timed.then_some("End"),
					end: end_text.map(|end| rsx! {
						TimeChip {
							value: end,
							label: "End time",
							format: time_format,
							disabled,
							on_change: move |value: String| {
								let end = calendar::parse_clock(&value).map(|(hour, minute)| i64::from(hour * 60 + minute));
								if let Some((start, end)) = start.zip(end).filter(|(start, end)| end > start) {
									set_minutes(end - start);
								}
							},
						}
					}),
				}
				if !dated {
					p { class: "hint", "Without a day, it goes to the Inbox, unless the title names one." }
				}
			}
			Field { label: "Deadline",
				div { class: "span-fields",
					DateChip {
						value: deadline_day.clone(),
						label: "Deadline",
						disabled,
						on_change: move |day: String| {
							let mut draft = draft.write();
							let (_, time) = deadline_parts(&draft.deadline);
							draft.deadline = deadline_text(&day, &time);
						},
					}
					if has_deadline {
						TimeChip {
							value: deadline_time.clone(),
							label: "Deadline time",
							format: time_format,
							disabled,
							on_change: move |time: String| {
								let mut draft = draft.write();
								let (day, _) = deadline_parts(&draft.deadline);
								draft.deadline = deadline_text(&day, &time);
							},
						}
						button {
							class: "modal-close",
							r#type: "button",
							aria_label: "Clear deadline",
							title: "Clear deadline",
							disabled,
							onclick: move |_| draft.write().deadline.clear(),
							"×"
						}
					}
				}
			}
		}
		FormSection { title: "Details",
			DescriptionField {
				value: description(),
				busy: disabled,
				on_input: move |value| description.set(value),
				on_commit: move |value| description.set(value),
			}
		}
		FormSection { title: "Organization",
			ProjectsField {
				selected: metadata.projects.clone(),
				projects,
				busy: disabled,
				on_add: move |id| {
					let mut draft = draft.write();
					if !draft.metadata.projects.contains(&id) {
						draft.metadata.projects.push(id);
						draft.metadata.projects.sort_unstable();
					}
				},
				on_remove: move |id| draft.write().metadata.projects.retain(|existing| *existing != id),
			}
			LabelsField {
				labels: metadata.labels.clone(),
				events,
				busy: disabled,
				on_add: move |label: String| {
					let label = label.trim().trim_start_matches('#').to_owned();
					let mut draft = draft.write();
					if !label.is_empty()
						&& !draft
							.metadata
							.labels
							.iter()
							.any(|existing| existing.eq_ignore_ascii_case(&label))
					{
						draft.metadata.labels.push(label);
					}
				},
				on_remove: move |label: String| draft.write().metadata.labels.retain(|existing| existing != &label),
			}
			Field { label: "Estimate (minutes)",
				input {
					class: "client-input",
					r#type: "number",
					inputmode: "numeric",
					min: "0",
					max: "10080",
					disabled,
					value: if metadata.minutes == 0 { String::new() } else { metadata.minutes.to_string() },
					oninput: move |event| {
						let value = event.value();
						if value.trim().is_empty() {
							draft.write().metadata.minutes = 0;
						} else if let Ok(minutes) = value.trim().parse::<u32>() {
							draft.write().metadata.minutes = minutes.min(10080);
						}
					},
				}
			}
			Field { label: "Priority",
				div { class: "editor-row",
					{
						std::iter::once((None, "None"))
							.chain(tb::Priority::ALL.into_iter().map(|priority| (Some(priority), priority.label())))
							.map(|(priority, label)| {
								let selected = priority == metadata.priority;
								rsx! {
									button {
										key: "{label}",
										class: if selected { "btn primary editor-grow" } else { "btn editor-grow" },
										r#type: "button",
										aria_pressed: selected.to_string(),
										disabled,
										onclick: move |_| draft.write().metadata.priority = priority,
										"{label}"
									}
								}
							})
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod media_tests {
	use super::*;
	use timeparagon_core::ai_input::image::Found;
	fn found() -> Found {
		Found {
			title: "Talk".into(),
			date: None,
			end_date: None,
			start_time: None,
			end_time: None,
			description: None,
			location: Some("Library".into()),
		}
	}
	#[test]
	fn pictures_require_missing_dates_and_default_to_all_day_or_one_hour() {
		let draft = found_draft(found(), "picture").unwrap();
		assert!(draft.date.is_empty() && draft.all_day);
		assert!(draft.description.contains("Library"));
		assert!(draft.description.contains("Date not found in picture"));
		let from_text = found_draft(found(), "text").unwrap();
		assert!(from_text.description.contains("Date not found in text"));
		assert!(draft.range().is_err());
		let mut event = found();
		event.date = Some("2026-11-17".into());
		event.start_time = Some("23:30".into());
		let draft = found_draft(event, "picture").unwrap();
		assert_eq!(draft.end_date, "2026-11-18");
		assert_eq!(draft.end, "00:30");
		let (start, end) = draft.range().unwrap();
		assert_eq!(end - start, chrono::Duration::hours(1));
		let mut invalid = found();
		invalid.date = Some("2026-02-30".into());
		assert!(found_draft(invalid, "picture").is_err());
		let mut backwards = found();
		backwards.date = Some("2026-11-17".into());
		backwards.start_time = Some("10:00".into());
		backwards.end_time = Some("09:00".into());
		assert!(found_draft(backwards, "picture").is_err());
	}
	#[test]
	fn switching_and_removing_proposals_preserves_edits() {
		fn app() -> Element {
			let title = use_signal(String::new);
			let description = use_signal(String::new);
			let date = use_signal(String::new);
			let end_date = use_signal(String::new);
			let start = use_signal(String::new);
			let end = use_signal(String::new);
			let all_day = use_signal(|| false);
			let combined = use_signal(|| false);
			let color_input = use_signal(String::new);
			let form = EventForm {
				title,
				description,
				date,
				end_date,
				start,
				end,
				all_day,
				combined,
				color_input,
			};
			let proposals = use_signal(|| {
				vec![
					found_draft(found(), "picture").unwrap(),
					found_draft(
						Found {
							title: "Concert".into(),
							..found()
						},
						"picture",
					)
					.unwrap(),
				]
			});
			let selected = use_signal(|| None);
			use_hook(move || {
				let mut review = Review {
					proposals,
					selected,
					form,
				};
				review.select(0);
				review.form.title.set("Edited talk".into());
				review.select(1);
				review.form.description.set("Keep my notes".into());
				review.select(0);
				assert_eq!((form.title)(), "Edited talk");
				review.remove(0);
				assert_eq!((form.title)(), "Concert");
				assert_eq!((form.description)(), "Keep my notes");
				review.remove(0);
				assert!((form.title)().is_empty());
			});
			rsx! {div {}}
		}
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
	}
	#[test]
	fn a_time_chosen_on_the_grid_fills_in_the_sheet() {
		fn app() -> Element {
			let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
			let range = TimeRange {
				start: day.and_hms_opt(23, 30, 0).unwrap(),
				end: day.succ_opt().unwrap().and_hms_opt(0, 45, 0).unwrap(),
			};
			rsx! {CreateSheet {settings:CalendarSettings::default(),projects:ProjectsSettings::default(),calendars:vec![],default_calendar:None,day,range,on_created:|_|{},on_close:|_|{}}}
		}
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		for field in [
			"value=\"2026-11-17\"",
			"value=\"2026-11-18\"",
			"value=\"23:30\"",
			"value=\"00:45\"",
			">Task<",
			">Time block<",
			">Sleep<",
		] {
			assert!(html.contains(field), "{field} missing");
		}
		assert!(html.contains("aria-label=\"Calendar\""), "opens on Event");
		let task = task_in_range(TimeRange {
			start: NaiveDate::from_ymd_opt(2026, 11, 17)
				.unwrap()
				.and_hms_opt(9, 15, 0)
				.unwrap(),
			end: NaiveDate::from_ymd_opt(2026, 11, 17)
				.unwrap()
				.and_hms_opt(10, 0, 0)
				.unwrap(),
		});
		assert_eq!(task.due, "2026-11-17");
		assert_eq!(task.due_time, "09:15");
		assert_eq!(task.metadata.minutes, 45);
	}
	#[test]
	fn the_sheet_opens_on_manual_entry_with_the_title_beside_its_color_chip() {
		fn app() -> Element {
			rsx! {CreateSheet {settings:CalendarSettings::default(),projects:ProjectsSettings::default(),calendars:vec![],default_calendar:None,day:NaiveDate::from_ymd_opt(2026,11,17).unwrap(),on_created:|_|{},on_close:|_|{}}}
		}
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let chooser = html.find("Manual entry").unwrap();
		let tabs = html.find("sheet-tabs").unwrap();
		let title = html.find("aria-label=\"Title\"").unwrap();
		let chip = html.find("aria-label=\"Change color for Task\"").unwrap();
		assert!(chooser < tabs && tabs < title && title < chip);
		// The capture buttons and color controls are put away.
		for gone in ["Start recording", "Find events", "Custom color"] {
			assert!(!html.contains(gone), "{gone} shown");
		}
	}
	#[test]
	fn a_new_task_offers_the_task_editors_controls() {
		fn app() -> Element {
			let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
			let range = TimeRange {
				start: day.and_hms_opt(9, 0, 0).unwrap(),
				end: day.and_hms_opt(9, 45, 0).unwrap(),
			};
			rsx! {
				CreateSheet {
					settings: CalendarSettings::default(),
					projects: ProjectsSettings::default(),
					calendars: vec![],
					default_calendar: None,
					day,
					range,
					on_created: |_| {},
					on_close: |_| {},
				}
			}
		}
		// A grid time opens on Event; a task without one opens on Task.
		fn task_app() -> Element {
			rsx! {CreateSheet {settings:CalendarSettings::default(),projects:ProjectsSettings::default(),calendars:vec![],default_calendar:None,day:NaiveDate::from_ymd_opt(2026,11,17).unwrap(),on_created:|_|{},on_close:|_|{}}}
		}
		let mut dom = VirtualDom::new(task_app);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		for shown in [
			"aria-label=\"Occurrence\"",
			"aria-label=\"Details\"",
			"aria-label=\"Organization\"",
			"aria-label=\"Due date\"",
			"aria-label=\"Deadline\"",
			"Add project",
			"Add label",
			"Estimate (minutes)",
			">P1<",
			"goes to the Inbox",
		] {
			assert!(html.contains(shown), "{shown} missing");
		}
		for gone in [
			"Task details",
			"YYYY-MM-DD",
			"Clear due date",
			"Deadline time",
		] {
			assert!(!html.contains(gone), "{gone} shown");
		}
		// Every button in the sheet but Add leaves the form unsubmitted.
		let submits = html.matches("type=\"submit\"").count();
		assert_eq!(submits, 1);
		assert_eq!(
			html.matches("<button").count(),
			html.matches("type=\"button\"").count() + submits
		);

		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert!(
			html.contains("aria-label=\"Length\""),
			"event length stepper"
		);
		assert!(html.contains("45 min"), "{html}");
	}

	#[test]
	fn a_deadline_is_typed_as_a_day_and_an_optional_time() {
		assert_eq!(
			deadline_parts("2026-11-20 17:30"),
			("2026-11-20".into(), "17:30".into())
		);
		assert_eq!(
			deadline_parts("2026-11-20"),
			("2026-11-20".into(), String::new())
		);
		assert_eq!(deadline_parts(""), (String::new(), String::new()));
		assert_eq!(deadline_text("2026-11-20", "17:30"), "2026-11-20 17:30");
		assert_eq!(deadline_text("2026-11-20", ""), "2026-11-20");
		assert_eq!(deadline_text("", "17:30"), "");
		assert_eq!(
			date_time("2026-11-17", "23:30"),
			NaiveDate::from_ymd_opt(2026, 11, 17)
				.unwrap()
				.and_hms_opt(23, 30, 0)
		);
		assert_eq!(date_time("", "23:30"), None);
	}

	#[test]
	fn a_multimedia_sheet_names_its_way_in_without_offering_the_others() {
		fn app() -> Element {
			rsx! {CreateSheet {settings:CalendarSettings::default(),projects:ProjectsSettings::default(),calendars:vec![],default_calendar:None,day:NaiveDate::from_ymd_opt(2026,11,17).unwrap(),capture:Capture::Text,on_created:|_|{},on_close:|_|{}}}
		}
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("Paste text"));
		for other in [
			Capture::Voice,
			Capture::Picture,
			Capture::Upload,
			Capture::Manual,
		] {
			assert!(!html.contains(other.label()), "{other:?} offered");
		}
		assert!(!html.contains("aria-haspopup"));
	}
	#[test]
	fn each_capture_shows_only_its_own_controls() {
		fn render(capture: Capture) -> String {
			#[component]
			fn App(capture: Capture) -> Element {
				let active = use_signal(|| false);
				rsx! {
					ai_input::Controls {
						settings: Default::default(), context: json!({}), capture, disabled: false, active,
						on_patch: |_| {}, on_events: |_| {},
					}
				}
			}
			let mut dom = VirtualDom::new_with_props(App, AppProps { capture });
			dom.rebuild_in_place();
			dioxus_ssr::render(&dom)
		}
		let all = [
			"Start recording",
			"Find events",
			"Take picture",
			"Choose file",
			"Paste screenshot",
		];
		for (capture, shown) in [
			(Capture::Voice, &["Start recording"][..]),
			(Capture::Text, &["Find events"][..]),
			(Capture::Picture, &["Take picture"][..]),
			(Capture::Upload, &["Choose file", "Paste screenshot"][..]),
		] {
			let html = render(capture);
			for label in all {
				assert_eq!(
					html.contains(label),
					shown.contains(&label),
					"{capture:?}: {label}"
				);
			}
		}
	}
}
