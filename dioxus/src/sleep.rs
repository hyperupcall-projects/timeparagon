//! Timing a night's sleep, as on the desktop: Start sleep and Finish sleep on
//! the night, a strip saying until when while it runs with the details a tap
//! away, the notification Android keeps up meanwhile, and the weekly schedule
//! in Settings.

use std::sync::Mutex;

use chrono::{DateTime, Local};
use dioxus::prelude::*;
use timeparagon_core::calendar::time_format::{self, TimeFormat};
use timeparagon_core::calendar::{self, Event, sleep};
use timeparagon_core::config::{CalendarSettings, Config};

/// The night whose timer is running among `events`, the latest if several.
pub fn active<'a>(events: impl IntoIterator<Item = &'a Event>) -> Option<&'a Event> {
	events
		.into_iter()
		.filter(|event| {
			event
				.details
				.sleep
				.as_ref()
				.is_some_and(sleep::Record::sleeping)
		})
		.max_by_key(|event| event.start)
}

/// The running night from the repository read around today.
pub fn running(events: &[Event]) -> Option<Event> {
	active(events.iter()).cloned()
}

/// Whether the night's timer button can be pressed: a write for it must not
/// already be on its way to Google.
pub fn can_press(event: &Event) -> bool {
	!event.details.sending
}

/// Starts or finishes the night's timer now and saves it, then updates the
/// notification. Blocking: callers run it on a worker thread.
pub fn press(
	settings: &CalendarSettings,
	mut event: Event,
	format: TimeFormat,
) -> Result<Event, String> {
	let now = timeparagon_core::clock::now();
	let timer = sleep::timer(&event, now).ok_or("This night's sleep timer is not available now")?;
	sleep::apply_timer(&mut event, timer, now)?;
	let saved = sleep::save(settings, event, false)?;
	crate::reminders::republish(&crate::day::load_config());
	match timer {
		sleep::Timer::Start => show_running(&saved, format),
		sleep::Timer::Finish => show_finished(&saved, format),
	}
	Ok(saved)
}

/// What the notification last showed, so each render does not post again.
#[derive(Debug, Clone, PartialEq)]
enum Shown {
	/// The ongoing notification, by what it says.
	Sleeping(String),
	/// How long was slept, which the user dismisses.
	Slept,
	/// Nothing ongoing.
	Cleared,
}

/// Unknown (`None`) when the process starts: an earlier run may have left the
/// ongoing notification up for a night finished elsewhere since.
static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

/// Keeps the notification in step with the night being timed: up while one
/// is running, down once none is. `settled` says the data around today has
/// loaded, so a missing night really means none is running.
pub fn sync_notification(running: Option<&Event>, settled: bool, format: TimeFormat) {
	match running {
		Some(event) => show_running(event, format),
		None if settled => {
			let mut shown = SHOWN.lock().unwrap_or_else(|error| error.into_inner());
			if matches!(*shown, None | Some(Shown::Sleeping(_))) {
				*shown = Some(Shown::Cleared);
				// Only takes down an ongoing notification, so a summary of
				// the night stays until it is dismissed.
				post("none", "", "", None);
			}
		}
		None => {}
	}
}

fn show_running(event: &Event, format: TimeFormat) {
	let Some(start) = event
		.details
		.sleep
		.as_ref()
		.and_then(|record| record.actual_start)
	else {
		return;
	};
	let (title, body) = sleep::notification(event, sleep::Timer::Start, format);
	let key = format!("{}\n{title}\n{body}\n{start}", event.id);
	let mut shown = SHOWN.lock().unwrap_or_else(|error| error.into_inner());
	if shown.as_ref() == Some(&Shown::Sleeping(key.clone())) {
		return;
	}
	*shown = Some(Shown::Sleeping(key));
	post("sleeping", &title, &body, Some(start.timestamp_millis()));
}

pub(crate) fn show_finished(event: &Event, format: TimeFormat) {
	let (title, body) = sleep::notification(event, sleep::Timer::Finish, format);
	*SHOWN.lock().unwrap_or_else(|error| error.into_inner()) = Some(Shown::Slept);
	post("slept", &title, &body, None);
}

/// Hands the notification to `SleepNotification.kt`. Elsewhere there is no
/// notification; the strip is all there is.
fn post(state: &str, title: &str, body: &str, since: Option<i64>) {
	#[cfg(target_os = "android")]
	{
		let since = since.map(|millis| millis.to_string()).unwrap_or_default();
		crate::reminders::broadcast_extras(
			"dev.kofler.timeparagon.reminders.SLEEP",
			&[
				("state", state),
				("title", title),
				("body", body),
				("since", &since),
			],
		);
	}
	#[cfg(not(target_os = "android"))]
	let _ = (state, title, body, since);
}

/// Re-renders the component every 30 seconds, so the time slept moves on
/// without anything else changing.
fn use_clock_tick() {
	let mut tick = use_signal(|| 0u32);
	use_future(move || async move {
		loop {
			tokio::time::sleep(std::time::Duration::from_secs(30)).await;
			tick += 1;
		}
	});
	let _ = tick();
}

/// "45m", "8h" or "7h 45m".
fn span_label(minutes: i64) -> String {
	if minutes < 60 {
		format!("{}m", minutes.max(0))
	} else {
		sleep::minutes_label(minutes)
	}
}

/// When the running night meets its target: the planned amount of sleep,
/// counted from when sleep began.
fn target_wake(event: &Event) -> DateTime<Local> {
	sleep::prediction_start(event) + (event.end - event.start)
}

/// One wake-up time in the details: after how much sleep, when, and whether
/// it is the night's target.
#[derive(Debug, Clone, PartialEq)]
struct WakeOption {
	amount: String,
	at: DateTime<Local>,
	target: bool,
}

/// The wake-up times for 6 to 9 hours in order, the target among them; a
/// target of a whole number of those hours marks its row rather than
/// repeating it.
fn wake_options(event: &Event) -> Vec<WakeOption> {
	let start = sleep::prediction_start(event);
	let target = target_wake(event);
	let mut options: Vec<WakeOption> = sleep::PREDICTED_HOURS
		.iter()
		.map(|&hours| {
			let at = start + chrono::Duration::hours(hours);
			WakeOption {
				amount: format!("{hours}h"),
				at,
				target: at == target,
			}
		})
		.collect();
	if !options.iter().any(|option| option.target) {
		options.push(WakeOption {
			amount: sleep::minutes_label((target - start).num_minutes()),
			at: target,
			target: true,
		});
		options.sort_by_key(|option| option.at);
	}
	options
}

/// What the strip says: until when, or, once that has passed, that sleep has
/// run past it.
fn strip_title(event: &Event, now: DateTime<Local>, format: TimeFormat) -> String {
	let target = target_wake(event);
	let at = time_format::clock(target, format);
	if now < target {
		format!("Sleeping until {at}")
	} else {
		format!("Sleeping past {at}")
	}
}

fn moon_icon() -> Element {
	rsx! {
		svg {
			class: "sleep-strip-icon",
			width: "18", height: "18", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			path { d: "M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" }
		}
	}
}

/// While sleep is being timed, under the navigation on every page: until
/// when, and More info, which opens [`SleepSheet`]. The whole bar opens it,
/// so it is easy to hit half asleep.
#[component]
pub fn SleepStrip(
	event: Event,
	time_format: TimeFormat,
	expanded: bool,
	on_open: EventHandler<()>,
) -> Element {
	use_clock_tick();
	if !event
		.details
		.sleep
		.as_ref()
		.is_some_and(sleep::Record::sleeping)
	{
		return rsx! {};
	}
	let title = strip_title(&event, timeparagon_core::clock::now(), time_format);
	rsx! {
		button {
			class: "sleep-strip",
			r#type: "button",
			aria_haspopup: "dialog",
			aria_expanded: "{expanded}",
			onclick: move |_| on_open.call(()),
			{moon_icon()}
			span { class: "sleep-strip-title", "{title}" }
			span { class: "sleep-strip-more",
				"More info"
				svg {
					width: "14", height: "14", view_box: "0 0 24 24",
					fill: "none", stroke: "currentColor", stroke_width: "2.5",
					stroke_linecap: "round", stroke_linejoin: "round",
					"aria-hidden": "true", "focusable": "false",
					path { d: "M9 6 L15 12 L9 18" }
				}
			}
		}
	}
}

/// The running night in detail: how long so far against the target, when to
/// wake for 6 to 9 hours, and Wake up.
#[component]
pub fn SleepSheet(
	event: Event,
	time_format: TimeFormat,
	busy: bool,
	error: Option<String>,
	on_finish: EventHandler<Event>,
	on_close: EventHandler<()>,
) -> Element {
	use_clock_tick();
	let Some(start) = event
		.details
		.sleep
		.as_ref()
		.and_then(|record| record.actual_start)
	else {
		return rsx! {};
	};
	let now = timeparagon_core::clock::now();
	let slept = (now - start).num_minutes().max(0);
	let target = (event.end - event.start).num_minutes().max(0);
	let target_label = sleep::minutes_label(target);
	let progress = if target == 0 {
		100
	} else {
		(slept * 100 / target).min(100)
	};
	let remaining = target - slept;
	let goal = if remaining > 0 {
		format!(
			"{} to go of your {target_label} target",
			span_label(remaining)
		)
	} else {
		format!("{} past your {target_label} target", span_label(-remaining))
	};
	let since = format!(
		"Since {} on {}",
		time_format::clock(start, time_format),
		start.format("%A")
	);
	let slept_label = span_label(slept);
	let rows = wake_options(&event).into_iter().map(|option| {
		let passed = option.at <= now;
		let when = time_format::clock(option.at, time_format);
		let relative = if passed {
			"Passed".to_owned()
		} else {
			format!("in {}", span_label((option.at - now).num_minutes().max(1)))
		};
		rsx! {
			li {
				key: "{option.amount}",
				class: "sleep-wake-row",
				"data-passed": "{passed}",
				"data-target": "{option.target}",
				span { class: "sleep-wake-amount",
					"{option.amount}"
					if option.target {
						span { class: "sleep-wake-badge", "Target" }
					}
				}
				span { class: "sleep-wake-relative", "{relative}" }
				span { class: "sleep-wake-time", "{when}" }
			}
		}
	});
	let disabled = busy || !can_press(&event);
	rsx! {
		div {
			class: "modal-backdrop",
			onclick: move |_| on_close.call(()),
			div {
				class: "modal sleep-sheet",
				role: "dialog",
				aria_modal: "true",
				aria_labelledby: "sleep-sheet-title",
				onclick: move |event| event.stop_propagation(),
				onkeydown: move |event| {
					if event.key() == Key::Escape {
						on_close.call(());
					}
				},
				div { class: "modal-head",
					div { class: "modal-titles",
						h2 { id: "sleep-sheet-title", class: "modal-title", "Sleeping" }
						p { class: "modal-sub", "{since}" }
					}
					button {
						class: "modal-close",
						r#type: "button",
						title: "Close",
						aria_label: "Close",
						onmounted: move |mounted| async move {
							let _ = mounted.set_focus(true).await;
						},
						onclick: move |_| on_close.call(()),
						"×"
					}
				}
				div { class: "modal-body",
					section { class: "sleep-summary", aria_label: "Time asleep",
						span { class: "sleep-summary-label", "Asleep for" }
						strong { class: "sleep-summary-value", "{slept_label}" }
						div {
							class: "sleep-progress",
							role: "progressbar",
							aria_label: "Progress toward your sleep target",
							aria_valuemin: "0",
							aria_valuemax: "{target}",
							aria_valuenow: "{slept.min(target)}",
							aria_valuetext: "{slept_label} of {target_label}",
							div { class: "sleep-progress-fill", style: "width: {progress}%" }
						}
						span { class: "hint", "{goal}" }
					}
					section { class: "sleep-wake", aria_labelledby: "sleep-wake-heading",
						h3 { id: "sleep-wake-heading", class: "sleep-wake-heading", "Wake-up times" }
						ul { class: "sleep-wake-list", {rows} }
					}
					if let Some(message) = error {
						p { class: "error-text", role: "alert", "{message}" }
					}
				}
				div { class: "editor-footer",
					button {
						class: "btn primary sleep-finish",
						r#type: "button",
						disabled,
						onclick: move |_| on_finish.call(event.clone()),
						if busy { "Saving…" } else { "{sleep::Timer::Finish.label()}" }
					}
				}
			}
		}
	}
}

/// Saves a changed weekday schedule, read afresh from the file so another
/// process's edits survive, and returns the config as it now reads.
pub fn save_weekday(
	weekday: chrono::Weekday,
	bedtime: bool,
	value: &str,
) -> Result<Config, String> {
	let time = chrono::NaiveTime::parse_from_str(value, "%H:%M")
		.map_err(|_| "Enter the time as HH:MM".to_owned())?;
	let mut config = crate::day::load_config();
	let from = sleep::next_night(timeparagon_core::clock::now().date_naive(), weekday);
	let mut times = config.calendar.sleep_schedule[weekday.num_days_from_monday() as usize];
	if bedtime {
		times.bedtime = time;
	} else {
		times.wakeup = time;
	}
	sleep::set_weekday_times(&mut config.calendar, from, times);
	save_schedule(&config.calendar)?;
	Ok(crate::day::load_config())
}

/// Makes one night's new times the schedule for its weekday or every day
/// from then on.
pub fn save_from_night(night: &Event, scope: calendar::SaveScope) -> Result<Config, String> {
	let record = night
		.details
		.sleep
		.as_ref()
		.ok_or("Missing sleep metadata")?;
	let mut config = crate::day::load_config();
	let today = timeparagon_core::clock::now().date_naive();
	let times = sleep::Times {
		bedtime: night.start.time(),
		wakeup: night.end.time(),
	};
	match scope {
		calendar::SaveScope::Current => return Ok(config),
		calendar::SaveScope::CurrentAndFuture => sleep::set_weekday_times(
			&mut config.calendar,
			sleep::change_from(record.wake_date, today),
			times,
		),
		calendar::SaveScope::All => {
			sleep::set_all_times(&mut config.calendar, record.wake_date.max(today), times);
		}
	}
	save_schedule(&config.calendar)?;
	Ok(crate::day::load_config())
}

fn save_schedule(settings: &CalendarSettings) -> Result<(), String> {
	timeparagon_core::config::save_sleep_schedule(settings)
		.map_err(|error| format!("Could not save the sleep schedule: {error}"))
}

/// The Sleep section of Settings: bedtime and wake-up for each weekday's night.
#[component]
pub fn SleepSettings(config: Signal<Config>) -> Element {
	let mut error = use_signal(|| None::<String>);
	let settings = config.read().calendar.clone();
	let rows = settings
		.first_day_of_week
		.weekdays()
		.into_iter()
		.map(|weekday| {
			let times = settings.sleep_schedule[weekday.num_days_from_monday() as usize];
			let bedtime = times.bedtime.format("%H:%M").to_string();
			let wakeup = times.wakeup.format("%H:%M").to_string();
			let field = move |label: &'static str, is_bedtime: bool, value: String| {
				rsx! {
					label { class: "sleep-time",
						span { class: "editor-label", "{label}" }
						input {
							class: "client-input",
							r#type: "time",
							aria_label: "{weekday} {label}",
							value: "{value}",
							onchange: move |event: FormEvent| {
								match save_weekday(weekday, is_bedtime, &event.value()) {
									Ok(saved) => {
										config.set(saved);
										error.set(None);
									}
									Err(message) => error.set(Some(message)),
								}
							},
						}
					}
				}
			};
			rsx! {
				div { key: "{weekday}", class: "sleep-day",
					span { class: "sleep-day-name", "{weekday_name(weekday)}" }
					div { class: "sleep-day-times",
						{field("Bedtime", true, bedtime)}
						{field("Wake-up", false, wakeup)}
					}
				}
			}
		});
	rsx! {
		h3 { class: "settings-heading", "Sleep" }
		p { class: "hint",
			"Each row is the night ending on that weekday. Bedtimes later than wake-up are on the preceding evening. Changes apply from today through four weeks ahead."
		}
		if let Some(message) = error() {
			p { class: "error-text", "{message}" }
		}
		div { class: "sleep-schedule", {rows} }
	}
}

fn weekday_name(weekday: chrono::Weekday) -> &'static str {
	use chrono::Weekday::*;
	match weekday {
		Mon => "Monday",
		Tue => "Tuesday",
		Wed => "Wednesday",
		Thu => "Thursday",
		Fri => "Friday",
		Sat => "Saturday",
		Sun => "Sunday",
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::NaiveDate;
	use chrono::{DateTime, Duration, Local};

	fn at(hour: u32) -> DateTime<Local> {
		calendar::at_clock(NaiveDate::from_ymd_opt(2030, 11, 4).unwrap(), hour, 0)
	}

	fn night(id: &str, start: u32) -> Event {
		Event {
			id: id.into(),
			calendar_id: "app".into(),
			title: "Sleep".into(),
			start: at(start),
			end: at(start + 8),
			all_day: false,
			color: sleep::COLOR,
			completed: false,
			details: calendar::Details {
				sleep: Some(sleep::Record::planned(at(9).date_naive())),
				..Default::default()
			},
		}
	}

	#[test]
	fn only_a_started_unfinished_night_is_running() {
		let planned = night("a", 0);
		let mut started = night("b", 1);
		sleep::apply_timer(&mut started, sleep::Timer::Start, at(1)).unwrap();
		let mut finished = started.clone();
		finished.id = "c".into();
		sleep::apply_timer(&mut finished, sleep::Timer::Finish, at(8)).unwrap();
		assert_eq!(active([&planned, &finished]), None);
		assert_eq!(
			active([&planned, &started, &finished]).map(|e| e.id.as_str()),
			Some("b")
		);
	}

	/// Night "n" planned 01:00–09:00 (8h), started at 00:40.
	fn running_night() -> Event {
		let mut event = night("n", 1);
		sleep::apply_timer(
			&mut event,
			sleep::Timer::Start,
			at(1) - Duration::minutes(20),
		)
		.unwrap();
		event
	}

	#[test]
	fn a_whole_hour_target_marks_its_row() {
		let options = wake_options(&running_night());
		let amounts: Vec<_> = options.iter().map(|o| o.amount.as_str()).collect();
		assert_eq!(amounts, ["6h", "7h", "8h", "9h"]);
		let target: Vec<_> = options.iter().filter(|o| o.target).collect();
		assert_eq!(target.len(), 1);
		assert_eq!(target[0].amount, "8h");
		assert_eq!(target[0].at, at(8) + Duration::minutes(40));
	}

	#[test]
	fn any_other_target_gets_its_own_row_in_order() {
		let mut event = running_night();
		event.end -= Duration::minutes(30);
		let options = wake_options(&event);
		let amounts: Vec<_> = options.iter().map(|o| o.amount.as_str()).collect();
		assert_eq!(amounts, ["6h", "7h", "7h 30m", "8h", "9h"]);
		assert!(options[2].target);
		assert_eq!(options.iter().filter(|o| o.target).count(), 1);
	}

	#[test]
	fn the_strip_says_until_when_then_past_it() {
		let event = running_night();
		let format = TimeFormat::TwentyFourHour;
		assert_eq!(strip_title(&event, at(3), format), "Sleeping until 08:40");
		assert_eq!(strip_title(&event, at(9), format), "Sleeping past 08:40");
	}

	#[derive(Props, Clone, PartialEq)]
	struct HarnessProps {
		event: Event,
		sheet: bool,
	}

	#[allow(non_snake_case)]
	fn Harness(props: HarnessProps) -> Element {
		if props.sheet {
			rsx! {
				SleepSheet {
					event: props.event,
					time_format: TimeFormat::TwentyFourHour,
					busy: false,
					error: None,
					on_finish: |_| {},
					on_close: |_| {},
				}
			}
		} else {
			rsx! {
				SleepStrip {
					event: props.event,
					time_format: TimeFormat::TwentyFourHour,
					expanded: false,
					on_open: |_| {},
				}
			}
		}
	}

	fn render(sheet: bool) -> String {
		let _clock = timeparagon_core::clock::freeze((at(7) + Duration::minutes(10)).to_utc());
		let props = HarnessProps {
			event: running_night(),
			sheet,
		};
		let mut dom = VirtualDom::new_with_props(Harness, props);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	#[test]
	fn the_strip_says_only_until_when_with_more_info() {
		let html = render(false);
		for wanted in [
			"Sleeping until 08:40",
			"More info",
			"aria-haspopup=\"dialog\"",
		] {
			assert!(html.contains(wanted), "missing {wanted} in {html}");
		}
		for unwanted in ["06:40", "Wake up"] {
			assert!(!html.contains(unwanted), "unexpected {unwanted} in {html}");
		}
	}

	#[test]
	fn the_sheet_shows_time_asleep_wake_up_times_and_finish() {
		let html = render(true);
		for wanted in [
			"Since 00:40",
			"Asleep for",
			"6h 30m",
			"1h 30m to go of your 8h target",
			"06:40",
			"Passed",
			"07:40",
			"in 30m",
			"08:40",
			"Target",
			"09:40",
			"Wake-up times",
			">Wake up<",
		] {
			assert!(html.contains(wanted), "missing {wanted} in {html}");
		}
	}
}
