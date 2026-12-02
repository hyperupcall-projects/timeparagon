//! Shared wake-up alarms. Android owns recurrence and ringing even when
//! the WebView, network and widget refresh job are unavailable.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

#[cfg(any(target_os = "android", test))]
use std::path::Path;
#[cfg(any(target_os = "android", test))]
use std::path::PathBuf;

use chrono::{Datelike, Timelike};
use dioxus::prelude::*;
#[cfg(any(target_os = "android", test))]
use serde::Deserialize;
use timeparagon_core::sleep_alarms::{Alarm, Settings, SleepAnchor};
use timeparagon_core::{calendar::sleep, config::Config, reminders::Sound};

/// Persist a wall-clock weekly schedule and dated changes, rather than a finite
/// list of timestamps. Native code can advance it indefinitely without Rust.
fn plan(
	settings: &Settings,
	config: &Config,
	events: Vec<timeparagon_core::calendar::Event>,
) -> serde_json::Value {
	let minute = |time: chrono::NaiveTime| time.hour() * 60 + time.minute();
	let overrides: Vec<_> = events
		.into_iter()
		.filter_map(|event| {
			let record = event.details.sleep.as_ref()?;
			let running = record.sleeping();
			let wake = if running {
				sleep::prediction_start(&event) + (event.end - event.start)
			} else {
				record.actual_end.unwrap_or(event.end)
			};
			Some(serde_json::json!({
				"date": record.wake_date.to_string(),
				"finished": record.actual_end.is_some(),
				"at": wake.timestamp_millis(),
				"bedtime": sleep::prediction_start(&event).timestamp_millis(),
			}))
		})
		.collect();
	let changes: Vec<_> = config
		.calendar
		.sleep_schedule_changes
		.iter()
		.map(|change| {
			serde_json::json!({
				"from": change.from.to_string(), "weekday": change.from.weekday().num_days_from_monday(),
				"previous": minute(change.previous.wakeup), "minute": minute(change.times.wakeup),
				"previous_bedtime": minute(change.previous.bedtime), "bedtime": minute(change.times.bedtime),
			})
		})
		.collect();
	serde_json::json!({
		"alarms": settings.alarms.iter().map(|alarm| serde_json::json!({
			"id": alarm.id.to_string(), "enabled": alarm.enabled,
			"offset_minutes": alarm.offset_minutes.clamp(-1440, 1440),
			"volume": alarm.volume.min(100), "sound": crate::reminders::sound_plan(&alarm.sound),
		})).collect::<Vec<_>>(),
		"weekly": config.calendar.sleep_schedule.map(|times| minute(times.wakeup)),
		"bedtimes": config.calendar.sleep_schedule.map(|times| minute(times.bedtime)),
		"automations": config.sleep_automations.rules,
		"changes": changes, "overrides": overrides,
	})
}

#[cfg(target_os = "android")]
pub fn publish(_config: &Config) {
	use std::sync::{
		Mutex,
		atomic::{AtomicBool, Ordering},
	};
	static LOCK: Mutex<()> = Mutex::new(());
	static ARMED: AtomicBool = AtomicBool::new(false);
	let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
	let Some(home) = std::env::var_os("HOME") else {
		return;
	};
	let target = PathBuf::from(home).join("sleep-alarms.json");
	// Read after acquiring the lock, so a delayed publisher cannot restore an
	// older setting or night after another publisher has saved its replacement.
	let config = Config::load();
	let Some(database) = timeparagon_core::task_db::path() else {
		return;
	};
	let Ok(events) = timeparagon_core::calendar::repository::all_events(&database) else {
		return;
	};
	let Ok(bytes) = serde_json::to_vec(&plan(&config.sleep_alarms, &config, events)) else {
		return;
	};
	if std::fs::read(&target).is_ok_and(|old| old == bytes) {
		if ARMED.swap(true, Ordering::Relaxed) {
			return;
		}
	} else if timeparagon_core::fsutil::write_atomic(
		&target,
		&bytes,
		timeparagon_core::fsutil::Kind::Private,
	)
	.is_err()
	{
		return;
	}
	ARMED.store(true, Ordering::Relaxed);
	crate::reminders::broadcast_extras("dev.kofler.timeparagon.sleepalarms.SYNC", &[]);
}

pub fn request_permission() {
	#[cfg(target_os = "android")]
	crate::reminders::send(
		None,
		&[],
		Some("dev.kofler.timeparagon.sleepalarms.AlarmPermissionActivity"),
	);
}

fn test_alarm(id: u64) {
	#[cfg(target_os = "android")]
	crate::reminders::broadcast_extras(
		"dev.kofler.timeparagon.sleepalarms.TEST",
		&[("id", &id.to_string())],
	);
	#[cfg(not(target_os = "android"))]
	let _ = id;
}

fn choose_file(id: u64) {
	#[cfg(target_os = "android")]
	crate::reminders::send(
		None,
		&[("id", &id.to_string())],
		Some("dev.kofler.timeparagon.sleepalarms.AlarmSoundActivity"),
	);
	#[cfg(not(target_os = "android"))]
	let _ = id;
}

fn stop_alarms() {
	#[cfg(target_os = "android")]
	crate::reminders::broadcast_extras("dev.kofler.timeparagon.sleepalarms.STOP", &[]);
}

/// Whether Android's ringing file, read at `now` (Unix milliseconds), says a
/// sleep alarm is still ringing. The file holds when its last alarm ends, so
/// one left behind by a crash stops counting once that time passes.
#[cfg(any(target_os = "android", test))]
fn ringing_at(directory: &Path, now: i64) -> bool {
	std::fs::read(directory.join("sleep-alarm-ringing.json"))
		.ok()
		.and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
		.and_then(|state| state["until"].as_i64())
		.is_some_and(|until| until > now)
}

/// Whether a sleep alarm, real or a test, is ringing on the phone right now.
fn is_ringing() -> bool {
	#[cfg(target_os = "android")]
	{
		std::env::var_os("HOME")
			.is_some_and(|home| ringing_at(Path::new(&home), chrono::Utc::now().timestamp_millis()))
	}
	#[cfg(not(target_os = "android"))]
	false
}

/// Consume durable native Stop receipts only after the night is saved. Keeping
/// the receipt on an error lets Android retry with the original timestamp.
#[cfg(any(target_os = "android", test))]
fn consume_wakeups(
	directory: &Path,
	mut record: impl FnMut(chrono::NaiveDate, chrono::DateTime<chrono::Local>) -> Result<(), String>,
) -> Result<(), String> {
	timeparagon_core::fsutil::locked(&directory.join("consume"), || {
		let entries = match std::fs::read_dir(directory) {
			Ok(entries) => entries,
			Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
			Err(error) => return Err(error.to_string()),
		};
		let mut files = entries
			.filter_map(Result::ok)
			.map(|e| e.path())
			.filter(|path| path.extension().is_some_and(|e| e == "json"))
			.collect::<Vec<_>>();
		files.sort();
		for file in files {
			#[derive(Deserialize)]
			struct Wakeup {
				date: chrono::NaiveDate,
				at: i64,
			}
			let wake: Wakeup =
				serde_json::from_slice(&std::fs::read(&file).map_err(|e| e.to_string())?)
					.map_err(|e| e.to_string())?;
			let at = chrono::DateTime::from_timestamp_millis(wake.at)
				.ok_or("Invalid alarm Stop timestamp")?
				.with_timezone(&chrono::Local);
			record(wake.date, at)?;
			std::fs::remove_file(file).map_err(|e| e.to_string())?;
		}
		Ok(())
	})
}

#[cfg(target_os = "android")]
pub fn record_wakeups(config: &Config) -> Result<(), String> {
	let home = std::env::var_os("HOME").ok_or("Cannot locate alarm Stop receipts")?;
	let mut consumed = false;
	let result = consume_wakeups(
		&PathBuf::from(home).join("sleep-alarm-wakeups"),
		|date, at| {
			if let Some(event) = sleep::record_alarm_wake(&config.calendar, date, at)? {
				crate::sleep::show_finished(&event, config.appearance.time_format);
			}
			// Publish the completed night before removing its cancellation receipt.
			publish(config);
			consumed = true;
			Ok(())
		},
	);
	if consumed {
		// Re-evaluate after removal too: an ignored early Stop may leave the
		// plan unchanged, so publish alone need not send a SYNC broadcast.
		crate::reminders::broadcast_extras("dev.kofler.timeparagon.sleepalarms.SYNC", &[]);
	}
	result
}

#[cfg(any(target_os = "android", test))]
fn picked_sounds() -> Result<Option<Settings>, String> {
	let Some(home) = std::env::var_os("HOME") else {
		return Ok(None);
	};
	let mut next = Config::load().sleep_alarms;
	let mut consumed = Vec::new();
	for alarm in &mut next.alarms {
		let file = PathBuf::from(&home).join(format!("sleep-alarm-pick-{}.json", alarm.id));
		let bytes = match std::fs::read(&file) {
			Ok(bytes) => bytes,
			Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
			Err(error) => return Err(error.to_string()),
		};
		let picked: serde_json::Value =
			serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
		if let Some(message) = picked["error"].as_str() {
			let _ = std::fs::remove_file(file);
			return Err(message.to_owned());
		}
		alarm.sound = Sound::Device {
			name: picked["name"]
				.as_str()
				.ok_or("No audio file name returned")?
				.into(),
			uri: picked["uri"]
				.as_str()
				.ok_or("No audio file returned")?
				.into(),
		};
		consumed.push((alarm.id, file));
	}
	if consumed.is_empty() {
		return Ok(None);
	}
	timeparagon_core::config::update(|config| {
		for alarm in &mut config.sleep_alarms.alarms {
			if consumed.iter().any(|(id, _)| *id == alarm.id)
				&& let Some(picked) = next.alarms.iter().find(|picked| picked.id == alarm.id)
			{
				alarm.sound = picked.sound.clone();
			}
		}
	})
	.map_err(|error| format!("Could not save sleep alarms: {error}"))?;
	for (_, file) in consumed {
		let _ = std::fs::remove_file(file);
	}
	Ok(Some(next))
}

/// What Android says about alarm access and sounds. It is asked again while
/// mounted, quickly at first, so returning from system settings shows what
/// changed. `None` until the phone has answered, so an old answer never shows.
fn use_device_info() -> Signal<Option<crate::reminders::DeviceInfo>> {
	let mut info = use_signal(|| None);
	use_future(move || async move {
		let mut wait = std::time::Duration::from_millis(400);
		loop {
			crate::reminders::request_device_info();
			tokio::time::sleep(wait).await;
			wait = (wait * 2).min(std::time::Duration::from_secs(2));
			if let Some(found) = crate::reminders::device_info()
				&& info.peek().as_ref() != Some(&found)
			{
				info.set(Some(found));
			}
		}
	});
	info
}

/// First-run setup's permission step.
#[component]
pub fn Permissions() -> Element {
	let info = use_device_info();
	let state = info().unwrap_or_default();
	let button = if !alarm_access_ready(&state) {
		"Allow sleep alarms"
	} else if state.alarm_full_screen_allowed == Some(false) {
		"Allow full-screen alarms"
	} else {
		"Check alarm permissions"
	};
	rsx! {
		p { class: "hint", "Allow notifications, Alarms & reminders, and Modes access so sleep alarms can ring with the app closed and the phone asleep. Modes access lets TimeParagon check and adjust Do Not Disturb so your alarms can ring through it. Keep Alarms allowed in every Do Not Disturb or bedtime mode you use." }
		AlarmPermissionStatus { state }
		button { class: "btn", r#type: "button", onclick: move |_| request_permission(), "{button}" }
	}
}

const FULL_SCREEN_ACCESS_HINT: &str = "Allow full-screen alarms to see the dismiss screen when your phone is locked. You can still stop an alarm from its notification.";

fn alarm_access_ready(state: &crate::reminders::DeviceInfo) -> bool {
	state.notifications_enabled == Some(true)
		&& state.exact_alarms_enabled == Some(true)
		&& state.alarm_channel_enabled == Some(true)
		&& state.alarm_dnd_access == Some(true)
		&& state.alarm_dnd_allowed == Some(true)
}

/// What keeps sleep alarms from ringing as expected, each with how to fix it.
fn access_problems(state: &crate::reminders::DeviceInfo) -> Vec<&'static str> {
	let mut problems = Vec::new();
	if state.notifications_enabled == Some(false) {
		problems.push("Notifications are off. Turn them on in Android’s settings under Apps → TimeParagon → Notifications to see and stop ringing alarms.");
	}
	if state.exact_alarms_enabled == Some(false) {
		problems.push("Alarms & reminders access is off, so alarms will not be scheduled. Allow it in Android’s settings under Apps → Special app access → Alarms & reminders.");
	}
	if state.alarm_channel_enabled == Some(false) {
		problems.push("The Sleep alarms notification channel is off. Turn it on in TimeParagon’s notification settings in Android.");
	}
	if state.alarm_dnd_access != Some(true) {
		problems.push("Modes access (Do Not Disturb access) is off. Allow it for TimeParagon in Android’s settings under Apps → Special app access so alarms can ring through Do Not Disturb.");
	}
	if state.alarm_dnd_allowed == Some(false) {
		problems.push("Do Not Disturb is configured to silence alarms. Allow Alarms in Android’s Do Not Disturb or Modes settings, including bedtime modes.");
	}
	if state.alarm_dnd_access == Some(true) && state.alarm_dnd_allowed.is_none() {
		problems.push("Android could not confirm whether Do Not Disturb allows alarms. Check its Alarms setting and test an alarm.");
	}
	problems
}

#[component]
fn AlarmPermissionStatus(state: crate::reminders::DeviceInfo) -> Element {
	let ready = alarm_access_ready(&state);
	rsx! {
		if ready { p { class: "setup-ok", role: "status", "Sleep alarm access is enabled. Test an alarm with your usual Do Not Disturb mode on." } }
		for problem in access_problems(&state) {
			p { key: "{problem}", class: "error-text", "{problem}" }
		}
		if state.alarm_full_screen_allowed == Some(false) {
			p { class: "hint", "{FULL_SCREEN_ACCESS_HINT}" }
		}
	}
}

/// Warns, with how to fix it, when sleep alarms may not ring. Nothing shows
/// once the phone has confirmed everything alarms need.
#[component]
fn AlarmAccessWarning(state: crate::reminders::DeviceInfo) -> Element {
	let problems = access_problems(&state);
	if problems.is_empty() {
		return rsx! {};
	}
	rsx! {
		div { class: "warning-text", role: "status",
			p { strong { "Sleep alarms may not ring" } }
			ul {
				for problem in problems {
					li { key: "{problem}", "{problem}" }
				}
			}
		}
	}
}

/// The scheduling subsections below the weekly sleep schedule.
#[component]
pub fn SleepAlarms(config: Signal<Config>) -> Element {
	let device = use_device_info();
	rsx! {
		AlarmSection { config, device: device() }
		crate::sleep_automations::SleepAutomations { config, device: device() }
	}
}

#[component]
fn AlarmSection(
	mut config: Signal<Config>,
	device: Option<crate::reminders::DeviceInfo>,
) -> Element {
	let mut error = use_signal(|| None::<String>);
	let mut editing = use_signal(|| None::<u64>);
	#[cfg(target_os = "android")]
	use_future(move || async move {
		loop {
			tokio::time::sleep(std::time::Duration::from_secs(2)).await;
			let picked = picked_sounds();
			match picked {
				Ok(Some(_)) => {
					config.set(Config::load());
					error.set(None);
					crate::reminders::republish(&config.peek());
				}
				Err(message) => error.set(Some(message)),
				Ok(None) => {}
			}
		}
	});
	let mut apply =
		move |change: Box<dyn FnOnce(&mut Settings)>| match timeparagon_core::config::update(
			|config| change(&mut config.sleep_alarms),
		) {
			Ok(()) => {
				config.set(Config::load());
				error.set(None);
				crate::reminders::republish(&config.peek());
				true
			}
			Err(message) => {
				error.set(Some(format!("Could not save sleep alarms: {message}")));
				false
			}
		};
	let rows = config().sleep_alarms.alarms.into_iter().map(|alarm| {
		let id = alarm.id;
		rsx! {
			AlarmRow { key: "{id}", alarm, on_edit: move |_| editing.set(Some(id)) }
		}
	});
	let edited = config()
		.sleep_alarms
		.alarms
		.into_iter()
		.find(|alarm| Some(alarm.id) == editing());
	// Access only matters while an alarm is on to ring.
	let access = device
		.clone()
		.filter(|_| config().sleep_alarms.any_enabled());
	rsx! {
		AlarmHeading {}
		if let Some(state) = access {
			if state.alarm_full_screen_allowed == Some(false) {
				p { class: "hint", "{FULL_SCREEN_ACCESS_HINT}" }
				div { class: "state-actions sleep-alarm-actions",
					button { class: "btn", r#type: "button", onclick: move |_| request_permission(), "Allow full-screen alarms" }
				}
			}
			AlarmAccessWarning { state }
		}
		if edited.is_none() {
			if let Some(message) = error() { p { class: "error-text", role: "alert", "{message}" } }
		}
		div { class: "sleep-alarm-list", {rows} }
		div { class: "state-actions sleep-alarm-actions",
			button { class: "btn primary", r#type: "button", onclick: move |_| {
				match timeparagon_core::config::update(|config| config.sleep_alarms.add()) {
				Ok(id) => {
					config.set(Config::load());
					error.set(None);
					crate::reminders::republish(&config.peek());
					editing.set(Some(id));
					request_permission();
				}
				Err(message) => error.set(Some(format!("Could not save sleep alarms: {message}"))),
				}
			}, "Add sleep alarm" }
		}
		if let Some(alarm) = edited {
			AlarmEditor {
				key: "{alarm.id}",
				on_change: move |change: AlarmEdit| {
					let id = alarm.id;
					apply(Box::new(move |s| {
						if let Some(alarm) = s.alarms.iter_mut().find(|a| a.id == id) { change(alarm); }
					}));
				},
				on_delete: move |_| {
					let id = alarm.id;
					if apply(Box::new(move |s| s.alarms.retain(|a| a.id != id))) { editing.set(None); }
				},
				on_close: move |_| editing.set(None),
				error: error(),
				device,
				alarm,
			}
		}
	}
}

const INFO: &str = "Alarm settings sync between devices. Alarms ring on your phone and follow your sleep schedule or current sleep target. Stopping a morning alarm records your wake-up time and cancels later alarms that night. Each alarm uses its own volume, independent of your phone’s alarm volume. Allow Modes access so alarms can ring through Do Not Disturb, and keep Alarms allowed in every mode you use. Test with that mode on.";

#[component]
fn AlarmHeading() -> Element {
	rsx! { crate::sleep::InfoTitle { title: "Sleep alarms", info: INFO, sub: true } }
}

#[component]
fn AlarmRow(alarm: Alarm, on_edit: EventHandler<()>) -> Element {
	let summary = alarm.summary();
	let timing = alarm.timing_label();
	let sound = alarm.sound.label();
	rsx! {
		div { class: "sleep-alarm-row", "data-enabled": "{alarm.enabled}",
			span { class: "sleep-alarm-summary", title: "{summary}", "At " em { "{timing}" } ", play " em { "{sound}" } }
			if !alarm.enabled { span { class: "sleep-alarm-off", "Off" } }
			button { class: "btn small", r#type: "button", aria_label: "Edit {summary}", aria_haspopup: "dialog",
				onclick: move |_| on_edit.call(()), "Edit"
			}
		}
	}
}

type AlarmEdit = Box<dyn FnOnce(&mut Alarm)>;

#[component]
fn AlarmEditor(
	alarm: Alarm,
	on_change: EventHandler<AlarmEdit>,
	on_delete: EventHandler<()>,
	on_close: EventHandler<()>,
	error: Option<String>,
	device: Option<crate::reminders::DeviceInfo>,
) -> Element {
	let id = alarm.id;
	let mut choices = Sound::builtin_choices();
	choices.extend(
		device
			.iter()
			.flat_map(|device| &device.alarm_sounds)
			.map(|sound| Sound::Device {
				name: sound.name.clone(),
				uri: sound.uri.clone(),
			}),
	);
	if !choices.contains(&alarm.sound) {
		choices.push(alarm.sound.clone());
	}
	let selected = choices
		.iter()
		.position(|sound| *sound == alarm.sound)
		.unwrap_or(0);
	let options = choices
		.iter()
		.enumerate()
		.map(|(i, sound)| {
			rsx! {
				option { value: "{i}", selected: i == selected, "{sound.label()}" }
			}
		})
		.collect::<Vec<_>>();
	rsx! {
		div { class: "modal-backdrop", onclick: move |_| on_close.call(()),
			div { class: "modal sleep-alarm-editor", role: "dialog", aria_modal: "true", aria_labelledby: "sleep-alarm-title",
				onclick: move |event| event.stop_propagation(),
				onkeydown: move |event| { if event.key() == Key::Escape { on_close.call(()); } },
				div { class: "modal-head",
					h2 { id: "sleep-alarm-title", class: "modal-title", "Sleep alarm" }
					button { class: "modal-close", r#type: "button", aria_label: "Close sleep alarm", title: "Close",
						onmounted: move |mounted| async move { let _ = mounted.set_focus(true).await; },
						onclick: move |_| on_close.call(()), "×"
					}
				}
				div { class: "modal-body",
					if let Some(message) = error { p { class: "error-text", role: "alert", "{message}" } }
					button { class: "source-row", r#type: "button", role: "switch", aria_checked: "{alarm.enabled}",
						onclick: move |_| {
							on_change.call(Box::new(|alarm| alarm.enabled = !alarm.enabled));
							if !alarm.enabled { request_permission(); }
						},
						span { class: "source-name", "Enabled" }
						span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
					}
					SleepTiming { anchor: SleepAnchor::WakeUp, minutes: alarm.offset_minutes,
						on_change: move |offset| on_change.call(Box::new(move |alarm| alarm.offset_minutes = offset))
					}
					label { class: "alarm-field",
						span { "Sound" }
						select { class: "client-input", value: "{selected}",
							onchange: move |event: FormEvent| { if let Some(sound) = event.value().parse::<usize>().ok().and_then(|i| choices.get(i).cloned()) {
								on_change.call(Box::new(move |alarm| alarm.sound = sound));
							} },
							{options.into_iter()}
						}
					}
					button { class: "btn", r#type: "button", disabled: !cfg!(target_os = "android"), onclick: move |_| choose_file(id), "Choose audio file…" }
					label { class: "alarm-field",
						span { "Volume · {alarm.volume}%" }
						input { r#type: "range", min: "0", max: "100", step: "1", value: "{alarm.volume}", aria_label: "Volume",
							oninput: move |event: FormEvent| { if let Ok(volume) = event.value().parse::<u8>() {
								on_change.call(Box::new(move |alarm| alarm.volume = volume.min(100)));
							} },
						}
					}
					TestAlarm { id }
					if let Some(state) = device { AlarmAccessWarning { state } }
				}
				div { class: "editor-footer",
					button { class: "btn danger", r#type: "button", onclick: move |_| on_delete.call(()), "Delete" }
					button { class: "btn primary", r#type: "button", onclick: move |_| on_close.call(()), "Done" }
				}
			}
		}
	}
}

#[component]
pub(super) fn SleepTiming(
	anchor: SleepAnchor,
	minutes: i32,
	on_change: EventHandler<i32>,
) -> Element {
	let minutes = minutes.clamp(-1440, 1440);
	let direction = minutes.signum();
	rsx! {
		div { class: "alarm-field",
			span { "{anchor.relative_label()}" }
			div { class: "sleep-alarm-timing",
				select { class: "client-input", aria_label: anchor.relative_label(), value: "{direction}",
					onchange: move |event| { if let Ok(direction @ -1..=1) = event.value().parse::<i32>() {
						on_change.call(direction * minutes.abs().max(1));
					} },
					option { value: "-1", selected: direction == -1, "Minutes before" }
					option { value: "0", selected: direction == 0, "{anchor.on_time_label()}" }
					option { value: "1", selected: direction == 1, "Minutes after" }
				}
				if direction != 0 {
					input { class: "client-input", r#type: "number", min: "1", max: "1440", step: "1", aria_label: anchor.minutes_label(), value: "{minutes.abs()}",
						onchange: move |event| { if let Ok(minutes) = event.value().parse::<i32>() {
							on_change.call(direction * minutes.clamp(1, 1440));
						} },
					}
				}
			}
		}
	}
}

/// How long a press holds while Android has not yet confirmed it.
const SETTLE: std::time::Duration = std::time::Duration::from_secs(3);

/// Whether a press stops being shown ahead of Android: once Android agrees, or
/// when it has not within [`SETTLE`], as when the test never started.
fn press_settled(wanted: bool, since: std::time::Instant, ringing: bool) -> bool {
	wanted == ringing || since.elapsed() > SETTLE
}

/// Tests the alarm, then stops it. The button follows what Android reports, so
/// it also reads "Stop ringing" when the test ends by itself or a real alarm
/// rings, and it shows each press at once until Android confirms it.
#[component]
fn TestAlarm(id: u64) -> Element {
	let mut reported = use_signal(is_ringing);
	let mut expected = use_signal(|| None::<(bool, std::time::Instant)>);
	use_future(move || async move {
		loop {
			let ringing = is_ringing();
			if *reported.peek() != ringing {
				reported.set(ringing);
			}
			let settled = (*expected.peek())
				.is_some_and(|(wanted, since)| press_settled(wanted, since, ringing));
			if settled {
				expected.set(None);
			}
			tokio::time::sleep(std::time::Duration::from_millis(250)).await;
		}
	});
	let ringing = expected().map_or(reported(), |(want, _)| want);
	rsx! {
		button {
			class: if ringing { "btn primary" } else { "btn" },
			r#type: "button",
			disabled: !cfg!(target_os = "android"),
			onclick: move |_| {
				if ringing { stop_alarms() } else { test_alarm(id) }
				expected.set(Some((!ringing, std::time::Instant::now())));
			},
			if ringing { "Stop ringing" } else { "Test alarm" }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::{Duration, NaiveDate};
	use dioxus::core::{AttributeValue, ElementId, Mutation, Mutations};
	use dioxus::html::{
		PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData, set_event_converter,
	};
	use std::{any::Any, rc::Rc};
	use timeparagon_core::calendar::{self, Details, Event};

	/// Components with background futures sleep on Tokio, so tests render inside it.
	fn runtime() -> tokio::runtime::Runtime {
		tokio::runtime::Builder::new_current_thread()
			.enable_time()
			.build()
			.unwrap()
	}

	fn listener(edits: &Mutations, name: &str, index: usize) -> ElementId {
		edits
			.edits
			.iter()
			.filter_map(|edit| match edit {
				Mutation::NewEventListener { name: found, id } if found == name => Some(*id),
				_ => None,
			})
			.nth(index)
			.unwrap()
	}

	fn labelled(edits: &Mutations, label: &str) -> ElementId {
		edits
			.edits
			.iter()
			.find_map(|edit| match edit {
				Mutation::SetAttribute {
					name: "aria-label",
					value: AttributeValue::Text(found),
					id,
					..
				} if found == label => Some(*id),
				_ => None,
			})
			.unwrap()
	}

	fn dispatch(dom: &VirtualDom, name: &str, id: ElementId, data: impl Any) {
		let data = Rc::new(PlatformEventData::new(Box::new(data))) as Rc<dyn Any>;
		dom.runtime()
			.handle_event(name, dioxus::core::Event::new(data, true), id);
	}

	/// With `TIMEPARAGON_SLEEP_ALARM_PREVIEW` set, keeps the page to look at.
	fn save_preview(name: &str, html: &str) {
		if let Ok(directory) = std::env::var("TIMEPARAGON_SLEEP_ALARM_PREVIEW") {
			std::fs::write(Path::new(&directory).join(name), format!(
				"<!doctype html><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style>{html}",
				crate::style::STYLESHEET.as_str()
			)).unwrap();
		}
	}

	fn ready_device() -> crate::reminders::DeviceInfo {
		serde_json::from_value(serde_json::json!({
			"notifications_enabled": true,
			"exact_alarms_enabled": true,
			"alarm_channel_enabled": true,
			"alarm_dnd_access": true,
			"alarm_dnd_allowed": true,
		}))
		.unwrap()
	}

	#[test]
	fn alarm_access_requires_confirmed_dnd_policy() {
		let ready = ready_device();
		assert!(alarm_access_ready(&ready));
		let render = |state| dioxus_ssr::render_element(rsx! { AlarmPermissionStatus { state } });
		assert!(render(ready.clone()).contains("Sleep alarm access is enabled"));
		for key in [
			"notifications_enabled",
			"exact_alarms_enabled",
			"alarm_channel_enabled",
			"alarm_dnd_access",
			"alarm_dnd_allowed",
		] {
			for value in [serde_json::json!(false), serde_json::Value::Null] {
				let mut json = serde_json::json!({
					"notifications_enabled": true, "exact_alarms_enabled": true,
					"alarm_channel_enabled": true, "alarm_dnd_access": true,
					"alarm_dnd_allowed": true,
				});
				json[key] = value;
				let state = serde_json::from_value(json).unwrap();
				assert!(!alarm_access_ready(&state), "{key} must be confirmed");
				assert!(!render(state).contains("Sleep alarm access is enabled"));
			}
		}
		let mut blocked = ready.clone();
		blocked.alarm_dnd_allowed = Some(false);
		assert!(render(blocked).contains("Do Not Disturb is configured to silence alarms"));
		let mut full_screen_denied = ready.clone();
		full_screen_denied.alarm_full_screen_allowed = Some(false);
		let html = render(full_screen_denied);
		assert!(html.contains("Sleep alarm access is enabled"));
		assert!(html.contains(FULL_SCREEN_ACCESS_HINT));
		// Device metadata from an older installation must not imply DND is safe,
		// and a legacy muted alarm_volume_audible field must not block readiness.
		let old = serde_json::from_str(
			r#"{"notifications_enabled":true,"exact_alarms_enabled":true,"alarm_channel_enabled":true}"#,
		)
		.unwrap();
		assert!(!alarm_access_ready(&old));
		let legacy_muted = serde_json::from_str(
			r#"{"notifications_enabled":true,"exact_alarms_enabled":true,"alarm_channel_enabled":true,"alarm_dnd_access":true,"alarm_dnd_allowed":true,"alarm_volume_audible":false}"#,
		)
		.unwrap();
		assert!(alarm_access_ready(&legacy_muted));
	}

	#[test]
	fn settings_warn_under_the_heading_only_while_an_enabled_alarm_lacks_access() {
		#[component]
		fn Section(enabled: bool, device: Option<crate::reminders::DeviceInfo>) -> Element {
			let config = use_signal(|| {
				let mut config = Config::default();
				config.sleep_alarms.alarms.push(Alarm {
					enabled,
					..Alarm::default()
				});
				config
			});
			rsx! { AlarmSection { config, device } }
		}
		let render =
			|enabled, device| dioxus_ssr::render_element(rsx! { Section { enabled, device } });
		let mut blocked = ready_device();
		blocked.alarm_dnd_access = Some(false);
		blocked.alarm_dnd_allowed = Some(false);
		let html = render(true, Some(blocked.clone()));
		save_preview("list-warning.html", &html);
		let heading = html.find("About Sleep alarms").unwrap();
		let warning = html.find("Sleep alarms may not ring").unwrap();
		assert!(
			heading < warning && warning < html.find("sleep-alarm-list").unwrap(),
			"{html}"
		);
		// Each problem says how to fix it.
		assert!(html.contains(
			"Allow it for TimeParagon in Android’s settings under Apps → Special app access"
		));
		assert!(html.contains("Allow Alarms in Android’s Do Not Disturb or Modes settings"));
		assert!(!html.contains("Check alarm access"));
		let mut full_screen_denied = ready_device();
		full_screen_denied.alarm_full_screen_allowed = Some(false);
		let html = render(true, Some(full_screen_denied.clone()));
		assert!(html.contains("Allow full-screen alarms</button>"));
		assert!(!html.contains("Sleep alarms may not ring"));
		assert!(!render(false, Some(full_screen_denied)).contains(FULL_SCREEN_ACCESS_HINT));
		for quiet in [
			render(false, Some(blocked)),
			render(true, Some(ready_device())),
			render(true, None),
		] {
			assert!(!quiet.contains("may not ring"), "{quiet}");
		}
	}

	#[test]
	fn the_editor_warns_too_when_the_phone_reports_a_problem() {
		#[component]
		fn Editor(device: Option<crate::reminders::DeviceInfo>) -> Element {
			rsx! {
				AlarmEditor {
					alarm: Alarm::default(),
					error: None,
					device,
					on_change: |_| {},
					on_close: |_| {},
					on_delete: |_| {},
				}
			}
		}
		let runtime = runtime();
		let _runtime = runtime.enter();
		let mut blocked = ready_device();
		blocked.alarm_dnd_allowed = Some(false);
		let editor = |device| dioxus_ssr::render_element(rsx! { Editor { device } });
		let html = editor(Some(blocked));
		save_preview("editor-warning.html", &html);
		assert!(html.contains("Sleep alarms may not ring"));
		assert!(!editor(Some(ready_device())).contains("may not ring"));
	}

	#[test]
	fn test_alarm_turns_primary_as_stop_ringing_and_back() {
		let runtime = runtime();
		let _runtime = runtime.enter();
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		fn button() -> Element {
			rsx! { TestAlarm { id: 1 } }
		}
		let mut dom = VirtualDom::new(button);
		let mounted = dom.rebuild_to_vec();
		let press = listener(&mounted, "click", 0);
		let html = dioxus_ssr::render(&dom);
		assert!(
			html.contains("class=\"btn\"") && html.contains("Test alarm"),
			"{html}"
		);
		for (label, primary) in [("Stop ringing", true), ("Test alarm", false)] {
			dispatch(&dom, "click", press, SerializedMouseData::default());
			dom.render_immediate_to_vec();
			let html = dioxus_ssr::render(&dom);
			assert!(html.contains(label), "{label} missing from {html}");
			assert_eq!(html.contains("btn primary"), primary, "{html}");
		}
	}

	#[test]
	fn a_press_holds_only_until_android_agrees_or_fails_to() {
		let now = std::time::Instant::now();
		let long_ago = now - SETTLE - std::time::Duration::from_secs(1);
		assert!(!press_settled(true, now, false), "starting takes a moment");
		assert!(press_settled(true, now, true), "the test is ringing");
		assert!(!press_settled(false, now, true), "stopping takes a moment");
		assert!(press_settled(false, now, false), "the test has stopped");
		assert!(
			press_settled(true, long_ago, false),
			"the test never started"
		);
		assert!(
			press_settled(false, long_ago, true),
			"the stop never arrived"
		);
	}

	#[test]
	fn ringing_is_read_from_android_and_a_stale_file_expires() {
		let directory = tempfile::tempdir().unwrap();
		let file = directory.path().join("sleep-alarm-ringing.json");
		assert!(!ringing_at(directory.path(), 1_000), "no file, no alarm");
		std::fs::write(&file, r#"{"until": 10000}"#).unwrap();
		assert!(ringing_at(directory.path(), 9_999));
		assert!(
			!ringing_at(directory.path(), 10_000),
			"left behind by a crash"
		);
		std::fs::write(&file, "not json").unwrap();
		assert!(!ringing_at(directory.path(), 1_000));
	}

	#[test]
	fn settings_stays_compact_and_edits_update_the_summary_through_the_popup() {
		use dioxus::html::{Code, Location, Modifiers, SerializedFormData, SerializedKeyboardData};
		let runtime = runtime();
		let _runtime = runtime.enter();

		fn settings() -> Element {
			let config = use_signal(Config::default);
			rsx! { SleepAlarms { config } }
		}
		let mut page = VirtualDom::new(settings);
		page.rebuild_in_place();
		let html = dioxus_ssr::render(&page);
		assert!(!html.contains("class=\"hint\""));
		assert!(!html.contains("<select"));

		fn preview() -> Element {
			let mut alarm = use_signal(|| Alarm {
				offset_minutes: -20,
				sound: Sound::Device {
					name: "Morning".into(),
					uri: "content://morning".into(),
				},
				volume: 25,
				..Alarm::default()
			});
			let mut editing = use_signal(|| false);
			rsx! {
				main { class: "settings-body",
					section { class: "settings-section",
						AlarmHeading {}
						div { class: "sleep-alarm-list",
							AlarmRow { alarm: alarm(), on_edit: move |_| editing.set(true) }
							AlarmRow { alarm: Alarm { id: 2, ..Alarm::default() }, on_edit: |_| {} }
							AlarmRow { alarm: Alarm { id: 3, offset_minutes: 10, enabled: false, ..Alarm::default() }, on_edit: |_| {} }
						}
						div { class: "state-actions sleep-alarm-actions", button { class: "btn primary", "Add sleep alarm" } }
					}
				}
				if editing() {
					AlarmEditor { alarm: alarm(), error: None,
						on_change: move |change: AlarmEdit| change(&mut alarm.write()),
						on_close: move |_| editing.set(false), on_delete: |_| {},
					}
				}
			}
		}
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new(preview);
		let rows = dom.rebuild_to_vec();
		let html = dioxus_ssr::render(&dom);
		for summary in [
			"At <em>T-20m</em>, play <em>Morning</em>",
			"At <em>T-0</em>, play <em>Mobile device default</em>",
			"At <em>T+10m</em>, play <em>Mobile device default</em>",
		] {
			assert!(html.contains(summary), "{html}");
		}
		assert!(!html.contains("role=\"dialog\""));
		assert!(!html.contains("<input"));
		save_preview("list.html", &html);
		dispatch(
			&dom,
			"click",
			labelled(&rows, "Edit At T-20m, play Morning"),
			SerializedMouseData::default(),
		);
		let editor = dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		for control in [
			"role=\"dialog\"",
			"aria-checked=\"true\"",
			"Minutes before",
			"Choose audio file…",
			"Volume · 25%",
			"Test alarm",
			"Delete",
			"Done",
		] {
			assert!(html.contains(control), "{control} missing from {html}");
		}
		// One button tests and stops; access is checked without a button, and
		// nothing warns while the phone has not reported a problem.
		for gone in ["Stop ringing", "Check alarm access", "may not ring"] {
			assert!(!html.contains(gone), "{gone} should not show: {html}");
		}
		save_preview("editor.html", &html);
		// Direction and volume changes must update the saved row immediately.
		dispatch(
			&dom,
			"change",
			labelled(&editor, "Relative to wake up"),
			SerializedFormData::new("1".into(), Vec::new()),
		);
		dom.render_immediate_to_vec();
		dispatch(
			&dom,
			"input",
			listener(&editor, "input", 0),
			SerializedFormData::new("75".into(), Vec::new()),
		);
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("At <em>T+20m</em>, play <em>Morning</em>"));
		assert!(html.contains("Volume · 75%"));
		// Escape keeps the edit and returns to the compact list.
		dispatch(
			&dom,
			"keydown",
			listener(&editor, "keydown", 0),
			SerializedKeyboardData::new(
				Key::Escape,
				Code::Escape,
				Location::Standard,
				false,
				Modifiers::empty(),
				false,
			),
		);
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(!html.contains("role=\"dialog\""));
		assert!(html.contains("At <em>T+20m</em>, play <em>Morning</em>"));
	}

	#[test]
	fn alarm_stop_receipts_keep_the_original_date_and_time_until_a_successful_save() {
		let directory = tempfile::tempdir().unwrap();
		let date = NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		// The alarm belongs to the fourth even if its offset rang after midnight.
		let at = calendar::at_clock(date + Duration::days(1), 0, 15);
		let receipt = directory.path().join("2030-11-04.json");
		let bytes =
			serde_json::to_vec(&serde_json::json!({"date": date, "at": at.timestamp_millis()}))
				.unwrap();
		std::fs::write(&receipt, &bytes).unwrap();
		std::fs::write(directory.path().join("unfinished.json.new"), b"partial").unwrap();
		let mut attempts = 0;
		assert!(
			consume_wakeups(directory.path(), |day, stopped| {
				assert_eq!((day, stopped), (date, at));
				attempts += 1;
				Err("offline".into())
			})
			.is_err()
		);
		assert_eq!(std::fs::read(&receipt).unwrap(), bytes);
		consume_wakeups(directory.path(), |day, stopped| {
			assert_eq!((day, stopped), (date, at));
			attempts += 1;
			Ok(())
		})
		.unwrap();
		assert!(!receipt.exists());
		consume_wakeups(directory.path(), |_, _| panic!("already consumed")).unwrap();
		assert_eq!(attempts, 2);
	}

	#[test]
	fn multiple_alarms_keep_their_offsets_device_sounds_and_independent_volume() {
		let settings = Settings {
			alarms: vec![
				Alarm {
					id: 12,
					offset_minutes: -20,
					volume: 25,
					sound: Sound::Device {
						name: "Morning".into(),
						uri: "content://media/internal/audio/media/12".into(),
					},
					..Alarm::default()
				},
				Alarm {
					id: 13,
					offset_minutes: 0,
					volume: 50,
					..Alarm::default()
				},
				Alarm {
					id: 14,
					offset_minutes: 10,
					volume: 100,
					enabled: false,
					..Alarm::default()
				},
			],
		};
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		timeparagon_core::settings::update(&path, |config: &mut Config| {
			config.sleep_alarms = settings.clone()
		})
		.unwrap();
		let read = timeparagon_core::settings::load::<Config>(&path, |_| {})
			.unwrap()
			.value
			.sleep_alarms;
		assert_eq!(read, settings);
		let plan = plan(&read, &Config::default(), vec![]);
		assert_eq!(plan["alarms"][0]["sound"]["kind"], "device");
		assert_eq!(
			plan["alarms"][0]["sound"]["uri"],
			"content://media/internal/audio/media/12"
		);
		assert_eq!(plan["alarms"][0]["volume"], 25);
		assert_eq!(plan["alarms"][1]["volume"], 50);
		assert_eq!(plan["alarms"][2]["volume"], 100);
		assert_eq!(plan["alarms"][2]["enabled"], false);
		assert_eq!(
			plan["alarms"]
				.as_array()
				.unwrap()
				.iter()
				.map(|a| a["offset_minutes"].as_i64().unwrap())
				.collect::<Vec<_>>(),
			[-20, 0, 10]
		);
	}

	#[test]
	fn running_sleep_uses_target_and_finished_sleep_cancels_remaining_alarms() {
		let day = NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		let at = |h| calendar::at_clock(day, h, 0);
		let mut event = Event {
			id: "night".into(),
			calendar_id: "app".into(),
			title: "Sleep".into(),
			start: at(0),
			end: at(8),
			all_day: false,
			color: sleep::COLOR,
			completed: false,
			details: Details {
				sleep: Some(sleep::Record::planned(day)),
				..Default::default()
			},
		};
		sleep::apply_timer(&mut event, sleep::Timer::Start, at(1)).unwrap();
		let settings = Settings {
			alarms: vec![Alarm::default()],
		};
		let mut config = Config::default();
		config.sleep_automations.add(SleepAnchor::Bedtime);
		config.sleep_automations.add(SleepAnchor::WakeUp);
		let running = plan(&settings, &config, vec![event.clone()]);
		assert_eq!(running["overrides"][0]["at"], at(9).timestamp_millis());
		assert_eq!(running["overrides"][0]["bedtime"], at(1).timestamp_millis());
		assert_eq!(running["overrides"][0]["finished"], false);
		assert_eq!(running["automations"][0]["anchor"], "bedtime");
		assert_eq!(running["automations"][0]["mode"], "bedtime");
		assert_eq!(running["automations"][1]["anchor"], "wake_up");
		assert_eq!(running["automations"][1]["mode"], "off");
		sleep::apply_timer(
			&mut event,
			sleep::Timer::Finish,
			at(7) + Duration::minutes(45),
		)
		.unwrap();
		let finished = plan(&settings, &config, vec![event]);
		assert_eq!(finished["overrides"][0]["finished"], true);
		assert_eq!(
			finished["overrides"][0]["at"],
			(at(7) + Duration::minutes(45)).timestamp_millis()
		);
	}

	#[test]
	fn dated_weekday_changes_survive_the_native_plan() {
		let day = NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		let mut config = Config::default();
		sleep::set_weekday_times(
			&mut config.calendar,
			day,
			sleep::Times {
				wakeup: chrono::NaiveTime::from_hms_opt(9, 15, 0).unwrap(),
				..Default::default()
			},
		);
		let plan = plan(&Settings::default(), &config, vec![]);
		assert_eq!(plan["changes"][0]["from"], "2030-11-04");
		assert_eq!(plan["changes"][0]["weekday"], 0);
		assert_eq!(plan["changes"][0]["minute"], 555);
		assert_eq!(plan["changes"][0]["previous"], 480);
	}
}
