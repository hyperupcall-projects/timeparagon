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

/// Shared by first-run setup and Settings. Keep polling while mounted so a
/// return from Android settings reflects both grants and denials immediately.
#[component]
pub fn Permissions() -> Element {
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
	let state = info();
	let ready = state.notifications_enabled == Some(true)
		&& state.exact_alarms_enabled == Some(true)
		&& state.alarm_channel_enabled != Some(false);
	rsx! {
		p { class: "hint", "Allow notifications and Alarms & reminders so sleep alarms can ring on time with the app closed and the phone asleep." }
		if ready { p { class: "setup-ok", role: "status", "Sleep alarm permissions are enabled." } }
		if state.notifications_enabled == Some(false) { p { class: "error-text", "Notifications are off. Allow them to see and stop ringing alarms." } }
		if state.exact_alarms_enabled == Some(false) { p { class: "error-text", "Alarms & reminders access is off. Sleep alarms will not be scheduled until it is allowed." } }
		if state.alarm_channel_enabled == Some(false) { p { class: "error-text", "The Sleep Alarms notification channel is off. Enable it in Android notification settings." } }
		button { class: "btn", r#type: "button", onclick: move |_| request_permission(),
			if ready { "Check alarm permissions" } else { "Allow sleep alarms" }
		}
	}
}

#[component]
pub fn SleepAlarms(config: Signal<Config>) -> Element {
	let initial = use_hook(load);
	let mut settings = use_signal(|| initial.clone().unwrap_or_default());
	let mut error = use_signal(|| initial.err());
	let mut sounds = use_signal(Vec::<Sound>::new);
	use_future(move || async move {
		loop {
			crate::reminders::request_device_info();
			tokio::time::sleep(std::time::Duration::from_secs(2)).await;
			let info = crate::reminders::device_info().unwrap_or_default();
			#[cfg(target_os = "android")]
			{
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
			let mut choices = Sound::builtin_choices();
			choices.extend(info.alarm_sounds.into_iter().map(|s| Sound::Device {
				name: s.name,
				uri: s.uri,
			}));
			for alarm in &settings.peek().alarms {
				if !choices.contains(&alarm.sound) {
					choices.push(alarm.sound.clone());
				}
			}
			if choices != *sounds.peek() {
				sounds.set(choices);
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
			}
			Err(message) => error.set(Some(message)),
		}
	};
	let rows = settings().alarms.into_iter().enumerate().map(|(index, alarm)| {
		let id = alarm.id;
		let direction = alarm.offset_minutes.signum();
		let mut choices = sounds();
		if choices.is_empty() { choices = Sound::builtin_choices(); }
		if !choices.contains(&alarm.sound) { choices.push(alarm.sound.clone()); }
		let selected = choices.iter().position(|s| *s == alarm.sound).unwrap_or(0);
		let options = choices.iter().enumerate().map(|(i, sound)| rsx! { option { value: "{i}", selected: i == selected, "{sound.label()}" } }).collect::<Vec<_>>();
		let update = move |settings: &mut Settings, change: Box<dyn FnOnce(&mut Alarm)>| { if let Some(alarm) = settings.alarms.iter_mut().find(|a| a.id == id) { change(alarm); } };
		rsx! {
			div { key: "{id}", class: "sleep-alarm-card",
				div { class: "sleep-alarm-heading",
					button { class: "source-row", role: "switch", aria_label: "Enable sleep alarm {index + 1}", aria_checked: alarm.enabled.to_string(),
						onclick: move |_| apply(Box::new(move |s| update(s, Box::new(|a| a.enabled = !a.enabled)))),
						span { class: "source-name", "Alarm {index + 1}" }
						span { class: "source-switch", span { class: "source-knob" } }
					}
					button { class: "btn danger", r#type: "button", aria_label: "Delete sleep alarm {index + 1}", onclick: move |_| apply(Box::new(move |s| s.alarms.retain(|a| a.id != id))), "Delete" }
				}
				label { r#for: "sleep-alarm-when-{id}", "Relative to wake-up" }
				div { class: "sleep-alarm-timing",
					select { id: "sleep-alarm-when-{id}", class: "client-input", value: "{direction}",
						onchange: move |event: FormEvent| { if let Ok(direction) = event.value().parse::<i32>() { apply(Box::new(move |s| update(s, Box::new(move |a| a.offset_minutes = direction * a.offset_minutes.abs().max(1))))); } },
						option { value: "-1", selected: direction == -1, "Minutes before" }
						option { value: "0", selected: direction == 0, "On wake-up" }
						option { value: "1", selected: direction == 1, "Minutes after" }
					}
					if direction != 0 {
						input { class: "client-input", r#type: "number", min: "1", max: "1440", step: "1", aria_label: "Minutes from wake-up for alarm {index + 1}", value: "{alarm.offset_minutes.abs()}",
							onchange: move |event: FormEvent| { if let Ok(minutes) = event.value().parse::<i32>() { apply(Box::new(move |s| update(s, Box::new(move |a| a.offset_minutes = direction * minutes.clamp(1, 1440))))); } },
						}
					}
				}
				label { r#for: "sleep-alarm-sound-{id}", "Alarm sound" }
				select { id: "sleep-alarm-sound-{id}", class: "client-input", value: "{selected}",
					onchange: move |event: FormEvent| { if let Some(sound) = event.value().parse::<usize>().ok().and_then(|i| choices.get(i).cloned()) { apply(Box::new(move |s| update(s, Box::new(move |a| a.sound = sound)))); } },
					{options.into_iter()}
				}
				button { class: "btn", r#type: "button", disabled: !cfg!(target_os = "android"), onclick: move |_| choose_file(id), "Choose audio file…" }
				label { r#for: "sleep-alarm-volume-{id}", "Volume · {alarm.volume}%" }
				input { id: "sleep-alarm-volume-{id}", r#type: "range", min: "0", max: "100", step: "1", value: "{alarm.volume}", aria_label: "Volume for sleep alarm {index + 1}",
					oninput: move |event: FormEvent| { if let Ok(volume) = event.value().parse::<u8>() { apply(Box::new(move |s| update(s, Box::new(move |a| a.volume = volume.min(100))))); } },
				}
				button { class: "btn", r#type: "button", disabled: !cfg!(target_os = "android"), onclick: move |_| test_alarm(id), "Test alarm" }
			}
		}
	});
	rsx! {
		h3 { class: "settings-heading", "Sleep Alarms" }
		p { class: "hint", "Sleep alarms are only active on this phone. These alarms and device sounds stay on this phone." }
		p { class: "hint", "Alarms follow your sleep schedule and each night's edits. While timing sleep, wake-up follows your sleep target. Finishing sleep cancels that night's remaining alarms." }
		p { class: "hint", "Each volume slider scales the phone's alarm volume. Silent mode, Do Not Disturb and Android alarm settings can affect playback." }
		Permissions {}
		if let Some(message) = error() { p { class: "error-text", role: "alert", "{message}" } }
		if settings().alarms.is_empty() { p { class: "hint", "No sleep alarms yet." } }
		{rows}
		if !settings().alarms.is_empty() {
			button { class: "btn", r#type: "button", disabled: !cfg!(target_os = "android"), onclick: move |_| stop_alarms(), "Stop ringing sleep alarms" }
		}
		button { class: "btn primary", r#type: "button", onclick: move |_| {
			request_permission();
			apply(Box::new(|s| {
				let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_micros() as u64;
				let id = now.max(s.alarms.iter().map(|a| a.id).max().unwrap_or(0).saturating_add(1));
				s.alarms.push(Alarm { id, ..Alarm::default() });
			}));
		}, "Add sleep alarm" }
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use chrono::{Duration, NaiveDate};
	use timeparagon_core::calendar::{self, Details, Event};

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
