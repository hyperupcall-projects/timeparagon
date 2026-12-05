//! Data for the Android home-screen widget.
//!
//! A widget cannot host the Dioxus WebView, so `android/kotlin` draws it
//! natively from `widget-day.json`, which this module writes into the app's
//! files directory. The app publishes every day it shows for today, and
//! `WidgetRefreshService` calls `refresh` to sync while the app is closed.
//! The snapshot also carries the theme; Kotlin never opens the database.

#[cfg(any(target_os = "android", test))]
use chrono::NaiveDate;
use serde::Serialize;
use timeparagon_core::Color;
use timeparagon_core::calendar::layout::{self, Span};
use timeparagon_core::calendar::{self, Event, time_format};
use timeparagon_core::config::CalendarSettings;
use timeparagon_core::marks::{self, Mark};

use crate::day::{self, DayModel, TimedEvent, TravelBox};

/// The shortest an item is drawn, so a 15-minute task still fits a line of text.
/// Overlaps are packed at this height because that is what shares the screen.
const MIN_DISPLAY_MINUTES: i32 = 30;

const FORMAT: time_format::TimeFormat = time_format::TimeFormat::Compact;

#[derive(Debug, Serialize)]
struct WidgetDay {
	/// Calendar day as `YYYY-MM-DD`.
	day: String,
	/// Minutes after midnight at which the displayed day starts.
	day_start_minutes: i32,
	updated: String,
	hours: Vec<String>,
	all_day: Vec<WidgetAllDay>,
	items: Vec<WidgetItem>,
	/// The outline of each icon an item can show, by name, as SVG path data
	/// on a 24-unit grid. The app owns the shapes, so the widget draws the
	/// same icons as the app's grids.
	mark_paths: std::collections::BTreeMap<&'static str, &'static str>,
}

#[derive(Debug, Serialize)]
struct WidgetAllDay {
	title: String,
	color: String,
}

#[derive(Debug, Serialize)]
struct WidgetItem {
	title: String,
	time: String,
	color: String,
	start: i32,
	end: i32,
	column: usize,
	columns: usize,
	/// The trip that leads to this item, drawn just above it.
	#[serde(skip_serializing_if = "Option::is_none")]
	travel: Option<WidgetTravel>,
	/// The icons in its bottom-left corner, by name, in order: "note" when
	/// notes are connected to it, then "location" when it has one.
	#[serde(skip_serializing_if = "Vec::is_empty")]
	marks: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
struct WidgetTravel {
	label: String,
	color: String,
	/// How long the trip takes, or 0 when the desktop has not worked it out.
	minutes: u32,
	/// Half as wide as the item, as over a time block in the app.
	half_width: bool,
}

fn hex(color: Color) -> String {
	let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
	format!(
		"#{:02x}{:02x}{:02x}",
		channel(color.r),
		channel(color.g),
		channel(color.b)
	)
}

/// Tasks stay in the app. A scheduled task's calendar copy is one too.
fn is_todo(event: &Event) -> bool {
	event.is_task() || event.is_calendar_task()
}

/// `marked` says whether an event has notes and a location, for its icons.
fn widget_day(
	model: &DayModel,
	travel: &[TravelBox],
	settings: &CalendarSettings,
	updated: chrono::DateTime<chrono::Local>,
	marked: impl Fn(&Event) -> (bool, bool),
) -> WidgetDay {
	let timed: Vec<&TimedEvent> = model
		.timed
		.iter()
		.filter(|timed| !is_todo(&timed.event))
		.collect();
	let spans: Vec<Span> = timed
		.iter()
		.map(|timed| Span {
			start_min: timed.start_min,
			end_min: timed.end_min.max(timed.start_min + MIN_DISPLAY_MINUTES),
		})
		.collect();
	// The app's columns already rank the sources left to right.
	let ranks: Vec<usize> = timed.iter().map(|timed| timed.column).collect();
	let packed = layout::pack_prioritized(&spans, &ranks);

	let items = timed
		.iter()
		.zip(&spans)
		.zip(packed)
		.map(|((timed, span), slot)| WidgetItem {
			title: timed.title.clone(),
			time: time_format::event(&timed.event, FORMAT),
			color: hex(timed.color),
			start: span.start_min,
			end: span.end_min,
			column: slot.column,
			columns: slot.columns,
			travel: travel
				.iter()
				.find(|trip| trip.event_id == timed.event.id)
				.map(|trip| WidgetTravel {
					label: trip.label.clone(),
					color: hex(calendar::colors::TRAVEL),
					minutes: trip.minutes,
					half_width: trip.time_block,
				}),
			marks: {
				let (note, location) = marked(&timed.event);
				marks::marks(note, location).map(Mark::name).collect()
			},
		})
		.collect();

	WidgetDay {
		day: model.day.format("%Y-%m-%d").to_string(),
		day_start_minutes: settings.day_end_minutes(),
		updated: time_format::clock(updated, FORMAT),
		hours: (0..24)
			.map(|row| time_format::hour(day::hour_at(model.hour_start, row), FORMAT))
			.collect(),
		all_day: model
			.all_day
			.iter()
			.map(|event| WidgetAllDay {
				title: event.title.clone(),
				color: hex(event.display_color(settings, &model.calendars)),
			})
			.collect(),
		items,
		mark_paths: [Mark::Note, Mark::Location]
			.into_iter()
			.map(|mark| (mark.name(), mark.path()))
			.collect(),
	}
}

#[cfg(target_os = "android")]
fn path() -> Option<std::path::PathBuf> {
	// `prepare_android_storage` points HOME at `Context.getFilesDir()`.
	Some(std::path::PathBuf::from(std::env::var_os("HOME")?).join("widget-day.json"))
}

/// Updates the day, or just its theme while retaining any cached day. Read the
/// saved preference under the same lock as the snapshot write so a background
/// refresh cannot restore an older theme after the app publishes a new one.
#[cfg(any(target_os = "android", test))]
fn write_snapshot(
	path: &std::path::Path,
	day: Option<&WidgetDay>,
	load_theme: impl FnOnce() -> day::Theme,
) -> std::io::Result<bool> {
	use timeparagon_core::fsutil::{Kind, write_atomic};
	timeparagon_core::fsutil::locked(path, || {
		let current = match std::fs::read(path) {
			Ok(bytes) => Some(bytes),
			Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
			Err(error) => return Err(error),
		};
		let mut snapshot = match day {
			Some(day) => serde_json::to_value(day)?,
			None => current
				.as_deref()
				.and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
				.filter(serde_json::Value::is_object)
				.unwrap_or_else(|| serde_json::json!({})),
		};
		snapshot["theme"] = load_theme().name().into();
		let json = serde_json::to_vec(&snapshot)?;
		if current.as_deref() == Some(json.as_slice()) {
			return Ok(false);
		}
		write_atomic(path, &json, Kind::Cache)?;
		Ok(true)
	})
}

#[cfg(target_os = "android")]
fn write(day: Option<&WidgetDay>) -> bool {
	let Some(path) = path() else {
		return false;
	};
	match write_snapshot(&path, day, day::Theme::load) {
		Ok(changed) => changed,
		Err(error) => {
			eprintln!("Could not write widget snapshot: {error}");
			false
		}
	}
}

/// Publishes the saved preference even when no calendar day is available.
#[cfg(target_os = "android")]
pub fn publish_theme() {
	if write(None) {
		notify();
	}
}

/// Publishes the day the app is showing, if it is today. `marked` says
/// whether an event has notes and a location.
#[cfg(target_os = "android")]
pub fn publish(
	model: &DayModel,
	travel: &[TravelBox],
	today: NaiveDate,
	settings: &CalendarSettings,
	updated: chrono::DateTime<chrono::Local>,
	marked: impl Fn(&Event) -> (bool, bool),
) {
	if model.day == today && write(Some(&widget_day(model, travel, settings, updated, marked))) {
		notify();
	}
}

/// Tells the widget to redraw. Only framework classes are looked up here,
/// because this runs on threads whose class loader cannot see the app's.
#[cfg(target_os = "android")]
pub fn notify() {
	use jni::{JValue, jni_sig, jni_str, objects::JObject};

	let context = ndk_context::android_context();
	let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) };
	// Attachment bounds local references and clears Java exceptions on return.
	let _ = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
		// Borrow the runtime-owned context; do not delete its global reference.
		let raw_activity = context.context().cast();
		let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity) }?;
		let action = env.new_string("dev.kofler.timeparagon.widget.DATA_CHANGED")?;
		let intent = env.new_object(
			jni_str!("android/content/Intent"),
			jni_sig!("(Ljava/lang/String;)V"),
			&[JValue::Object(&action)],
		)?;
		let package = env
			.call_method(
				&activity,
				jni_str!("getPackageName"),
				jni_sig!("()Ljava/lang/String;"),
				&[],
			)?
			.l()?;
		env.call_method(
			&intent,
			jni_str!("setPackage"),
			jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"),
			&[JValue::Object(&package)],
		)?;
		env.call_method(
			&activity,
			jni_str!("sendBroadcast"),
			jni_sig!("(Landroid/content/Intent;)V"),
			&[JValue::Object(&intent)],
		)?;
		Ok(())
	});
}

/// Syncs today and saves it for the widget. Blocking; returns false to retry.
#[cfg(target_os = "android")]
fn refresh() -> bool {
	let config = day::load_config();
	if let Err(error) = crate::sleep_alarms::record_wakeups(&config) {
		eprintln!("Could not record alarm wake-up: {error}");
		return false;
	}
	publish_theme();
	// Standalone alarms do not depend on Google sign-in or calendar reminders.
	crate::reminders::publish(&config);
	if !day::signed_in() {
		// Nothing to sync with until the user signs in, so retrying cannot help.
		return true;
	}
	let today = day::today(&config.calendar);
	let Ok(mut snapshot) = day::load_day(today, &config.calendar) else {
		return false;
	};
	crate::habits::name_events(&mut snapshot.events);
	let model = day::build_model(&snapshot, &config.calendar);
	let travel = day::travel_boxes(&model, &config.travel);
	// This runs while the app is closed, so it reads the notes and habits
	// the icons are looked up in for itself.
	let notes = timeparagon_core::notes::directory()
		.map(|directory| timeparagon_core::notes::Library::load(&directory))
		.unwrap_or_default();
	let habits = crate::habits::read(timeparagon_core::task_db::path()).library;
	let marks = crate::Marks {
		notes: &notes,
		habits: &habits,
		travel: &config.travel,
	};
	let search = timeparagon_core::calendar::search::Search::default();
	write(Some(&widget_day(
		&model,
		&travel,
		&config.calendar,
		snapshot.fetched_at,
		|event| marks.of(event, &config.calendar, &search).shown(),
	)));
	if config.reminders.any_enabled()
		|| config.sleep_alarms.any_enabled()
		|| config
			.sleep_automations
			.rules
			.iter()
			.any(|rule| rule.enabled)
	{
		refresh_reminders(&config, today);
	} else {
		crate::sleep_alarms::publish(&config);
	}
	true
}

/// Caches today and tomorrow, so reminders are planned from fresh events even
/// when the app has not been opened, then re-plans them.
#[cfg(target_os = "android")]
fn refresh_reminders(config: &timeparagon_core::config::Config, today: NaiveDate) {
	// Early reminders for tomorrow are due before the next morning's sync.
	if let Some(tomorrow) = today.succ_opt() {
		let _ = day::load_day(tomorrow, &config.calendar);
	}
	crate::reminders::publish(config);
}

/// `WidgetRefreshService.nativeRefresh`. The service runs in its own `:widget`
/// process, so nothing else in there has set up `ndk_context` or the storage
/// paths, and this cannot collide with the WebView activity doing the same.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_kofler_timeparagon_widget_WidgetRefreshService_nativeRefresh<
	'local,
>(
	mut env: jni::EnvUnowned<'local>,
	_service: jni::objects::JObject<'local>,
	context: jni::objects::JObject<'local>,
) -> jni::sys::jboolean {
	static PREPARED: std::sync::Once = std::sync::Once::new();

	env.with_env(|env| -> jni::errors::Result<jni::sys::jboolean> {
		PREPARED.call_once(|| {
			let vm = env.get_java_vm().expect("the JVM called us");
			let context = env.new_global_ref(context).expect("a valid context");
			// SAFETY: both stay valid for the process; the reference is leaked.
			unsafe {
				ndk_context::initialize_android_context(
					vm.get_raw().cast(),
					context.into_raw().cast(),
				);
			}
			crate::prepare_android_storage();
			timeparagon_core::database_sync::start();
		});
		Ok(refresh())
	})
	.resolve::<jni::errors::LogErrorAndDefault>()
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::{DateTime, Local, TimeZone};
	use timeparagon_core::calendar::{Calendar, Details, Snapshot};
	use timeparagon_core::places::{Place, PlaceSettings, SavedRoute, TravelMode};

	fn date() -> NaiveDate {
		NaiveDate::from_ymd_opt(2026, 10, 26).unwrap()
	}

	fn at(hour: u32, minute: u32) -> DateTime<Local> {
		Local
			.from_local_datetime(&date().and_hms_opt(hour, minute, 0).unwrap())
			.single()
			.unwrap()
	}

	fn event(id: &str, calendar_id: &str, start: DateTime<Local>, end: DateTime<Local>) -> Event {
		Event {
			id: id.to_owned(),
			calendar_id: calendar_id.to_owned(),
			title: id.to_owned(),
			start,
			end,
			all_day: false,
			color: calendar::colors::DEFAULT_EVENT,
			completed: false,
			details: Details::default(),
		}
	}

	fn calendar(id: &str) -> Calendar {
		Calendar {
			id: id.to_owned(),
			name: id.to_owned(),
			color: calendar::colors::DEFAULT_EVENT,
			primary: false,
			selected_by_google: true,
		}
	}

	fn build(events: Vec<Event>) -> WidgetDay {
		build_with_travel(events, &PlaceSettings::default())
	}

	fn build_with_travel(events: Vec<Event>, travel: &PlaceSettings) -> WidgetDay {
		let settings = CalendarSettings {
			app_calendar: Some("blocks".into()),
			..CalendarSettings::default()
		};
		let snapshot = Snapshot {
			revision: 0,
			calendars: vec![calendar("blocks"), calendar("work"), calendar("tasks:work")],
			events,
			day: date(),
			fetched_at: at(10, 0),
			notice: None,
		};
		let model = day::build_model(&snapshot, &settings);
		let travel = day::travel_boxes(&model, travel);
		widget_day(&model, &travel, &settings, snapshot.fetched_at, |event| {
			(event.title == "Standup", event.title == "Standup")
		})
	}

	#[test]
	fn short_items_that_would_collide_on_screen_share_columns() {
		// These do not overlap in time, but 15 minutes draws as 30.
		let day = build(vec![
			event("A", "work", at(9, 0), at(9, 15)),
			event("B", "work", at(9, 15), at(9, 30)),
			event("C", "work", at(11, 0), at(12, 0)),
		]);

		assert_eq!(day.items[0].end, 9 * 60 + 30);
		assert_eq!((day.items[0].columns, day.items[1].columns), (2, 2));
		assert_ne!(day.items[0].column, day.items[1].column);
		assert_eq!(day.items[2].columns, 1);
	}

	fn campus_trip() -> PlaceSettings {
		let place = |id: u64, name: &str| Place {
			id,
			name: name.to_owned(),
			address: String::new(),
			place_id: String::new(),
			lat: 0.0,
			lng: 0.0,
			favorite: false,
		};
		PlaceSettings {
			home: Some(1),
			places: vec![place(1, "Home"), place(2, "Campus")],
			default_mode: TravelMode::Bike,
			show: true,
			routes: vec![SavedRoute {
				from: 1,
				to: 2,
				mode: TravelMode::Bike,
				seconds: 1190,
				meters: 5300,
			}],
			..PlaceSettings::default()
		}
	}

	fn at_campus(mut event: Event) -> Event {
		event.details.location = "Campus".into();
		event
	}

	#[test]
	fn a_trip_reaches_the_widget_on_the_item_it_leads_to() {
		let day = build_with_travel(
			vec![
				event("Standup", "work", at(8, 0), at(8, 30)),
				at_campus(event("Lecture", "work", at(9, 0), at(10, 0))),
			],
			&campus_trip(),
		);

		assert!(day.items[0].travel.is_none());
		let travel = day.items[1].travel.as_ref().unwrap();
		assert_eq!(travel.label, "20 min bike ride");
		assert_eq!(travel.minutes, 20);
		assert!(!travel.half_width);

		let json = serde_json::to_value(&day).unwrap();
		assert!(json["items"][0].get("travel").is_none());
		assert_eq!(json["items"][1]["travel"]["minutes"], 20);
		assert!(
			json["items"][1]["travel"]["color"]
				.as_str()
				.unwrap()
				.starts_with('#')
		);
	}

	#[test]
	fn a_trip_is_half_as_wide_over_a_time_block() {
		let day = build_with_travel(
			vec![at_campus(event("Study", "blocks", at(9, 0), at(10, 0)))],
			&campus_trip(),
		);
		assert!(day.items[0].travel.as_ref().unwrap().half_width);
	}

	#[test]
	fn the_file_format_matches_what_the_kotlin_reader_expects() {
		let day = build(vec![event("Standup", "work", at(9, 0), at(10, 0))]);
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("widget-day.json");
		write_snapshot(&path, Some(&day), || day::Theme::DarkHighContrast).unwrap();
		let json: serde_json::Value =
			serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();

		assert_eq!(json["theme"], "dark-high-contrast");
		assert_eq!(json["day"], "2026-10-26");
		assert_eq!(json["hours"][15], "3p");
		assert_eq!(json["updated"], "10a");
		assert_eq!(json["items"][0]["start"], 540);
		assert_eq!(json["items"][0]["end"], 600);
		assert!(json["items"][0]["color"].as_str().unwrap().starts_with('#'));
		assert_eq!(
			json["items"][0]["marks"],
			serde_json::json!(["note", "location"])
		);
		for mark in [Mark::Note, Mark::Location] {
			assert_eq!(json["mark_paths"][mark.name()], mark.path());
		}
	}

	#[test]
	fn an_item_without_notes_or_a_location_has_no_icons() {
		let day = build(vec![event("Lunch", "work", at(12, 0), at(13, 0))]);
		assert!(day.items[0].marks.is_empty());
		let json = serde_json::to_value(&day).unwrap();
		assert!(json["items"][0].get("marks").is_none());
	}

	#[test]
	fn changing_theme_retains_the_cached_day_and_does_not_rewrite_unchanged_data() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("widget-day.json");
		let day = build(vec![event("Standup", "work", at(9, 0), at(10, 0))]);
		write_snapshot(&path, Some(&day), || day::Theme::Light).unwrap();
		assert!(write_snapshot(&path, None, || day::Theme::SystemHighContrast).unwrap());
		let mut json: serde_json::Value =
			serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
		assert_eq!(
			json.as_object_mut().unwrap().remove("theme").unwrap(),
			"system-high-contrast"
		);
		assert_eq!(json, serde_json::to_value(&day).unwrap());
		assert!(!write_snapshot(&path, None, || day::Theme::SystemHighContrast).unwrap());
	}

	#[test]
	fn theme_is_available_before_the_first_day_and_survives_the_first_calendar_update() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("widget-day.json");
		assert!(write_snapshot(&path, None, || day::Theme::Dark).unwrap());
		let json: serde_json::Value =
			serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
		assert_eq!(json, serde_json::json!({"theme": "dark"}));
		let day = build(vec![]);
		write_snapshot(&path, Some(&day), || day::Theme::Dark).unwrap();
		let json: serde_json::Value =
			serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
		assert_eq!(json["theme"], "dark");
		assert_eq!(json["day"], "2026-10-26");
	}
}
