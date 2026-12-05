//! TimeParagon's Dioxus app.
//!
//! Do is the day's calendar, Plan shows a day, multiple days or month,
//! Tasks holds the Unfinished, Inbox, Today and Backlog lists,
//! More holds the notepad and other pages, and
//! Settings the settings. Tapping an item opens a sheet that edits it; a time
//! block first lists its assigned tasks.

mod about;
mod agenda;
mod ai_input;
mod alarms;
mod app;
mod calendar_data;
mod calendar_gestures;
mod create;
mod day;
mod editor;
mod habits;
mod habits_charts;
mod media_input;
mod more;
mod notes;
mod people;
mod plan;
mod reminders;
mod repeat;
mod schedule;
mod scratch;
mod search;
mod setup;
mod sleep;
mod sleep_alarms;
mod sleep_automations;
mod style;
mod time_span;
mod travel;
mod warnings;
#[cfg(any(target_os = "android", test))]
mod widget;

use chrono::{Datelike, Months, NaiveDate};
use dioxus::prelude::*;
// Dioxus's prelude re-exports an older JNI; use our direct dependency.
#[cfg(target_os = "android")]
use ::jni;
use timeparagon_core::calendar::first_day::FirstDayOfWeek;
use timeparagon_core::calendar::holidays;
use timeparagon_core::calendar::search::Search;
use timeparagon_core::calendar::time_format::{self, TimeFormat};
use timeparagon_core::calendar::{self, Event};
use timeparagon_core::config::CalendarSettings;
use timeparagon_core::theme as look;
use timeparagon_core::timeblocking as tb;

use day::{DayModel, EditContext, TimeBlock, TimedEvent};
use plan::{PlanView, TaskTab};

/// Default height of one hour on the timeline, in pixels.
const HOUR_HEIGHT: f32 = 60.0;
/// The shortest an event is drawn, so a finger can land on it.
const EVENT_MIN_HEIGHT: f32 = 22.0;
/// The line heights of an event's title and time in the stylesheet.
const TITLE_LINE: f32 = 16.0;
const TIME_LINE: f32 = 15.0;
/// How strongly an event's time is drawn against its title, as on the desktop.
const TIME_ALPHA: f32 = 0.85;

const SCROLL_SCRIPT: &str = r#"
await new Promise(resolve => requestAnimationFrame(resolve));
const scroller = document.querySelector('.timeline-scroll');
const anchor = document.querySelector('.alarm-needle') || document.getElementById('now-line') || document.getElementById('timeline-anchor');
if (scroller && anchor && scroller.clientHeight) {
    scroller.scrollTop += anchor.getBoundingClientRect().top
        - scroller.getBoundingClientRect().top - scroller.clientHeight / 2;
    return true;
}
return false;
"#;

#[cfg(not(target_os = "android"))]
fn main() {
	timeparagon_core::database_sync::start();
	dioxus::LaunchBuilder::desktop()
		.with_cfg(
			dioxus::desktop::Config::new()
				.with_window(
					dioxus::desktop::WindowBuilder::new()
						.with_title("TimeParagon — Day")
						.with_inner_size(dioxus::desktop::LogicalSize::new(1180.0, 900.0))
						.with_min_inner_size(dioxus::desktop::LogicalSize::new(760.0, 560.0)),
				)
				.with_menu(None::<dioxus::desktop::muda::Menu>)
				.with_background_color(window_background()),
		)
		.launch(App);
}

/// What shows before the first paint: the default light scheme's page color.
#[cfg(not(target_os = "android"))]
fn window_background() -> (u8, u8, u8, u8) {
	let [red, green, blue, alpha] = look::Scheme::Light
		.extended()
		.background
		.base
		.color
		.into_rgba8();
	(red, green, blue, alpha)
}

#[cfg(target_os = "android")]
fn main() {
	prepare_android_storage();
	timeparagon_core::database_sync::start();
	// Dioxus disables the context menu by default in release builds by injecting
	// a document-wide `contextmenu` handler that calls `preventDefault()`. On
	// Android the long-press text-selection and paste UI *is* the context menu,
	// so that would leave the OAuth client ID and secret fields with no way to
	// paste. Keep the context menu so those fields work.
	dioxus::LaunchBuilder::new()
		.with_cfg(dioxus::mobile::Config::new().with_disable_context_menu(false))
		.launch(App);
}

/// Point the shared data layer at the app's private internal storage.
#[cfg(target_os = "android")]
fn prepare_android_storage() {
	let Some((files, cache)) = android_storage_dirs() else {
		return;
	};

	let config = files.join("config");
	let data = files.join("data");
	let state = files.join("state");
	for directory in [&config, &data, &state, &cache] {
		let _ = std::fs::create_dir_all(directory);
	}

	// SAFETY: this runs before the Dioxus runtime starts any threads.
	unsafe {
		std::env::set_var("HOME", &files);
		std::env::set_var("XDG_CONFIG_HOME", &config);
		std::env::set_var("XDG_DATA_HOME", &data);
		std::env::set_var("XDG_STATE_HOME", &state);
		std::env::set_var("XDG_CACHE_HOME", &cache);
		// The Rust sync client uses rustls-native-certs. Its Unix defaults
		// probe Termux, so point it at Android's public system trust store.
		if std::env::var_os("SSL_CERT_DIR").is_none() {
			let certificates: Vec<_> = [
				"/apex/com.android.conscrypt/cacerts",
				"/system/etc/security/cacerts",
			]
			.into_iter()
			.filter(|path| std::fs::read_dir(path).is_ok())
			.collect();
			if !certificates.is_empty() {
				if let Ok(paths) = std::env::join_paths(certificates) {
					std::env::set_var("SSL_CERT_DIR", paths);
				}
			}
		}
	}
}

#[cfg(target_os = "android")]
fn android_storage_dirs() -> Option<(std::path::PathBuf, std::path::PathBuf)> {
	use jni::{jni_sig, jni_str, objects::JObject};

	let context = std::panic::catch_unwind(|| ndk_context::android_context()).ok()?;
	let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) };
	vm.attach_current_thread(|env| -> jni::errors::Result<_> {
		let raw_activity = context.context().cast();
		let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity) }?;
		let files = env
			.call_method(
				&activity,
				jni_str!("getFilesDir"),
				jni_sig!("()Ljava/io/File;"),
				&[],
			)?
			.l()?;
		let cache = env
			.call_method(
				&activity,
				jni_str!("getCacheDir"),
				jni_sig!("()Ljava/io/File;"),
				&[],
			)?
			.l()?;
		let files = java_file_path(env, &files)?;
		let cache = java_file_path(env, &cache)?;
		Ok((files, cache))
	})
	.ok()
}

#[cfg(target_os = "android")]
fn java_file_path(
	env: &mut jni::Env<'_>,
	file: &jni::objects::JObject<'_>,
) -> jni::errors::Result<std::path::PathBuf> {
	use jni::{jni_sig, jni_str, objects::JString};

	let path = env
		.call_method(
			file,
			jni_str!("getAbsolutePath"),
			jni_sig!("()Ljava/lang/String;"),
			&[],
		)?
		.l()?;
	let path = JString::cast_local(env, path)?;
	Ok(std::path::PathBuf::from(path.try_to_string(env)?))
}

/// Setup until it is finished, then the app itself.
#[component]
fn App() -> Element {
	let mut finished = use_signal(|| setup::Progress::load().finished);
	use_context_provider(|| setup::Finished(finished));
	if finished() {
		rsx! { app::Main {} }
	} else {
		rsx! { setup::SetupFlow { on_finish: move |_| finished.set(true) } }
	}
}

/// One entry of the navigation card, lit while its page is on show.
fn nav_tab(
	label: &'static str,
	active: bool,
	extra_class: &'static str,
	mut on_press: impl FnMut(()) + 'static,
) -> Element {
	rsx! {
		button {
			class: "nav-tab {extra_class}",
			aria_pressed: active.to_string(),
			onclick: move |_| on_press(()),
			"{label}"
		}
	}
}

enum NavIcon {
	Masonry,
	Life,
	Settings,
}

/// Navbar icons use the desktop's 24-unit drawings.
fn nav_icon(icon: NavIcon) -> Element {
	use look::{life_tree, settings_sliders};
	use timeparagon_core::more_menu::{MASONRY_TILE_RADIUS, MASONRY_TILES};

	let drawing = match icon {
		NavIcon::Masonry => rsx! {
			for (item, [x, y, width, height]) in MASONRY_TILES {
				rect {
					x, y, width, height, rx: MASONRY_TILE_RADIUS,
					fill: "var(--more-{item.slug()})", stroke: "none",
				}
			}
		},
		NavIcon::Life => rsx! {
			path { d: "M11 23H12.9L12.4 9H11.6Z", fill: "currentColor", stroke: "none" }
			path { d: "M11.9 18.2Q9 17.6 7.6 13.6M12.3 17.2Q15 16.8 16.6 13.4", stroke_width: "1.1" }
			for (x, y, radius, shade) in life_tree::LEAVES {
				circle { cx: x, cy: y, r: radius, fill: "var(--life-leaf-{shade})", stroke: "none" }
			}
		},
		NavIcon::Settings => rsx! {
			for (index, slider) in settings_sliders::SLIDERS.into_iter().enumerate() {
				line {
					x1: slider.active_track().0,
					y1: slider.y,
					x2: slider.active_track().1,
					y2: slider.y,
					stroke: "var(--settings-slider-{index})",
					stroke_width: settings_sliders::STROKE_WIDTH,
				}
				line {
					x1: slider.rest_track().0,
					y1: slider.y,
					x2: slider.rest_track().1,
					y2: slider.y,
					stroke_width: settings_sliders::STROKE_WIDTH,
				}
				circle {
					cx: slider.knob_x,
					cy: slider.y,
					r: settings_sliders::KNOB_RADIUS,
					stroke: "var(--settings-slider-{index})",
					stroke_width: settings_sliders::STROKE_WIDTH,
				}
			}
		},
	};
	rsx! {
		svg {
			width: "20", height: "20", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			{drawing}
		}
	}
}

/// Resolve display-only deadline chips and note links to their stored entry.
fn linked_event(snapshot: calendar::Snapshot, id: &str) -> Option<Event> {
	let id = calendar::deadline::source_id(id);
	snapshot.events.into_iter().find(|event| {
		event.id == id
			|| event
				.details
				.task_data
				.as_ref()
				.is_some_and(|data| data.id.to_string() == id)
	})
}

/// Moves the view to another day.
#[derive(Clone, Copy)]
struct DayNav {
	current_day: Signal<NaiveDate>,
	selected_block: Signal<Option<String>>,
	scrolled: Signal<bool>,
	follow_today: Signal<bool>,
	/// Going somewhere else drops whatever was waiting to open.
	pending_open: Signal<Option<String>>,
}

impl DayNav {
	fn go_to(mut self, day: NaiveDate, follow_today: bool) {
		self.current_day.set(day);
		self.selected_block.set(None);
		self.scrolled.set(false);
		self.follow_today.set(follow_today);
		self.pending_open.set(None);
	}
}

/// Where the navigation is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
	/// The day's calendar.
	Do,
	/// The period being planned.
	Plan,
	/// Unfinished, Inbox, Today and Backlog.
	Tasks,
	Habits,
	Life,
	Settings,
}

/// The tabs of the View sheet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ViewTab {
	Calendars,
	Filter,
	Other,
}

/// Chooses what Plan plans, as the desktop's Plan button and menu do.
#[derive(Clone, Copy)]
struct PlanNav {
	page: Signal<Page>,
	view: Signal<PlanView>,
	menu_open: Signal<bool>,
	plan_anchor: Signal<NaiveDate>,
	current_day: Signal<NaiveDate>,
}

impl PlanNav {
	/// Open the selected period, starting a range from the day in view.
	fn choose(mut self, view: PlanView) {
		let was_planning = *self.page.peek() == Page::Plan;
		let changed = *self.view.peek() != view;
		self.menu_open.set(false);
		self.view.set(view);
		if changed || !was_planning {
			self.plan_anchor.set(*self.current_day.peek());
		}
		self.page.set(Page::Plan);
	}
}

/// One of the task lists, over everything loaded with its local edits.
fn task_list(
	tab: TaskTab,
	snapshot: &calendar::Snapshot,
	config: Signal<timeparagon_core::config::Config>,
	signed_in: bool,
	revision: Signal<u32>,
	editing: Signal<Option<Event>>,
	show_create: Signal<bool>,
	create_capture: Signal<ai_input::Capture>,
) -> Element {
	let mut revision = revision;
	let mut show_create = show_create;
	let mut create_capture = create_capture;
	let context = EditContext::new(&config.read(), snapshot);
	rsx! {
		plan::TaskList {
			key: "{tab:?}",
			tab,
			config,
			events: snapshot.events.clone(),
			calendars: snapshot.calendars.clone(),
			context: Some(context),
			signed_in,
			revision,
			editing,
			on_new_task: move |()| {
				create_capture.set(ai_input::Capture::Manual);
				show_create.set(true);
			},
			on_saved: move |()| revision.set(revision() + 1),
		}
	}
}

/// Back, today and forward, as on the desktop: rounded chevrons either side
/// of a ring with a dot at its centre, "you are here".
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
	Back,
	Today,
	Forward,
}

/// A step icon, drawn in the button's text color.
fn step_icon(step: Step) -> Element {
	let shape = match step {
		Step::Back => rsx! { path { d: "M15 5 L8 12 L15 19" } },
		Step::Forward => rsx! { path { d: "M9 5 L16 12 L9 19" } },
		Step::Today => rsx! {
			circle { cx: "12", cy: "12", r: "7.5", stroke_width: "2" }
			circle { cx: "12", cy: "12", r: "3", fill: "currentColor", stroke: "none" }
		},
	};
	rsx! {
		svg {
			class: "step-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2.4",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			{shape}
		}
	}
}

/// Back a day, to today and forward a day, beside the day's picker. A
/// little smaller than the buttons around them so the header fits a phone.
fn day_steps(selected: NaiveDate, today: NaiveDate, nav: DayNav) -> Element {
	let go = move |day: NaiveDate| nav.go_to(day, day == today);
	rsx! {
		div { class: "step-group", role: "group", aria_label: "Move through days",
			button { class: "btn step", title: "Previous day", aria_label: "Previous day",
				onclick: move |_| go(selected - chrono::Duration::days(1)),
				{step_icon(Step::Back)}
			}
			button { class: "btn step", title: "Today", aria_label: "Today",
				onclick: move |_| go(today),
				{step_icon(Step::Today)}
			}
			button { class: "btn step", title: "Next day", aria_label: "Next day",
				onclick: move |_| go(selected + chrono::Duration::days(1)),
				{step_icon(Step::Forward)}
			}
		}
	}
}

/// What picking a day in a month picker moves.
#[derive(Clone, Copy)]
pub(crate) enum Pick {
	/// The day in view.
	Day(DayNav),
	/// The first day of a planning window.
	Anchor(Signal<NaiveDate>),
}

impl Pick {
	fn pick(self, day: NaiveDate, today: NaiveDate) {
		match self {
			Self::Day(nav) => nav.go_to(day, day == today),
			Self::Anchor(mut anchor) => anchor.set(day),
		}
	}
}

/// The picker button, labelled with what is in view, and the month it opens:
/// the desktop's way between days and ranges. The month is named on the left,
/// with a month back, today and a month forward on the right; `preview`
/// marks the days of the range in view.
#[allow(clippy::too_many_arguments)]
pub(crate) fn month_picker(
	label: String,
	selected: NaiveDate,
	preview: Vec<NaiveDate>,
	shows_today: bool,
	today: NaiveDate,
	first_day: FirstDayOfWeek,
	mut open: Signal<bool>,
	mut shown: Signal<NaiveDate>,
	pick: Pick,
) -> Element {
	let month = shown();
	let days = if open() {
		calendar::month_grid(month, first_day)
	} else {
		Vec::new()
	};
	let cells = days.into_iter().map(move |day| {
		let mut class = String::from("month-day");
		if day.month() != month.month() {
			class.push_str(" outside");
		}
		if preview.contains(&day) {
			class.push_str(" in-range");
		}
		if day == selected && preview.is_empty() {
			class.push_str(" selected");
		}
		if day == today {
			class.push_str(" today");
		}
		let number = day.day();
		let holidays = holidays::on(day);
		let holiday = holidays.clone().next();
		let label = holiday.map(|_| {
			let mut label = number.to_string();
			for holiday in holidays.clone() {
				use std::fmt::Write;
				let _ = write!(label, ", {}, {}", holiday.name, holiday.category);
			}
			label
		});
		if holiday.is_some() {
			class.push_str(" month-holiday");
		}
		rsx! {
			button {
				key: "{day}",
				class: "{class}",
				aria_label: label,
				onclick: move |_| {
					open.set(false);
					pick.pick(day, today);
				},
				if let Some(holiday) = holiday {
					span {
						class: "month-holiday-icon",
						aria_hidden: "true",
						style: "--holiday-ink: {css_color(holiday.color)}",
						dangerous_inner_html: holiday.svg,
					}
					span { class: "month-holiday-number", "{number}" }
					span { class: "month-holiday-tooltip", role: "tooltip", hidden: true,
						for holiday in holidays {
							span { key: "{holiday.name}",
								strong { "{holiday.name}" }
								small { "{holiday.category}" }
							}
						}
					}
				} else {
					"{number}"
				}
			}
		}
	});
	let picker = open().then(|| {
		let heading = calendar::month_heading(month);
		rsx! {
			div { class: "month-dismiss", onclick: move |_| open.set(false) }
			div { class: "month-picker", role: "dialog", aria_label: "Choose a day",
				div { class: "month-head",
					span { class: "month-name", "{heading}" }
					button {
						class: "btn icon",
						title: "Previous month",
						aria_label: "Previous month",
						onclick: move |_| {
							if let Some(previous) = month.checked_sub_months(Months::new(1)) {
								shown.set(previous);
							}
						},
						{step_icon(Step::Back)}
					}
					button {
						class: "btn icon",
						title: "Today",
						aria_label: "Today",
						onclick: move |_| {
							open.set(false);
							pick.pick(today, today);
						},
						{step_icon(Step::Today)}
					}
					button {
						class: "btn icon",
						title: "Next month",
						aria_label: "Next month",
						onclick: move |_| {
							if let Some(next) = month.checked_add_months(Months::new(1)) {
								shown.set(next);
							}
						},
						{step_icon(Step::Forward)}
					}
				}
				div { class: "month-grid",
					for weekday in first_day.short_labels() {
						span { key: "{weekday}", class: "month-weekday", "{weekday}" }
					}
					{cells}
				}
			}
		}
	});

	rsx! {
		div { class: "month-anchor",
			button {
				class: if shows_today { "btn today" } else if open() { "btn primary" } else { "btn" },
				aria_expanded: open().to_string(),
				onclick: move |_| {
					if !open() {
						shown.set(calendar::first_of_month(selected));
					}
					open.set(!open());
				},
				"{label} ▾"
			}
			{picker}
		}
	}
}

/// Whether a calendar row offers the desktop's completion checkbox: a task, or
/// a habit occurrence. Deadline markers and hidden details stay plain.
pub(crate) fn shows_completion(event: &Event, search: &Search) -> bool {
	!search.hides_details(event)
		&& !calendar::deadline::is_marker(event)
		&& (event.is_task() || event.details.habit)
}

/// The checkbox for one task or habit, on the right of its row.
pub(crate) fn completion_control(event: &Event) -> Element {
	let event = event.clone();
	rsx! { EventCheck { key: "{event.id}:{event.completed}", event } }
}

/// Toggles completion without opening the event. The tick follows the press
/// immediately, then the calendar reloads the saved copy.
#[component]
fn EventCheck(event: Event) -> Element {
	let incoming = event.completed;
	let mut shown = use_signal(move || incoming);
	let mut busy = use_signal(|| false);
	// Keep the optimistic tick until the reloaded event agrees, including after
	// the save finishes and before that reload lands.
	let checked = if busy() || shown() != incoming {
		shown()
	} else {
		incoming
	};
	let label = if checked {
		"Mark incomplete"
	} else {
		"Mark complete"
	};
	let changes = try_use_context::<calendar_data::Changes>();
	let saved = event.clone();
	rsx! {
		button {
			class: "event-check",
			r#type: "button",
			title: "{label}",
			aria_label: "{label}",
			aria_pressed: "{checked}",
			disabled: busy() || event.details.sending,
			onclick: move |click| {
				click.stop_propagation();
				if busy() || saved.details.sending {
					return;
				}
				let next = !checked;
				shown.set(next);
				busy.set(true);
				let mut updated = saved.clone();
				updated.completed = next;
				updated.details.habit_completed_at =
					updated.completed.then(timeparagon_core::clock::now);
				spawn(async move {
					let result = editor::worker(move || {
						if updated.is_task() {
							calendar::set_linked_task_status(
								&updated,
								if updated.completed {
									tb::TaskStatus::Completed
								} else {
									tb::TaskStatus::Active
								},
							)
						} else {
							calendar::set_habit_completed(&updated)?;
							Ok(updated)
						}
					})
					.await;
					busy.set(false);
					match result {
						Ok(updated) => {
							crate::habits::record_completion(&updated);
							if let Some(calendar_data::Changes(mut changes)) = changes {
								changes.set(changes() + 1);
							}
						}
						Err(_) => shown.set(!next),
					}
				});
			},
			span { class: "event-check-box", "aria-hidden": "true",
				svg {
					class: "event-check-tick",
					view_box: "0 0 14 14",
					fill: "none",
					stroke: "currentColor",
					stroke_width: "1.8",
					stroke_linecap: "round",
					stroke_linejoin: "round",
					path { d: "M2.8 7 L6 10.5 L11.5 3.5" }
				}
			}
		}
	}
}

/// An all-day event: a full-width bar in the event's own color.
fn all_day_chip(
	event: &Event,
	settings: &CalendarSettings,
	calendars: &[calendar::Calendar],
	editing: Signal<Option<Event>>,
	search: &Search,
) -> Element {
	let mut editing = editing;
	let opened = event.clone();
	let color = day::display_color(event, settings, calendars, search);
	let style = event_colors(color);
	let title = if event.completed && !search.hides_details(event) {
		format!("✓ {}", event.title)
	} else {
		day::display_title(event, search)
	};
	let completable = shows_completion(event, search);
	let (invitation, replying) = calendar_data::reply_look(event);
	let sending = event.details.sending || replying;
	let chip_class = if invitation && !search.hides_details(event) {
		"all-day-chip invitation"
	} else {
		"all-day-chip"
	};
	let task = event.clone();
	let open_task = opened.clone();
	rsx! {
		if completable {
			div {
				class: "all-day-chip has-check",
				"data-sending": sending,
				style: "{style}",
				title: "{title}",
				button {
					class: "event-open",
					r#type: "button",
					disabled: sending,
					onclick: move |_| editing.set(Some(open_task.clone())),
					"{title}"
				}
				{completion_control(&task)}
			}
		} else {
			button {
				class: chip_class,
				"data-sending": sending,
				disabled: sending,
				style: "{style}",
				title: "{title}",
				onclick: move |_| editing.set(Some(opened.clone())),
				"{title}"
			}
		}
	}
}

#[allow(clippy::too_many_arguments)]
fn timeline(
	model: &DayModel,
	travel: &[day::TravelBox],
	settings: &CalendarSettings,
	marks: Marks,
	time_format: TimeFormat,
	open_block: Signal<Option<String>>,
	editing: Signal<Option<Event>>,
	sleep_timer: SleepTimer,
	zoom: f32,
	search: &Search,
) -> Element {
	let grid_height = scaled_px(24.0 * HOUR_HEIGHT);
	let hours: Vec<Element> = (0..24u32)
		.map(|row| {
			let top = scaled_px(row as f32 * HOUR_HEIGHT);
			let label = time_format::hour(day::hour_at(model.hour_start, row), time_format);
			rsx! {
				span {
					key: "label-{row}",
					class: "hour-label",
					style: "top: calc({top} + 2px);",
					"{label}"
				}
			}
		})
		.collect();
	let lines: Vec<Element> = (0..24u32)
		.map(|row| {
			let top = scaled_px(row as f32 * HOUR_HEIGHT);
			rsx! {
				div { key: "line-{row}", class: "hour-line", style: "top: {top};" }
			}
		})
		.collect();
	let (event_joins, trip_joins) =
		day::joined_corners(&model.timed, travel, HOUR_HEIGHT * zoom / 60.0);
	let events: Vec<Element> = model
		.timed
		.iter()
		.zip(event_joins)
		.map(|(timed, joined)| {
			timed_event_view(
				timed,
				joined,
				marks.of(&timed.event, settings, search),
				time_format,
				open_block,
				editing,
				sleep_timer,
				zoom,
				search,
			)
		})
		.collect();
	let trips: Vec<Element> = travel
		.iter()
		.zip(trip_joins)
		.map(|(trip, joined)| travel_view(trip, joined, zoom))
		.collect();

	let now_line = model.now_min.map(|minutes| {
		let top = scaled_px(minutes as f32 * HOUR_HEIGHT / 60.0);
		rsx! {
			div { id: "now-line", class: "now-line", style: "top: {top};",
				span { class: "now-dot" }
			}
		}
	});
	let empty = model.timed.is_empty().then(|| {
		rsx! {
			div { class: "timeline-empty",
				span { "Nothing scheduled on the grid for this day." }
			}
		}
	});
	let anchor_top = scaled_px(8.0 * HOUR_HEIGHT);

	let summary = model.summary;
	let summary_class = if summary.needs_attention() {
		"day-summary attention"
	} else {
		"day-summary"
	};

	rsx! {
		section { id: "calendar-pane", class: "timeline-pane", aria_label: "Schedule",
			div { class: "day-overview",
				p { class: "{summary_class}",
					"{summary.unfinished} unfinished. \u{a0}{summary.inbox} in inbox. \u{a0}{summary.unslotted} not slotted in"
				}
				for event in &model.all_day {
					{all_day_chip(event, settings, &model.calendars, editing, search)}
				}
			}
			div { class: "timeline-card",
				div { class: "timeline-scroll",
					div { class: "timeline", style: "height: {grid_height};",
						div { class: "gutter", style: "height: {grid_height};", {hours.into_iter()} }
						div { class: "grid", style: "height: {grid_height};",
							"data-calendar-day": model.day.to_string(),
							"data-hour-start": model.hour_start,
							"data-clock": calendar_gestures::clock_attr(time_format),
							{lines.into_iter()}
							alarms::AlarmLines { day: model.day, hour_start: model.hour_start }
							{events.into_iter()}
							{trips.into_iter()}
							{now_line}
							alarms::AlarmMarks { day: model.day, hour_start: model.hour_start, time_format }
							alarms::AlarmNeedle { day: model.day, hour_start: model.hour_start, time_format }
							{empty}
							div {
								id: "timeline-anchor",
								class: "anchor",
								style: "top: {anchor_top};"
							}
						}
					}
				}
			}
		}
	}
}

/// How an event's text fits in its height.
#[derive(Debug, PartialEq, Eq)]
struct TextFit {
	/// The gap above the title, which shrinks on a short event.
	top: u32,
	/// The most lines the title can take.
	title_lines: u32,
	/// The lines of its time that fit under the title.
	time_lines: usize,
}

/// A title always gets a line, then the time, then the rest goes to the title.
fn text_fit(height: f32, time_lines: usize) -> TextFit {
	let top = (height - TITLE_LINE).clamp(0.0, look::BLOCK_TOP);
	let room = height - top;
	let time_lines = (((room - TITLE_LINE) / TIME_LINE).floor().max(0.0) as usize).min(time_lines);
	let title_lines = ((room - time_lines as f32 * TIME_LINE) / TITLE_LINE)
		.floor()
		.max(1.0) as u32;
	TextFit {
		top: top as u32,
		title_lines,
		time_lines,
	}
}

/// The time written on an event: a sleep block says when to go to bed and rise.
fn event_when(event: &Event, time_format: TimeFormat) -> String {
	if event.details.sleep.is_some() {
		calendar::sleep::time_label(event, time_format)
	} else {
		time_format::event(event, time_format)
	}
}

fn event_label(
	timed: &TimedEvent,
	height: f32,
	time_format: TimeFormat,
	search: &Search,
	marked: &BlockMarks,
) -> Element {
	let when = event_when(&timed.event, time_format);
	let fit = text_fit(height, when.lines().count());
	let title = if search.hides_details(&timed.event) {
		calendar::search::PRIVATE_TITLE.to_owned()
	} else {
		timed.title.clone()
	};
	let times = when
		.lines()
		.take(fit.time_lines)
		.map(str::to_owned)
		.collect::<Vec<_>>();
	rsx! {
		div { class: "event-text",
			div {
				class: "event-title",
				style: "margin-top:{fit.top}px;-webkit-line-clamp:{fit.title_lines};",
				"{title}"
			}
			for time in times {
				div { class: "event-time", "{time}" }
			}
			if marked.any() {
				div { class: "event-marks",
					for mark in marked.marks() {
						{mark_button(mark, marked)}
					}
				}
			}
		}
	}
}

/// One of the icons along the bottom of an event, which opens what it marks:
/// the note in the notes sheet, or the location on the chosen map. Its touch
/// area reaches past the icon, as the icon alone is too small for a finger.
fn mark_button(mark: timeparagon_core::marks::Mark, marked: &BlockMarks) -> Element {
	use timeparagon_core::marks::Mark;
	let (label, note, url) = match mark {
		Mark::Note => ("Open note", marked.note.clone(), None),
		Mark::Location => ("Open location", None, marked.location.clone()),
	};
	// The grid draws outside the app too, for the widget, where there is no
	// notes sheet to open.
	let opening = try_consume_context::<notes::NoteOpening>();
	rsx! {
		span {
			class: "event-mark-hit",
			role: "button",
			"aria-label": label,
			title: label,
			onclick: move |event| {
				event.stop_propagation();
				event.prevent_default();
				if let (Some(id), Some(notes::NoteOpening(mut opening))) = (note.clone(), opening) {
					opening.set(Some(id));
				}
				if let Some(url) = url.clone() {
					notes::open_link(url);
				}
			},
			{mark_icon(mark)}
		}
	}
}

/// The drawing of one of the icons along the bottom of an event.
fn mark_icon(mark: timeparagon_core::marks::Mark) -> Element {
	rsx! {
		svg {
			class: "event-mark",
			"data-mark": mark.name(),
			view_box: "0 0 24 24",
			fill: "none",
			stroke: "currentColor",
			stroke_width: "2",
			stroke_linecap: "round",
			stroke_linejoin: "round",
			"aria-hidden": "true",
			"focusable": "false",
			path { d: mark.path() }
		}
	}
}

/// Where the grid finds what an event's bottom-left icons show: the notes
/// connected to it and the places tasks are given.
#[derive(Clone, Copy)]
pub(crate) struct Marks<'a> {
	pub notes: &'a timeparagon_core::notes::Library,
	/// The habits whose notes show on their events.
	pub habits: &'a timeparagon_core::habits::Library,
	/// The saved places, and the map a location opens on.
	pub travel: &'a timeparagon_core::places::PlaceSettings,
}

impl Marks<'_> {
	/// The note icon and location pin an event shows, and what they open.
	/// Hidden details hide both.
	pub(crate) fn of(
		&self,
		event: &Event,
		settings: &CalendarSettings,
		search: &Search,
	) -> BlockMarks {
		if search.hides_details(event) {
			return BlockMarks::default();
		}
		BlockMarks {
			note: notes::newest_note(self.notes, event, settings, self.habits),
			location: self.travel.location_url(event),
		}
	}
}

/// The icons in an event's bottom-left corner, and what pressing each opens.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct BlockMarks {
	/// The most recently changed note connected to the event.
	pub note: Option<String>,
	/// Where the event happens, as a page of the chosen map, or the link its
	/// location already is.
	pub location: Option<String>,
}

impl BlockMarks {
	/// Whether it shows the note icon and the location pin.
	pub(crate) fn shown(&self) -> (bool, bool) {
		(self.note.is_some(), self.location.is_some())
	}

	pub(crate) fn any(&self) -> bool {
		self.note.is_some() || self.location.is_some()
	}

	/// The icons, in the order they are drawn from the corner.
	pub(crate) fn marks(&self) -> impl Iterator<Item = timeparagon_core::marks::Mark> {
		let (note, location) = self.shown();
		timeparagon_core::marks::marks(note, location)
	}
}

/// The Start sleep or Finish sleep button nights offer on the grid.
#[derive(Clone, Copy)]
struct SleepTimer {
	/// A press is being saved, so the buttons wait.
	busy: bool,
	press: Callback<Event>,
}

#[allow(clippy::too_many_arguments)]
fn timed_event_view(
	timed: &TimedEvent,
	joined: calendar::layout::Joined,
	marked: BlockMarks,
	time_format: TimeFormat,
	open_block: Signal<Option<String>>,
	editing: Signal<Option<Event>>,
	sleep_timer: SleepTimer,
	zoom: f32,
	search: &Search,
) -> Element {
	let mut editing = editing;
	let opened = timed.event.clone();
	let id = timed.event.id.clone();
	let style = event_style(timed, joined, search);
	let height = event_height(timed, zoom);
	let tooltip = format!(
		"{}\n{}\n{}",
		if search.hides_details(&timed.event) {
			calendar::search::PRIVATE_TITLE
		} else {
			&timed.title
		},
		event_when(&timed.event, time_format),
		if search.hides_details(&timed.event) {
			""
		} else {
			&timed.calendar_name
		}
	);
	let label = event_label(timed, height, time_format, search, &marked);
	let (invitation, replying) = calendar_data::reply_look(&timed.event);
	// Locked while a change to it, or an answer to it, is on its way.
	let sending = timed.event.details.sending || replying;

	if timed.time_block {
		let mut open = open_block;
		let planned: u32 = timed.tasks.iter().map(|task| task.minutes).sum();
		let duration = (timed.end_min - timed.start_min).max(1) as f32;
		let occupied_end =
			(timed.scheduled_start_min as f32 + planned as f32).min(timed.end_min as f32);
		let filled = ((occupied_end - timed.start_min as f32).max(0.0) / duration).min(1.0) * 100.0;
		rsx! {
			button {
				key: "{id}",
				class: "grid-event block",
				"data-sending": sending,
				"data-calendar-event": timed.event.id.clone(),
				"data-event-calendar": timed.event.calendar_id.clone(),
				"data-draggable": calendar_gestures::can_drag(&timed.event).to_string(),
				"data-start-min": timed.scheduled_start_min,
				"data-end-min": timed.scheduled_end_min,
				"data-duration": (timed.event.end - timed.event.start).num_minutes(),
				"data-before-start": timed.event.start.timestamp(),
				"data-before-end": timed.event.end.timestamp(),
				disabled: sending,
				style: "{style}--filled-share:{filled:.2};",
				title: "{tooltip}",
				onclick: move |_| open.set(Some(id.clone())),
				div { class: "block-filled", style: "height:{filled:.2}%;" }
				div { class: "block-label", {label} }
				span { class: "block-plan", "Plan" }
			}
		}
	} else if timed.event.is_habit() && !search.hides_details(&timed.event) {
		let mut open = open_block;
		rsx! {
			button {
				key: "{id}",
				class: "grid-event habit",
				"data-sending": sending,
				"data-calendar-event": timed.event.id.clone(),
				"data-event-calendar": timed.event.calendar_id.clone(),
				"data-draggable": calendar_gestures::can_drag(&timed.event).to_string(),
				"data-start-min": timed.scheduled_start_min,
				"data-end-min": timed.scheduled_end_min,
				"data-duration": (timed.event.end - timed.event.start).num_minutes(),
				"data-before-start": timed.event.start.timestamp(),
				"data-before-end": timed.event.end.timestamp(),
				disabled: sending,
				style: "{style}",
				title: "{tooltip}",
				onclick: move |_| open.set(Some(id.clone())),
				div { class: "block-label", onclick: move |event| { event.stop_propagation(); editing.set(Some(opened.clone())); }, {label} }
				span { class: "block-plan", "Record" }
			}
		}
	} else if !search.hides_details(&timed.event)
		&& let Some(timer) = calendar::sleep::timer(&timed.event, timeparagon_core::clock::now())
	{
		// A night splits like a time block: its label opens it, and the
		// button beside it starts or finishes the timer.
		let night = timed.event.clone();
		let disabled = sleep_timer.busy || !sleep::can_press(&night);
		rsx! {
			div {
				key: "{id}",
				class: "grid-event sleep",
				"data-sending": sending,
				"data-calendar-event": timed.event.id.clone(),
				"data-event-calendar": timed.event.calendar_id.clone(),
				"data-draggable": calendar_gestures::can_drag(&timed.event).to_string(),
				"data-start-min": timed.scheduled_start_min,
				"data-end-min": timed.scheduled_end_min,
				"data-duration": (timed.event.end - timed.event.start).num_minutes(),
				"data-before-start": timed.event.start.timestamp(),
				"data-before-end": timed.event.end.timestamp(),
				style: "{style}",
				title: "{tooltip}",
				button {
					class: "sleep-open",
					onclick: move |_| editing.set(Some(opened.clone())),
					{label}
				}
				button {
					class: "sleep-timer",
					disabled,
					onclick: move |_| sleep_timer.press.call(night.clone()),
					"{timer.label()}"
				}
			}
		}
	} else if shows_completion(&timed.event, search) {
		// A task keeps its checkbox on the right. Linked habits keep Record
		// instead, from the branch above.
		let task = timed.event.clone();
		rsx! {
			div {
				key: "{id}",
				class: "grid-event has-check",
				"data-sending": sending,
				"data-calendar-event": timed.event.id.clone(),
				"data-event-calendar": timed.event.calendar_id.clone(),
				"data-draggable": calendar_gestures::can_drag(&timed.event).to_string(),
				"data-start-min": timed.scheduled_start_min,
				"data-end-min": timed.scheduled_end_min,
				"data-duration": (timed.event.end - timed.event.start).num_minutes(),
				"data-before-start": timed.event.start.timestamp(),
				"data-before-end": timed.event.end.timestamp(),
				style: "{style}",
				title: "{tooltip}",
				button {
					class: "event-open",
					r#type: "button",
					disabled: sending,
					onclick: move |_| editing.set(Some(opened.clone())),
					{label}
				}
				{completion_control(&task)}
			}
		}
	} else {
		// An invitation still waiting for an answer is drawn apart, as on the
		// desktop: the soft accent with a dotted edge. Opening it offers the
		// answers at the top of its sheet.
		let class = if !search.hides_details(&timed.event) && invitation {
			"grid-event invitation"
		} else {
			"grid-event"
		};
		rsx! {
			button {
				key: "{id}",
				class,
				"data-sending": sending,
				"data-calendar-event": timed.event.id.clone(),
				"data-event-calendar": timed.event.calendar_id.clone(),
				"data-draggable": calendar_gestures::can_drag(&timed.event).to_string(),
				"data-start-min": timed.scheduled_start_min,
				"data-end-min": timed.scheduled_end_min,
				"data-duration": (timed.event.end - timed.event.start).num_minutes(),
				"data-before-start": timed.event.start.timestamp(),
				"data-before-end": timed.event.end.timestamp(),
				disabled: sending,
				style: "{style}",
				title: "{tooltip}",
				onclick: move |_| editing.set(Some(opened.clone())),
				{label}
			}
		}
	}
}

fn time_block_modal(
	block: &TimeBlock,
	context: &EditContext,
	close: Signal<Option<String>>,
	editing: Signal<Option<Event>>,
	writing: Signal<bool>,
	on_saved: impl FnMut(()) + 'static,
) -> Element {
	let mut editing = editing;
	let edited_block = block.event.clone();
	let planner = block.clone();
	let planner_context = context.clone();
	let on_saved = EventHandler::new(on_saved);
	let mut backdrop_close = close;
	let mut button_close = close;
	let title = block.event.title.clone();
	let time = calendar::event_time_label(&block.event);
	let accent = css_color(
		block
			.event
			.display_color(&context.settings, &context.calendars),
	);
	let planned = block.planned_minutes as i64;
	let capacity = block.capacity_minutes.max(1);
	let pct = (planned as f32 / capacity as f32 * 100.0).clamp(0.0, 100.0);
	let over_by = (planned - capacity).max(0);
	let fill_class = if over_by > 0 {
		"capacity-fill over"
	} else {
		"capacity-fill"
	};
	let planned_label = if block.planned_minutes == 0 {
		"0m".to_owned()
	} else {
		day::duration_label(block.planned_minutes)
	};
	let summary = if over_by > 0 {
		format!(
			"{planned_label} planned of {} · over by {}",
			day::capacity_label(block.capacity_minutes),
			day::duration_label(over_by as u32)
		)
	} else {
		format!(
			"{planned_label} planned of {}",
			day::capacity_label(block.capacity_minutes)
		)
	};
	// A time block is never a habit's, so it needs no habits to find.
	let note_target = notes::target_of(&block.event, &context.settings, &Default::default());
	let task_word = if block.tasks.len() == 1 {
		"task"
	} else {
		"tasks"
	};

	rsx! {
		// Close on the press that starts outside the sheet. Using pointerdown
		// (rather than click) means the tap that opened the sheet cannot also
		// close it, which matters on Android where a synthesized click can
		// arrive after the modal has mounted.
		div {
			class: "modal-backdrop",
			onpointerdown: move |_| {
				if !writing() {
					backdrop_close.set(None);
				}
			},
			div {
				class: "modal",
				onpointerdown: move |event| event.stop_propagation(),
				onclick: move |event| event.stop_propagation(),
				div { class: "modal-head",
					div { class: "modal-mark", style: "background: {accent};" }
					div { class: "modal-titles",
						h2 { class: "modal-title", "{title}" }
						div { class: "modal-sub", "{time}" }
					}
					button {
						class: "modal-close",
						title: "Close",
						disabled: writing(),
						onclick: move |_| button_close.set(None),
						"×"
					}
				}
				div { class: "modal-body",
					button {
						class: "btn editor-wide",
						onclick: move |_| editing.set(Some(edited_block.clone())),
						"Edit block"
					}
					div { class: "block-summary",
						div { class: "summary-line",
							span { "{summary}" }
							span { class: "summary-tasks", "{block.tasks.len()} {task_word}" }
						}
						div { class: "capacity",
							div { class: "{fill_class}", style: "width: {pct}%;" }
						}
					}
					if let Some(target) = note_target {
						notes::LinkedNotes { target }
					}
					div { class: "assigned-head",
						span { class: "section-title", "Assigned tasks" }
						span { class: "count-pill", "{block.tasks.len()}" }
					}
					editor::BlockTasks {
						block: planner,
						context: planner_context,
						busy: writing,
						on_open: move |task| editing.set(Some(task)),
						on_saved,
					}
				}
			}
		}
	}
}

pub(crate) fn status_icon(status: tb::TaskStatus) -> &'static str {
	match status {
		tb::TaskStatus::Active => "○",
		tb::TaskStatus::Completed => "✓",
		tb::TaskStatus::Ignored => "⊘",
	}
}

/// Scale calendar geometry without scaling fonts or finger targets. The webview
/// updates this variable directly during a pinch, avoiding native round trips.
fn scaled_px(pixels: f32) -> String {
	format!("calc({pixels:.4}px * var(--calendar-zoom, 1))")
}

fn event_height(timed: &TimedEvent, zoom: f32) -> f32 {
	((timed.end_min - timed.start_min) as f32 * HOUR_HEIGHT * zoom / 60.0).max(EVENT_MIN_HEIGHT)
}

/// Where a column starts and how wide its span is, as percentages of the grid.
fn column_position(column: usize, columns: usize, span: usize) -> (f32, f32) {
	let width = 100.0 / columns.max(1) as f32;
	(column as f32 * width, span.max(1) as f32 * width)
}

fn column_width(span: f32) -> String {
	format!("calc({span:.4}% - {}px)", look::EVENT_GAP)
}

fn event_style(timed: &TimedEvent, joined: calendar::layout::Joined, search: &Search) -> String {
	let top = scaled_px(timed.start_min as f32 * HOUR_HEIGHT / 60.0);
	let duration = scaled_px((timed.end_min - timed.start_min) as f32 * HOUR_HEIGHT / 60.0);
	let height = format!("max({EVENT_MIN_HEIGHT}px, {duration})");
	let (left, span) = column_position(timed.column, timed.columns, timed.column_span);
	let width = column_width(span);
	let inset = look::EVENT_GAP / 2.0;
	let color = if search.hides_details(&timed.event) {
		calendar::search::PRIVATE_COLOR
	} else {
		timed.color
	};
	let colors = event_colors(color);

	let corners = joined_corners(joined);

	format!(
		"top:{top};height:{height};left:calc({left:.4}% + {inset}px);width:{width};{corners}{colors}"
	)
}

/// Squares the corners where an event meets a neighbour above or below it,
/// so back-to-back events read as one continuous strip.
fn joined_corners(joined: calendar::layout::Joined) -> String {
	// Always reset all four corners. Omitting newly rounded corners can
	// leave a previous square corner behind when the webview patches styles.
	let corners = joined
		.radii(look::EVENT_RADIUS)
		.map(|radius| format!("{radius}px"))
		.join(" ");
	format!("--event-corners:{corners};")
}

/// An event's color and ink, and what the desktop lays over them: its edge,
/// its dimmer time, the share of a time block its tasks fill, and the buttons
/// drawn on it. Each is worked out the way the desktop blends it.
fn event_colors(fill: timeparagon_core::Color) -> String {
	let ink = calendar::colors::on_color(fill);
	let filled = look::over(fill, look::BLOCK_FILLED);
	let action = look::over(fill, look::BLOCK_ACTION);
	format!(
		"background:{};color:{};--ev-edge:{};--ev-time:{};--ev-filled:{};--ev-action:{};--ev-action-filled:{};--ev-action-edge:{};",
		css_color(fill),
		css_color(ink),
		css_color(look::over(fill, look::EVENT_EDGE)),
		css_color(look::over(fill, ink.scale_alpha(TIME_ALPHA))),
		css_color(filled),
		css_color(action),
		css_color(look::over(filled, look::BLOCK_ACTION)),
		css_color(look::over(action, look::EVENT_EDGE)),
	)
}

/// A trip's gray box, with its words only when it is tall enough for them.
fn travel_view(trip: &day::TravelBox, joined: calendar::layout::Joined, zoom: f32) -> Element {
	let style = travel_style(trip, joined);
	if travel_height(trip, zoom) < look::TRAVEL_LABEL_HEIGHT {
		rsx! {
			div { key: "travel-{trip.event_id}", class: "grid-travel blank", style: "{style}" }
		}
	} else {
		rsx! {
			div { key: "travel-{trip.event_id}", class: "grid-travel", style: "{style}", "{trip.label}" }
		}
	}
}

/// How tall a trip's box is at `zoom`, as `travel_style` draws it.
fn travel_height(trip: &day::TravelBox, zoom: f32) -> f32 {
	if trip.minutes == 0 {
		look::TRAVEL_LABEL_HEIGHT
	} else {
		(trip.minutes as f32 * HOUR_HEIGHT * zoom / 60.0).max(look::TRAVEL_MIN_HEIGHT)
	}
}

/// Where a trip's box sits: ending at the start of the event it leads to, in
/// that event's column. It is as tall as the trip takes, though never too
/// short for its rounded corners, or just tall enough for its words while its
/// time isn't known.
fn travel_style(trip: &day::TravelBox, joined: calendar::layout::Joined) -> String {
	let height = if trip.minutes == 0 {
		format!("{}px", look::TRAVEL_LABEL_HEIGHT)
	} else {
		let duration = scaled_px(trip.minutes as f32 * HOUR_HEIGHT / 60.0);
		format!("max({}px, {duration})", look::TRAVEL_MIN_HEIGHT)
	};
	let anchor = scaled_px(trip.anchor_min as f32 * HOUR_HEIGHT / 60.0);
	let top = format!("max(0px, calc({anchor} - {height}))");
	let (left, span) = column_position(trip.column, trip.columns, trip.column_span);
	let width = column_width(span);
	let inset = look::EVENT_GAP / 2.0;
	let background = css_color(calendar::colors::TRAVEL);
	let ink = css_color(calendar::colors::on_color(calendar::colors::TRAVEL));
	let corners = joined_corners(joined);

	format!(
		"top:{top};height:{height};left:calc({left:.4}% + {inset}px);width:{width};{corners}background:{background};color:{ink};"
	)
}

pub(crate) fn css_color(color: timeparagon_core::Color) -> String {
	let red = (color.r.clamp(0.0, 1.0) * 255.0).round() as u8;
	let green = (color.g.clamp(0.0, 1.0) * 255.0).round() as u8;
	let blue = (color.b.clamp(0.0, 1.0) * 255.0).round() as u8;
	format!(
		"rgba({red}, {green}, {blue}, {:.2})",
		color.a.clamp(0.0, 1.0)
	)
}

/// Sync and Google log entries in one list, newest first, as the Log sheet
/// shows them: time, text, whether it failed, and a key for the list.
fn merged_log(
	sync: Vec<timeparagon_core::database_sync::LogEntry>,
	google: Vec<calendar::operations::LogEntry>,
) -> Vec<(String, String, bool, String)> {
	let mut entries: Vec<(chrono::DateTime<chrono::Local>, String, bool, String)> = sync
		.into_iter()
		.map(|entry| {
			(
				entry.at,
				entry.text,
				false,
				format!("sync-{}", entry.sequence),
			)
		})
		.chain(google.into_iter().map(|entry| {
			(
				entry.at,
				entry.text,
				entry.failed,
				format!("google-{}", entry.sequence),
			)
		}))
		.collect();
	entries.sort_by_key(|entry| std::cmp::Reverse(entry.0));
	entries
		.into_iter()
		.map(|(at, text, failed, key)| (at.format("%H:%M:%S").to_string(), text, failed, key))
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::TimeZone;

	#[test]
	fn month_picker_shows_one_icon_for_a_date_with_two_holidays() {
		fn picker() -> Element {
			let today = NaiveDate::from_ymd_opt(2033, 6, 19).unwrap();
			let shown = use_signal(|| calendar::first_of_month(today));
			let open = use_signal(|| true);
			let selected = use_signal(|| today);
			month_picker(
				"Choose a day".into(),
				today,
				Vec::new(),
				true,
				today,
				FirstDayOfWeek::Sunday,
				open,
				shown,
				Pick::Anchor(selected),
			)
		}
		let mut dom = VirtualDom::new(picker);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let (_, cell) = html.split_once("aria-label=\"19, ").unwrap();
		let (cell, _) = cell.split_once("</button>").unwrap();
		assert_eq!(cell.matches("class=\"month-holiday-icon\"").count(), 1);
		assert!(cell.contains("<svg xmlns=\"http://www.w3.org/2000/svg\""));
		assert!(cell.contains("<strong>Juneteenth National Independence Day</strong>"));
		assert!(cell.contains("<strong>Father’s Day</strong>"));
		assert!(cell.contains("<small>Federal holiday</small>"));
		assert!(cell.contains("<small>Cultural holiday</small>"));
	}

	#[test]
	fn separated_events_explicitly_reset_every_corner() {
		let joined = joined_corners(calendar::layout::Joined {
			top_left: true,
			bottom_right: true,
			..Default::default()
		});
		assert_eq!(
			joined,
			format!(
				"--event-corners:0px {}px 0px {}px;",
				look::EVENT_RADIUS,
				look::EVENT_RADIUS
			)
		);
		let separated = joined_corners(calendar::layout::Joined::default());
		let radius = format!("{}px", look::EVENT_RADIUS);
		assert_eq!(
			separated,
			format!("--event-corners:{};", [radius.as_str(); 4].join(" "))
		);
	}

	#[test]
	fn a_short_trip_keeps_its_corners_but_drops_its_words() {
		let trip = day::TravelBox {
			event_id: "standup".into(),
			label: "2 min walk".into(),
			minutes: 2,
			anchor_min: 9 * 60,
			column: 0,
			columns: 1,
			column_span: 1,
			time_block: false,
		};
		assert_eq!(travel_height(&trip, 1.0), look::TRAVEL_MIN_HEIGHT);
		assert!(travel_height(&trip, 1.0) < look::TRAVEL_LABEL_HEIGHT);
		let style = travel_style(&trip, calendar::layout::Joined::default());
		assert!(
			style.contains(&format!("height:max({}px, ", look::TRAVEL_MIN_HEIGHT)),
			"{style}"
		);

		// Zoomed in far enough, the same trip has room for its words.
		assert!(travel_height(&trip, 8.0) >= look::TRAVEL_LABEL_HEIGHT);
		// Without a time yet it keeps the height its words need.
		let unknown = day::TravelBox { minutes: 0, ..trip };
		assert_eq!(travel_height(&unknown, 1.0), look::TRAVEL_LABEL_HEIGHT);
	}

	#[test]
	fn the_log_sheet_merges_sync_and_google_entries_newest_first() {
		let at = chrono::Local
			.with_ymd_and_hms(2026, 11, 18, 9, 0, 0)
			.unwrap();
		let sync = timeparagon_core::database_sync::LogEntry {
			sequence: 7,
			at,
			text: "Database synced".into(),
		};
		let google = calendar::operations::LogEntry {
			sequence: 3,
			at: at + chrono::Duration::seconds(10),
			text: "Saved task".into(),
			failed: false,
		};
		let entries = merged_log(vec![sync], vec![google]);
		assert_eq!(entries.len(), 2);
		assert_eq!((&*entries[0].1, &*entries[0].3), ("Saved task", "google-3"));
		assert_eq!(
			(&*entries[1].1, &*entries[1].3),
			("Database synced", "sync-7")
		);
	}

	#[test]
	fn event_links_and_deadline_chips_open_the_original_task() {
		let mut snapshot = calendar::sample_snapshot();
		let mut task = snapshot.events.remove(0);
		task.id = "task:linked".into();
		task.details.task_data = Some(timeparagon_core::task_db::TaskData {
			id: 42,
			metadata: tb::Metadata {
				deadline: Some(calendar::deadline::Deadline {
					date: snapshot.day.succ_opt().unwrap(),
					time: None,
				}),
				..Default::default()
			},
		});
		snapshot.events = vec![task.clone()];
		let marker = calendar::deadline::marker(&task).unwrap();
		for id in [&task.id, "42", &marker.id] {
			assert_eq!(linked_event(snapshot.clone(), id), Some(task.clone()));
		}
		assert_eq!(linked_event(snapshot, "deleted"), None);
	}

	#[test]
	fn a_short_event_has_room_for_its_title_only() {
		assert_eq!(
			text_fit(15.0, 1),
			TextFit {
				top: 0,
				title_lines: 1,
				time_lines: 0
			}
		);
		assert_eq!(text_fit(30.0, 1).time_lines, 0);
	}

	#[test]
	fn a_tall_event_gives_what_its_time_leaves_to_the_title() {
		let fit = text_fit(60.0, 1);
		assert_eq!(fit.time_lines, 1);
		assert_eq!(fit.title_lines, 2);
	}

	#[test]
	fn a_sleep_block_keeps_both_of_its_time_lines_when_they_fit() {
		assert_eq!(text_fit(64.0, 2).time_lines, 2);
		assert_eq!(text_fit(40.0, 2).time_lines, 1);
	}
}

#[cfg(test)]
mod sheet_tests {
	use super::*;
	use chrono::{Local, TimeZone};
	use timeparagon_core::config::{Config, ProjectsSettings};
	use timeparagon_core::notes::Library;

	fn today() -> NaiveDate {
		NaiveDate::from_ymd_opt(2026, 11, 4).unwrap()
	}

	fn render(app: fn() -> Element) -> String {
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	fn assert_offers(html: &str, wanted: &[&str]) {
		for text in wanted {
			assert!(html.contains(text), "{text} is missing from {html}");
		}
	}

	fn library() -> Library {
		let mut library = Library::default();
		let id = library.create("Trip plan", Vec::new());
		library.edit(&id, |note| {
			note.body = "# Packing\n\n- [x] Passport".to_owned()
		});
		library
	}

	#[test]
	fn the_notes_list_offers_its_notes_search_and_new() {
		fn app() -> Element {
			let mut store = use_hook(notes::NotesStore::new);
			use_hook(move || store.library.set(library()));
			let opening = use_signal(|| None::<String>);
			rsx! {
				notes::NotesSheet {
					store,
					settings: CalendarSettings::default(),
					events: Vec::new(),
					opening,
					on_follow: |_| {},
					on_close: |_| {},
				}
			}
		}
		assert_offers(
			&render(app),
			&["Search notes", ">New<", "Trip plan", "Refresh"],
		);
	}

	#[test]
	fn an_open_note_offers_its_tabs_colors_and_delete() {
		fn app() -> Element {
			let mut store = use_hook(notes::NotesStore::new);
			let id = use_hook(move || {
				let library = library();
				let id = library.notes[0].id.clone();
				store.library.set(library);
				id
			});
			let opening = use_signal(move || Some(id));
			rsx! {
				notes::NotesSheet {
					store,
					settings: CalendarSettings::default(),
					events: Vec::new(),
					opening,
					on_follow: |_| {},
					on_close: |_| {},
				}
			}
		}
		assert_offers(
			&render(app),
			&[
				">Edit<",
				">View<",
				"Open in default app",
				"Trip plan",
				"Butter",
				"Mint",
				"Connected to",
				"Delete note",
			],
		);
	}

	#[test]
	fn adding_offers_every_kind_starting_with_a_task() {
		fn app() -> Element {
			rsx! {
				create::CreateSheet {
					settings: CalendarSettings::default(),
					projects: ProjectsSettings::default(),
					calendars: Vec::new(),
					default_calendar: None,
					day: today(),
					on_created: |_| {},
					on_close: |_| {},
				}
			}
		}
		assert_offers(
			&render(app),
			&[
				">Task<",
				">Event<",
				">Time block<",
				"@home ~30m",
				"goes to the Inbox",
			],
		);
	}

	#[test]
	fn the_filter_tab_offers_each_filter() {
		fn app() -> Element {
			let search = use_signal(|| Search {
				time: chrono::NaiveTime::from_hms_opt(9, 30, 0),
				..Search::default()
			});
			rsx! {
				search::SearchFields {
					search,
					labels: vec!["deep".to_owned()],
					locations: vec!["Office".to_owned()],
					projects: ProjectsSettings::default(),
				}
			}
		}
		let html = render(app);
		assert_offers(
			&html,
			&[
				"Search description",
				"Search filters",
				"Time of day",
				"Any time",
				"Projects",
				"Add project",
				"Labels",
				"Event filters",
				"Show events that are",
				"Only show events with public visibility",
				"Busy or free",
				"Office",
				"deep",
				"Detail filter",
				"Show details by visibility",
				">Clear search<",
			],
		);
		let order = [
			"Search description",
			"Search filters",
			"Time of day",
			"Projects",
			"Labels",
			"Event filters",
			"Show events that are",
			"Only show events with public visibility",
			"Location",
			"Detail filter",
			"Show details by visibility",
			"Clear search",
		];
		for pair in order.windows(2) {
			assert!(
				html.find(pair[0]).unwrap() < html.find(pair[1]).unwrap(),
				"{} must be above {}",
				pair[0],
				pair[1]
			);
		}
	}

	#[test]
	fn the_filter_keeps_empty_fields_visible() {
		fn app() -> Element {
			let search = use_signal(Search::default);
			rsx! { search::SearchFields { search, labels: Vec::new(), locations: Vec::new(), projects: ProjectsSettings::default() } }
		}
		let html = render(app);
		assert_offers(
			&html,
			&[
				"No projects",
				"Add project",
				"Labels",
				"No labels on the events loaded so far",
				"Location",
				"Any location",
			],
		);
	}

	#[test]
	fn the_detail_filter_masks_timed_and_all_day_events_on_the_calendar() {
		fn app() -> Element {
			let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
			let mut private = Event {
				id: "private-event".into(),
				calendar_id: "work".into(),
				title: "Sensitive appointment".into(),
				start,
				end: start + chrono::Duration::hours(1),
				all_day: false,
				color: calendar::colors::DEFAULT_EVENT,
				completed: false,
				details: calendar::Details::default(),
			};
			let mut public = private.clone();
			public.id = "public-event".into();
			public.title = "Public lecture".into();
			public.details.options.visibility = calendar::event_options::Visibility::Public;
			let mut all_day = private.clone();
			all_day.id = "all-day".into();
			all_day.title = "Personal day".into();
			all_day.all_day = true;
			all_day.start = Local.with_ymd_and_hms(2026, 11, 4, 0, 0, 0).unwrap();
			all_day.end = all_day.start + chrono::Duration::days(1);
			private.details.location = "Secret office".into();
			let snapshot = calendar::Snapshot {
				revision: 0,
				calendars: Vec::new(),
				events: vec![private, public, all_day],
				day: today(),
				fetched_at: start,
				notice: None,
			};
			let settings = CalendarSettings::default();
			let model = day::build_model(&snapshot, &settings);
			let editing = use_signal(|| None::<Event>);
			let block = use_signal(|| None::<String>);
			let search = Search {
				details_by_visibility: true,
				..Search::default()
			};
			assert_eq!(
				model
					.timed
					.iter()
					.find(|timed| timed.event.id == "private-event")
					.unwrap()
					.event
					.title,
				"Sensitive appointment"
			);
			timeline(
				&model,
				&[],
				&settings,
				Marks {
					notes: &Default::default(),
					habits: &Default::default(),
					travel: &Default::default(),
				},
				TimeFormat::TwentyFourHour,
				block,
				editing,
				SleepTimer {
					busy: false,
					press: Callback::new(|_| {}),
				},
				1.0,
				&search,
			)
		}
		let html = render(app);
		assert!(html.contains("Public lecture"));
		assert!(html.matches(">Private<").count() >= 2);
		assert!(!html.contains("Sensitive appointment"));
		assert!(!html.contains("Personal day"));
		assert!(!html.contains("Secret office"));
	}

	#[test]
	fn the_notepad_sheet_shows_only_the_notepad() {
		fn app() -> Element {
			let config = use_signal(Config::default);
			rsx! { scratch::ScratchSheet { config, on_close: |_| {} } }
		}
		let html = render(app);
		assert_offers(&html, &[">Notepad<", ">Edit<", ">View<", "Markdown"]);
		for other in [">Brain dump<", ">Projects<"] {
			assert!(!html.contains(other), "{other} is in {html}");
		}
	}

	#[test]
	fn brain_dump_has_its_own_searchable_sheet() {
		fn app() -> Element {
			let config = use_signal(Config::default);
			rsx! { scratch::ScratchSheet { config, page: scratch::Page::BrainDump, on_close: |_| {} } }
		}
		let html = render(app);
		assert_offers(&html, &[">Brain dump<", "Search every page", ">Add today<"]);
		assert!(!html.contains(">Notepad<"), "{html}");
		assert!(!html.contains(">Projects<"), "{html}");
	}

	fn render_list(app: fn() -> Element) -> String {
		render(app)
	}

	fn list_app(tab: TaskTab) -> Element {
		let start = Local.with_ymd_and_hms(2026, 11, 4, 0, 0, 0).unwrap();
		let snapshot = calendar::Snapshot {
			revision: 0,
			calendars: Vec::new(),
			events: Vec::new(),
			day: today(),
			fetched_at: start,
			notice: None,
		};
		let config = use_signal(Config::default);
		let revision = use_signal(|| 0u32);
		let editing = use_signal(|| None::<Event>);
		let create = use_signal(|| false);
		let capture = use_signal(ai_input::Capture::default);
		task_list(
			tab, &snapshot, config, false, revision, editing, create, capture,
		)
	}

	#[test]
	fn grid_events_mark_their_notes_and_locations() {
		fn app() -> Element {
			let at = |hour: u32| Local.with_ymd_and_hms(2026, 11, 4, hour, 0, 0).unwrap();
			let event = |id: &str, hour, location: &str| Event {
				id: id.into(),
				calendar_id: "work".into(),
				title: id.into(),
				start: at(hour),
				end: at(hour + 2),
				all_day: false,
				color: calendar::colors::DEFAULT_EVENT,
				completed: false,
				details: calendar::Details {
					location: location.into(),
					..Default::default()
				},
			};
			let mut run = event("run", 10, "");
			run.details.habit = true;
			run.details.habit_id = Some("run".into());
			let events = vec![
				event("both", 1, "Cafe"),
				event("pin", 4, "Office"),
				event("plain", 7, ""),
				run,
			];
			let settings = CalendarSettings::default();
			let habits = timeparagon_core::habits::Library {
				habits: vec![timeparagon_core::habits::Habit::new("run", "Run")],
				..Default::default()
			};
			let mut library = Library::default();
			library.create(
				"Agenda",
				vec![notes::target_of(&events[0], &settings, &habits).unwrap()],
			);
			// A habit's notes show on its events.
			library.create("Route", vec![notes::habit_link("run", "Run")]);
			let snapshot = calendar::Snapshot {
				revision: 0,
				calendars: vec![],
				events,
				day: today(),
				fetched_at: at(0),
				notice: None,
			};
			let model = day::build_model(&snapshot, &settings);
			let open = use_signal(|| None::<String>);
			let editing = use_signal(|| None::<Event>);
			timeline(
				&model,
				&[],
				&settings,
				Marks {
					notes: &library,
					habits: &habits,
					travel: &Default::default(),
				},
				TimeFormat::TwentyFourHour,
				open,
				editing,
				SleepTimer {
					busy: false,
					press: Callback::new(|_| {}),
				},
				1.0,
				&Search::default(),
			)
		}
		let html = render(app);
		assert_eq!(html.matches("data-mark=\"note\"").count(), 2, "{html}");
		assert_eq!(html.matches("data-mark=\"location\"").count(), 2, "{html}");
		assert_eq!(html.matches("class=\"event-marks\"").count(), 3, "{html}");
		// Each icon is something to press, with a name to be read out.
		assert_eq!(
			html.matches("aria-label=\"Open note\"").count(),
			2,
			"{html}"
		);
		assert_eq!(
			html.matches("aria-label=\"Open location\"").count(),
			2,
			"{html}"
		);
	}

	#[test]
	fn a_blocks_icons_open_its_newest_note_and_its_location_on_the_chosen_map() {
		let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
		let mut event = Event {
			id: "standup".into(),
			calendar_id: "work".into(),
			title: "Standup".into(),
			start,
			end: start + chrono::Duration::hours(1),
			all_day: false,
			color: calendar::colors::DEFAULT_EVENT,
			completed: false,
			details: calendar::Details {
				location: "Cafe Luna".into(),
				..Default::default()
			},
		};
		let settings = CalendarSettings::default();
		let habits = timeparagon_core::habits::Library::default();
		let mut library = Library::default();
		let link = notes::target_of(&event, &settings, &habits).unwrap();
		library.create("Older", vec![link.clone()]);
		let newer = library.create("Newer", vec![link]);
		for note in &mut library.notes {
			note.modified_ms = if note.id == newer { 2 } else { 1 };
		}
		let mut travel = timeparagon_core::places::PlaceSettings::default();
		travel.map_app = timeparagon_core::places::MapApp::GoogleMaps;
		let marks = Marks {
			notes: &library,
			habits: &habits,
			travel: &travel,
		};

		let marked = marks.of(&event, &settings, &Search::default());
		assert_eq!(marked.note.as_deref(), Some(newer.as_str()));
		assert_eq!(
			marked.location.as_deref(),
			Some("https://www.google.com/maps/search/?api=1&query=Cafe%20Luna")
		);

		event.details.location.clear();
		let marked = marks.of(&event, &settings, &Search::default());
		assert_eq!(marked.location, None);
		assert_eq!(marked.shown(), (true, false));
	}

	#[test]
	fn the_calendar_offers_record_for_habits_and_plan_for_time_blocks() {
		fn app() -> Element {
			let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
			let event = Event {
				id: "run".into(),
				calendar_id: "app".into(),
				title: "Run".into(),
				start,
				end: start + chrono::Duration::hours(1),
				all_day: false,
				color: calendar::colors::DEFAULT_EVENT,
				completed: false,
				details: calendar::Details {
					habit: true,
					..Default::default()
				},
			};
			let mut linked = event.clone();
			linked.id = "linked".into();
			linked.details.habit = false;
			linked.details.habit_id = Some("run".into());
			let mut block = event.clone();
			block.id = "block".into();
			block.details.habit = false;
			let snapshot = calendar::Snapshot {
				revision: 0,
				calendars: vec![],
				events: vec![event, linked, block],
				day: today(),
				fetched_at: start,
				notice: None,
			};
			let settings = CalendarSettings {
				app_calendar: Some("app".into()),
				..Default::default()
			};
			let model = day::build_model(&snapshot, &settings);
			let open = use_signal(|| None::<String>);
			let editing = use_signal(|| None::<Event>);
			let timer = SleepTimer {
				busy: false,
				press: EventHandler::new(|_| {}),
			};
			rsx! {
				for timed in &model.timed {
					{timed_event_view(timed, Default::default(), BlockMarks::default(), TimeFormat::TwelveHour, open, editing, timer, 1.0, &Search::default())}
				}
			}
		}
		let html = render(app);
		assert_eq!(html.matches(">Record<").count(), 2, "{html}");
		assert_eq!(html.matches(">Plan<").count(), 1, "{html}");
		assert!(!html.contains("event-check"), "{html}");
	}

	#[test]
	fn an_invitation_keeps_its_look_locked_while_its_answer_is_on_its_way() {
		use calendar::meeting::{Attendance, Guest, PendingReply, Response};
		#[derive(Props, Clone, PartialEq)]
		struct Props {
			/// The answer on its way, if any.
			sending: Option<Response>,
			/// The event's own answer.
			response: Response,
		}
		#[allow(non_snake_case)]
		fn App(props: Props) -> Element {
			let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
			let mut event = Event {
				id: "review".into(),
				calendar_id: "work".into(),
				title: "Review".into(),
				start,
				end: start + chrono::Duration::hours(1),
				all_day: false,
				color: calendar::colors::DEFAULT_EVENT,
				completed: false,
				details: calendar::Details::default(),
			};
			event.details.attendance = Attendance {
				guests: vec![Guest {
					email: "me@example.com".into(),
					response: props.response,
					..Default::default()
				}],
				own_email: Some("me@example.com".into()),
				..Default::default()
			};
			let replies = use_signal(|| {
				props
					.sending
					.map(|response| PendingReply {
						id: "review".into(),
						series: None,
						response,
						was_waiting: true,
					})
					.into_iter()
					.collect::<Vec<_>>()
			});
			use_context_provider(|| calendar_data::Replies(replies));
			let snapshot = calendar::Snapshot {
				revision: 0,
				calendars: vec![],
				events: vec![event],
				day: today(),
				fetched_at: start,
				notice: None,
			};
			let model = day::build_model(&snapshot, &CalendarSettings::default());
			let open = use_signal(|| None::<String>);
			let editing = use_signal(|| None::<Event>);
			let timer = SleepTimer {
				busy: false,
				press: EventHandler::new(|_| {}),
			};
			rsx! {
				for timed in &model.timed {
					{timed_event_view(timed, Default::default(), BlockMarks::default(), TimeFormat::TwelveHour, open, editing, timer, 1.0, &Search::default())}
				}
			}
		}
		let render = |sending, response| {
			let mut dom = VirtualDom::new_with_props(App, Props { sending, response });
			dom.rebuild_in_place();
			dioxus_ssr::render(&dom)
		};

		let waiting = render(None, Response::NeedsAction);
		assert!(waiting.contains("grid-event invitation"), "{waiting}");
		assert!(waiting.contains("data-sending=false"), "{waiting}");

		// Answered but not yet taken by Google: still an invitation, locked.
		let sending = render(Some(Response::Accepted), Response::NeedsAction);
		assert!(sending.contains("grid-event invitation"), "{sending}");
		assert!(sending.contains("data-sending=true"), "{sending}");

		let answered = render(None, Response::Accepted);
		assert!(!answered.contains("invitation"), "{answered}");
	}

	#[test]
	fn tasks_on_the_calendar_have_a_completion_checkbox() {
		fn app() -> Element {
			let start = Local.with_ymd_and_hms(2026, 11, 4, 9, 0, 0).unwrap();
			let task = |id: &str, title: &str, hour: u32, completed: bool| {
				let mut event = Event {
					id: format!("task:{id}"),
					calendar_id: "tasks:inbox".into(),
					title: title.into(),
					start: start + chrono::Duration::hours(i64::from(hour)),
					end: start + chrono::Duration::hours(i64::from(hour) + 1),
					all_day: false,
					color: calendar::colors::DEFAULT_EVENT,
					completed,
					details: calendar::Details::default(),
				};
				event.details.options.visibility = calendar::event_options::Visibility::Public;
				event
			};
			let mut meeting = task("meeting", "Standup", 0, false);
			meeting.id = "meeting".into();
			meeting.calendar_id = "work".into();
			let mut marker = task("due", "Deadline", 3, false);
			marker.id = "deadline:task:write".into();
			let mut hidden = task("secret", "Secret task", 4, false);
			hidden.details.options.visibility = calendar::event_options::Visibility::Private;
			let snapshot = calendar::Snapshot {
				revision: 0,
				calendars: Vec::new(),
				events: vec![
					task("write", "Write notes", 0, false),
					task("done", "File notes", 1, true),
					meeting,
					marker,
					hidden,
				],
				day: today(),
				fetched_at: start,
				notice: None,
			};
			let settings = CalendarSettings::default();
			let model = day::build_model(&snapshot, &settings);
			let editing = use_signal(|| None::<Event>);
			let block = use_signal(|| None::<String>);
			let search = Search {
				details_by_visibility: true,
				..Search::default()
			};
			timeline(
				&model,
				&[],
				&settings,
				Marks {
					notes: &Default::default(),
					habits: &Default::default(),
					travel: &Default::default(),
				},
				TimeFormat::TwentyFourHour,
				block,
				editing,
				SleepTimer {
					busy: false,
					press: Callback::new(|_| {}),
				},
				1.0,
				&search,
			)
		}
		let html = render(app);
		assert_eq!(html.matches("class=\"event-check\"").count(), 2, "{html}");
		assert_eq!(html.matches("Mark complete").count(), 2, "{html}");
		assert_eq!(html.matches("Mark incomplete").count(), 2, "{html}");
		assert!(html.contains("aria-pressed=\"true\""), "{html}");
		assert!(html.contains("Write notes"), "{html}");
		assert!(!html.contains("Secret task"), "{html}");
	}

	#[test]
	fn plan_opens_each_period_from_tasks_and_preserves_range_navigation() {
		fn app() -> Element {
			let mut page = use_signal(|| Page::Tasks);
			let view = use_signal(|| PlanView::MultiDay);
			let mut menu_open = use_signal(|| true);
			let mut plan_anchor = use_signal(|| today() - chrono::Duration::days(7));
			let current_day = use_signal(today);
			use_hook(move || {
				let nav = PlanNav {
					page,
					view,
					menu_open,
					plan_anchor,
					current_day,
				};
				for period in PlanView::ALL {
					page.set(Page::Tasks);
					menu_open.set(true);
					nav.choose(period);
					assert_eq!(*page.peek(), Page::Plan);
					assert_eq!(*view.peek(), period);
					assert!(!*menu_open.peek());
					{
						assert_eq!(*plan_anchor.peek(), today());
						let next = today() + chrono::Duration::days(7);
						plan_anchor.set(next);
						nav.choose(period);
						assert_eq!(*plan_anchor.peek(), next);
					}
				}
			});
			rsx! { div {} }
		}
		render(app);
	}

	#[test]
	fn each_task_list_has_the_desktops_heading_and_empty_note() {
		assert_offers(
			&render_list(|| list_app(TaskTab::Overdue)),
			&[
				"Unfinished",
				"Sort by",
				"Manual order",
				"Nothing unfinished",
			],
		);
		assert_offers(
			&render_list(|| list_app(TaskTab::Inbox)),
			&[
				"Inbox",
				"Tasks waiting to be triaged",
				">New task<",
				"Sort by",
				"Nothing to triage",
			],
		);
		assert_offers(
			&render_list(|| list_app(TaskTab::Today)),
			&["Today", "No tasks left to slot in today"],
		);
		let backlog = render_list(|| list_app(TaskTab::Backlog));
		assert_offers(
			&backlog,
			&[
				"Backlog",
				"Search tasks",
				"No tasks on the Backlog list",
				"Next week or two",
				"Never",
			],
		);
		assert!(!backlog.contains("Sort by"));
	}

	#[test]
	fn every_task_list_can_be_searched_by_title_or_description() {
		for html in [
			render_list(|| list_app(TaskTab::Overdue)),
			render_list(|| list_app(TaskTab::Inbox)),
			render_list(|| list_app(TaskTab::Today)),
			render_list(|| list_app(TaskTab::Backlog)),
		] {
			assert_offers(&html, &["Search title or description…", "Search tasks"]);
		}
	}
}
