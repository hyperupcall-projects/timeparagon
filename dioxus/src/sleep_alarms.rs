//! Phone-local wake-up alarms. Android owns recurrence and ringing even when
//! the WebView, network and widget refresh job are unavailable.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::path::{Path, PathBuf};

use chrono::{Datelike, Timelike};
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use timeparagon_core::{calendar::sleep, config::Config, reminders::Sound};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Alarm {
	id: u64,
	enabled: bool,
	/// Negative before wake-up, zero on time, positive afterwards.
	offset_minutes: i32,
	sound: Sound,
	volume: u8,
}

impl Default for Alarm {
	fn default() -> Self {
		Self {
			id: 1,
			enabled: true,
			offset_minutes: 0,
			sound: Sound::Default,
			volume: 80,
		}
	}
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
	alarms: Vec<Alarm>,
}

fn path() -> Option<PathBuf> {
	Some(
		timeparagon_core::config::project_dirs()?
			.data_local_dir()
			.join("sleep-alarm-settings.json"),
	)
}

fn load() -> Result<Settings, String> {
	let Some(path) = path() else {
		return Err("Cannot locate the sleep alarm settings".into());
	};
	match std::fs::read(path) {
		Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string()),
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
		Err(error) => Err(error.to_string()),
	}
}

pub fn any_enabled() -> bool {
	load().is_ok_and(|settings| settings.alarms.iter().any(|alarm| alarm.enabled))
}

fn save_at(path: &Path, settings: &Settings) -> Result<(), String> {
	let bytes = serde_json::to_vec_pretty(settings).map_err(|error| error.to_string())?;
	if let Some(parent) = path.parent() {
		std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
	}
	timeparagon_core::fsutil::write_atomic(path, &bytes, timeparagon_core::fsutil::Kind::Private)
		.map_err(|error| format!("Could not save sleep alarms: {error}"))
}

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
				event.end
			};
			Some(serde_json::json!({
				"date": record.wake_date.to_string(),
				"finished": record.actual_end.is_some(),
				"at": wake.timestamp_millis(),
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
	let Ok(settings) = load() else {
		return;
	};
	// Read after acquiring the lock, so a delayed publisher cannot restore an
	// older setting or night after another publisher has saved its replacement.
	let config = Config::load();
	let Some(database) = timeparagon_core::task_db::path() else {
		return;
	};
	let Ok(events) = timeparagon_core::calendar::repository::all_events(&database) else {
		return;
	};
	let Ok(bytes) = serde_json::to_vec(&plan(&settings, &config, events)) else {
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

#[cfg(target_os = "android")]
fn picked_sounds(settings: &Settings) -> Result<Option<Settings>, String> {
	let Some(home) = std::env::var_os("HOME") else {
		return Ok(None);
	};
	let mut next = settings.clone();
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
		consumed.push(file);
	}
	if consumed.is_empty() {
		return Ok(None);
	}
	save_at(
		&path().ok_or("Cannot locate the sleep alarm settings")?,
		&next,
	)?;
	for file in consumed {
		let _ = std::fs::remove_file(file);
	}
	Ok(Some(next))
}

/// Keep polling while mounted so returning from settings reflects denials too.
fn use_alarm_device_info() -> Signal<crate::reminders::DeviceInfo> {
	let mut info = use_signal(|| crate::reminders::device_info().unwrap_or_default());
	use_future(move || async move {
		loop {
			crate::reminders::request_device_info();
			tokio::time::sleep(std::time::Duration::from_secs(2)).await;
			if let Some(found) = crate::reminders::device_info() {
				if found != *info.peek() {
					info.set(found);
				}
			}
		}
	});
	info
}

/// First-run setup's permission step.
#[component]
pub fn Permissions() -> Element {
	let info = use_alarm_device_info();
	let state = info();
	let ready = alarm_access_ready(&state);
	rsx! {
		p { class: "hint", "Allow notifications, Alarms & reminders, and Do Not Disturb access so sleep alarms can ring with the app closed and the phone asleep. Keep Alarms allowed in every Do Not Disturb or bedtime mode you use." }
		AlarmPermissionStatus { state }
		button { class: "btn", r#type: "button", onclick: move |_| request_permission(),
			if ready { "Check alarm permissions" } else { "Allow sleep alarms" }
		}
	}
}

#[component]
fn AlarmAccessWarnings() -> Element {
	let info = use_alarm_device_info();
	rsx! { AlarmPermissionStatus { state: info() } }
}

fn alarm_access_ready(state: &crate::reminders::DeviceInfo) -> bool {
	state.notifications_enabled == Some(true)
		&& state.exact_alarms_enabled == Some(true)
		&& state.alarm_channel_enabled == Some(true)
		&& state.alarm_dnd_access == Some(true)
		&& state.alarm_dnd_allowed == Some(true)
		&& state.alarm_volume_audible == Some(true)
}

#[component]
fn AlarmPermissionStatus(state: crate::reminders::DeviceInfo) -> Element {
	let ready = alarm_access_ready(&state);
	rsx! {
		if ready { p { class: "setup-ok", role: "status", "Sleep alarm access is enabled. Test an alarm with your usual Do Not Disturb mode on." } }
		if state.notifications_enabled == Some(false) { p { class: "error-text", "Notifications are off. Allow them to see and stop ringing alarms." } }
		if state.exact_alarms_enabled == Some(false) { p { class: "error-text", "Alarms & reminders access is off. Sleep alarms will not be scheduled until it is allowed." } }
		if state.alarm_channel_enabled == Some(false) { p { class: "error-text", "The Sleep Alarms notification channel is off. Enable it in Android notification settings." } }
		if state.alarm_dnd_access != Some(true) { p { class: "error-text", "Allow Do Not Disturb access so TimeParagon can check and enable alarm interruptions." } }
		if state.alarm_dnd_allowed == Some(false) { p { class: "error-text", "Do Not Disturb is configured to silence alarms. Allow Alarms in Android’s Do Not Disturb or Modes settings, including bedtime modes." } }
		if state.alarm_dnd_access == Some(true) && state.alarm_dnd_allowed.is_none() { p { class: "error-text", "Android could not confirm whether Do Not Disturb allows alarms. Check its Alarms setting and test an alarm." } }
		if state.alarm_volume_audible == Some(false) { p { class: "error-text", "Your phone’s alarm volume is zero. Turn it up in Android sound settings to hear sleep alarms." } }
	}
}

#[component]
pub fn SleepAlarms(config: Signal<Config>) -> Element {
	let initial = use_hook(load);
	let mut settings = use_signal(|| initial.clone().unwrap_or_default());
	let mut error = use_signal(|| initial.err());
	let mut editing = use_signal(|| None::<u64>);
	#[cfg(target_os = "android")]
	use_future(move || async move {
		loop {
			tokio::time::sleep(std::time::Duration::from_secs(2)).await;
			let picked = picked_sounds(&settings.peek());
			match picked {
				Ok(Some(next)) => {
					settings.set(next);
					error.set(None);
					crate::reminders::republish(&config.peek());
				}
				Err(message) => error.set(Some(message)),
				Ok(None) => {}
			}
		}
	});
	let mut apply = move |change: Box<dyn FnOnce(&mut Settings)>| {
		let mut next = settings.peek().clone();
		change(&mut next);
		let result = path()
			.ok_or_else(|| "Cannot locate the sleep alarm settings".to_owned())
			.and_then(|path| save_at(&path, &next));
		match result {
			Ok(()) => {
				settings.set(next);
				error.set(None);
				crate::reminders::republish(&config.peek());
				true
			}
			Err(message) => {
				error.set(Some(message));
				false
			}
		}
	};
	let rows = settings().alarms.into_iter().map(|alarm| {
		let id = alarm.id;
		rsx! {
			AlarmRow { key: "{id}", alarm, on_edit: move |_| editing.set(Some(id)) }
		}
	});
	let edited = settings()
		.alarms
		.into_iter()
		.find(|alarm| Some(alarm.id) == editing());
	rsx! {
		AlarmHeading {}
		if edited.is_none() {
			if let Some(message) = error() { p { class: "error-text", role: "alert", "{message}" } }
		}
		div { class: "sleep-alarm-list", {rows} }
		div { class: "state-actions sleep-alarm-actions",
			button { class: "btn primary", r#type: "button", onclick: move |_| {
				let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_micros() as u64;
				let id = now.max(settings.peek().alarms.iter().map(|a| a.id).max().unwrap_or(0).saturating_add(1));
				if apply(Box::new(move |s| s.alarms.push(Alarm { id, ..Alarm::default() }))) {
					editing.set(Some(id));
					request_permission();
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
				alarm,
			}
		}
	}
}

#[component]
fn AlarmHeading() -> Element {
	rsx! {
		div { class: "sleep-alarm-title",
			h3 { class: "settings-heading", "Sleep Alarms" }
			details { class: "settings-info",
				summary { aria_label: "About Sleep Alarms", title: "About Sleep Alarms", "ⓘ" }
				p {
					"Alarms ring only on this phone and follow your sleep schedule or current sleep target. "
					"Stopping a morning alarm records your wake-up time and cancels later alarms that night. "
					"Volume is relative to your phone’s alarm volume. Allow Do Not Disturb access and keep Alarms allowed in every mode you use. Test with that mode on."
				}
			}
		}
	}
}

#[component]
fn AlarmRow(alarm: Alarm, on_edit: EventHandler<()>) -> Element {
	let when = match alarm.offset_minutes {
		0 => "On wake up".to_owned(),
		minutes => format!(
			"{} minute{} {} wake up",
			minutes.unsigned_abs(),
			if minutes.unsigned_abs() == 1 { "" } else { "s" },
			if minutes < 0 { "before" } else { "after" }
		),
	};
	let summary = format!("{when}, play {}", alarm.sound.label());
	rsx! {
		div { class: "sleep-alarm-row", "data-enabled": "{alarm.enabled}",
			span { class: "sleep-alarm-summary", title: "{summary}", "{summary}" }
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
) -> Element {
	let mut info = use_signal(|| crate::reminders::device_info().unwrap_or_default());
	// Device sounds are only needed while editing. Permission requests belong
	// to adding or enabling an alarm, not to viewing the settings list.
	use_future(move || async move {
		crate::reminders::request_device_info();
		for _ in 0..8 {
			tokio::time::sleep(std::time::Duration::from_millis(400)).await;
			if let Some(found) = crate::reminders::device_info() {
				info.set(found);
			}
		}
	});
	let id = alarm.id;
	let direction = alarm.offset_minutes.signum();
	let mut choices = Sound::builtin_choices();
	choices.extend(info().alarm_sounds.into_iter().map(|sound| Sound::Device {
		name: sound.name,
		uri: sound.uri,
	}));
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
					div { class: "alarm-field",
						span { "Relative to wake up" }
						div { class: "sleep-alarm-timing",
							select { class: "client-input", aria_label: "Relative to wake up", value: "{direction}",
								onchange: move |event: FormEvent| { if let Ok(direction) = event.value().parse::<i32>() {
									on_change.call(Box::new(move |alarm| alarm.offset_minutes = direction * alarm.offset_minutes.abs().max(1)));
								} },
								option { value: "-1", selected: direction == -1, "Minutes before" }
								option { value: "0", selected: direction == 0, "On wake up" }
								option { value: "1", selected: direction == 1, "Minutes after" }
							}
							if direction != 0 {
								input { class: "client-input", r#type: "number", min: "1", max: "1440", step: "1", aria_label: "Minutes from wake up", value: "{alarm.offset_minutes.abs()}",
									onchange: move |event: FormEvent| { if let Ok(minutes) = event.value().parse::<i32>() {
										on_change.call(Box::new(move |alarm| alarm.offset_minutes = direction * minutes.clamp(1, 1440)));
									} },
								}
							}
						}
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
					div { class: "state-actions",
						button { class: "btn", r#type: "button", disabled: !cfg!(target_os = "android"), onclick: move |_| test_alarm(id), "Test alarm" }
						button { class: "btn", r#type: "button", disabled: !cfg!(target_os = "android"), onclick: move |_| stop_alarms(), "Stop ringing" }
						button { class: "btn", r#type: "button", disabled: !cfg!(target_os = "android"), onclick: move |_| request_permission(), "Check alarm access" }
					}
					if cfg!(target_os = "android") { AlarmAccessWarnings {} }
				}
				div { class: "editor-footer",
					button { class: "btn danger", r#type: "button", onclick: move |_| on_delete.call(()), "Delete" }
					button { class: "btn primary", r#type: "button", onclick: move |_| on_close.call(()), "Done" }
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::{Duration, NaiveDate};
	use timeparagon_core::calendar::{self, Details, Event};

	#[test]
	fn alarm_access_requires_confirmed_dnd_policy_and_audible_volume() {
		let ready: crate::reminders::DeviceInfo = serde_json::from_value(serde_json::json!({
			"notifications_enabled": true,
			"exact_alarms_enabled": true,
			"alarm_channel_enabled": true,
			"alarm_dnd_access": true,
			"alarm_dnd_allowed": true,
			"alarm_volume_audible": true,
		}))
		.unwrap();
		assert!(alarm_access_ready(&ready));
		let render = |state| dioxus_ssr::render_element(rsx! { AlarmPermissionStatus { state } });
		assert!(render(ready.clone()).contains("Sleep alarm access is enabled"));
		for key in [
			"notifications_enabled",
			"exact_alarms_enabled",
			"alarm_channel_enabled",
			"alarm_dnd_access",
			"alarm_dnd_allowed",
			"alarm_volume_audible",
		] {
			for value in [serde_json::json!(false), serde_json::Value::Null] {
				let mut json = serde_json::json!({
					"notifications_enabled": true, "exact_alarms_enabled": true,
					"alarm_channel_enabled": true, "alarm_dnd_access": true,
					"alarm_dnd_allowed": true, "alarm_volume_audible": true,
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
		let mut muted = ready;
		muted.alarm_volume_audible = Some(false);
		assert!(render(muted).contains("alarm volume is zero"));
		// Device metadata from an older installation must not imply DND is safe.
		let old = serde_json::from_str(
			r#"{"notifications_enabled":true,"exact_alarms_enabled":true,"alarm_channel_enabled":true}"#,
		)
		.unwrap();
		assert!(!alarm_access_ready(&old));
	}

	#[test]
	fn settings_stays_compact_and_edits_update_the_summary_through_the_popup() {
		use dioxus::core::{AttributeValue, ElementId, Mutation, Mutations};
		use dioxus::html::{
			Code, Location, Modifiers, PlatformEventData, SerializedFormData,
			SerializedHtmlEventConverter, SerializedKeyboardData, SerializedMouseData,
			set_event_converter,
		};
		use std::{any::Any, rc::Rc};
		let runtime = tokio::runtime::Builder::new_current_thread()
			.enable_time()
			.build()
			.unwrap();
		let _runtime = runtime.enter();

		fn settings() -> Element {
			let config = use_signal(Config::default);
			rsx! { SleepAlarms { config } }
		}
		let mut page = VirtualDom::new(settings);
		page.rebuild_in_place();
		let html = dioxus_ssr::render(&page);
		assert!(html.contains("Add sleep alarm"));
		assert!(!html.contains("permission"));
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
		fn save_preview(name: &str, html: &str) {
			if let Ok(directory) = std::env::var("TIMEPARAGON_SLEEP_ALARM_PREVIEW") {
				std::fs::write(Path::new(&directory).join(name), format!(
					"<!doctype html><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>{}</style>{html}",
					crate::style::STYLESHEET.as_str()
				)).unwrap();
			}
		}
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut dom = VirtualDom::new(preview);
		let rows = dom.rebuild_to_vec();
		let html = dioxus_ssr::render(&dom);
		for summary in [
			"20 minutes before wake up, play Morning",
			"On wake up, play Device default",
			"10 minutes after wake up, play Device default",
		] {
			assert!(html.contains(summary), "{html}");
		}
		assert!(!html.contains("role=\"dialog\""));
		assert!(!html.contains("<input"));
		save_preview("list.html", &html);
		dispatch(
			&dom,
			"click",
			labelled(&rows, "Edit 20 minutes before wake up, play Morning"),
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
			"Stop ringing",
			"Delete",
			"Done",
		] {
			assert!(html.contains(control), "{control} missing from {html}");
		}
		save_preview("editor.html", &html);
		// Direction and volume changes must update the saved row immediately.
		dispatch(
			&dom,
			"change",
			listener(&editor, "change", 0),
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
		assert!(html.contains("20 minutes after wake up, play Morning"));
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
		assert!(html.contains("20 minutes after wake up, play Morning"));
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
		let path = directory.path().join("local/sleep.json");
		save_at(&path, &settings).unwrap();
		let read: Settings = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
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
		let config = Config::default();
		let running = plan(&settings, &config, vec![event.clone()]);
		assert_eq!(running["overrides"][0]["at"], at(9).timestamp_millis());
		assert_eq!(running["overrides"][0]["finished"], false);
		sleep::apply_timer(
			&mut event,
			sleep::Timer::Finish,
			at(7) + Duration::minutes(45),
		)
		.unwrap();
		assert_eq!(
			plan(&settings, &config, vec![event])["overrides"][0]["finished"],
			true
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
