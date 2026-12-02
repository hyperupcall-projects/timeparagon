//! Reminders on Android, and their settings.
//!
//! The app is not running when most reminders are due, so it cannot deliver
//! them itself. Instead it plans the next day and a half from the day cache
//! (`timeparagon_core::reminders`), writes the plan to `reminders.json`, and
//! `android/kotlin/dev/kofler/timeparagon/reminders` hands each entry to
//! `AlarmManager` and posts it on a notification channel that plays the
//! chosen sound. The widget's background sync re-plans while the app is
//! closed, and the plan is re-armed after a reboot.

// The plan is only written on Android; elsewhere just the settings show.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use dioxus::prelude::*;
// Dioxus's prelude re-exports an older JNI; use our direct dependency.
#[cfg(target_os = "android")]
use ::jni;
use serde::{Deserialize, Serialize};
use timeparagon_core::config::Config;
use timeparagon_core::reminders::{Alarm, Category, ReminderSettings, Sound};

#[cfg(any(target_os = "android", test))]
use chrono::{DateTime, Local};

/// What `ReminderScheduler.kt` reads.
#[derive(Debug, Serialize)]
struct Plan {
	enabled: bool,
	categories: Vec<CategoryPlan>,
	reminders: Vec<Item>,
}

#[derive(Debug, Serialize)]
struct CategoryPlan {
	id: String,
	label: &'static str,
	enabled: bool,
	color: String,
	sound: SoundPlan,
}

#[derive(Debug, Serialize)]
pub(crate) struct SoundPlan {
	/// Changes whenever the sound does; part of the channel id.
	key: String,
	/// `default`, `silent`, `tone` or `device`.
	kind: &'static str,
	/// The `res/raw` name of a tone.
	resource: String,
	/// A device sound's URI.
	uri: String,
}

#[derive(Debug, Serialize)]
struct Item {
	key: String,
	category: String,
	title: String,
	body: String,
	/// Milliseconds since the epoch.
	at: i64,
}

pub(crate) fn sound_plan(sound: &Sound) -> SoundPlan {
	let (kind, resource, uri) = match sound {
		Sound::Default => ("default", String::new(), String::new()),
		Sound::Silent => ("silent", String::new(), String::new()),
		Sound::Tone { tone } => ("tone", tone.android_resource(), String::new()),
		// Reminder settings are synced, so this can be a desktop's sound file,
		// which Android cannot play: like the desktop does with a phone's
		// ringtone, use the default sound instead.
		Sound::Device { uri, .. } if uri.contains("://") => ("device", String::new(), uri.clone()),
		Sound::Device { .. } => ("default", String::new(), String::new()),
	};
	SoundPlan {
		key: sound.key(),
		kind,
		resource,
		uri,
	}
}

fn hex(color: timeparagon_core::Color) -> String {
	let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
	format!(
		"#{:02x}{:02x}{:02x}",
		channel(color.r),
		channel(color.g),
		channel(color.b)
	)
}

#[cfg(any(target_os = "android", test))]
fn plan(config: &Config, due: Vec<timeparagon_core::reminders::Due>) -> Plan {
	let settings = &config.reminders;
	let mut categories: Vec<_> = Category::ALL
		.into_iter()
		.map(|category| CategoryPlan {
			id: category.id().into(),
			label: category.label(),
			// Planning already applies category switches; explicit per-event
			// reminders remain independent of those switches.
			enabled: settings.enabled,
			color: hex(category.color(&config.calendar)),
			sound: sound_plan(&settings.get(category).default_sound()),
		})
		.collect();
	let reminders = due
		.into_iter()
		.map(|due| {
			let base_sound = settings.get(due.category).default_sound();
			let category = if due.sound == base_sound {
				due.category.id().to_owned()
			} else {
				let id = format!("{}_{}", due.category.id(), due.sound.key());
				if !categories.iter().any(|category| category.id == id) {
					categories.push(CategoryPlan {
						id: id.clone(),
						label: due.category.label(),
						enabled: settings.enabled,
						color: hex(due.category.color(&config.calendar)),
						sound: sound_plan(&due.sound),
					});
				}
				id
			};
			Item {
				key: due.key,
				category,
				title: due.title,
				body: due.body,
				at: due.at.timestamp_millis(),
			}
		})
		.collect();
	Plan {
		enabled: true,
		categories,
		reminders,
	}
}

#[cfg(any(target_os = "android", test))]
fn append_alarms(
	plan: &mut Plan,
	library: timeparagon_core::alarms::Library,
	now: DateTime<Local>,
	format: timeparagon_core::calendar::time_format::TimeFormat,
) {
	for alarm in library.alarms {
		if alarm.at < now - chrono::Duration::minutes(5) {
			continue;
		}
		let profile = alarm.firing_profile(format);
		let category = format!("alarm-{}", alarm.id);
		let sound = if !profile.sound.enabled {
			Sound::Silent
		} else {
			match profile.sound.choice {
				timeparagon_core::alarms::SoundChoice::Builtin(tone) => Sound::Tone { tone },
				timeparagon_core::alarms::SoundChoice::Custom { .. } => Sound::Default,
			}
		};
		plan.categories.push(CategoryPlan {
			id: category.clone(),
			label: "Alarm",
			enabled: profile.notification.enabled || profile.sound.enabled,
			color: "#A855F7".into(),
			sound: sound_plan(&sound),
		});
		plan.reminders.push(Item {
			key: format!("alarm:{}:{}", alarm.id, alarm.at.timestamp_millis()),
			category,
			title: profile.notification.summary,
			body: profile.notification.body,
			at: alarm.at.timestamp_millis(),
		});
	}
}

/// Everything due from `now` to the end of the planning horizon.
#[cfg(target_os = "android")]
fn due(config: &Config, now: DateTime<Local>) -> Vec<timeparagon_core::reminders::Due> {
	let Some(database) = timeparagon_core::task_db::path() else {
		return Vec::new();
	};
	// A little behind now, so a reminder due this minute is still armed;
	// the scheduler drops the ones it has already posted.
	let from = now - chrono::Duration::minutes(timeparagon_core::reminders::LATE_GRACE_MINUTES);
	let until = now + chrono::Duration::hours(timeparagon_core::reminders::HORIZON_HOURS);
	timeparagon_core::reminders::plan_from_cache(
		&database,
		&config.reminders,
		&config.calendar,
		&config.travel,
		config.appearance.time_format,
		from,
		until,
	)
}

#[cfg(target_os = "android")]
fn files_dir() -> Option<std::path::PathBuf> {
	// `prepare_android_storage` points HOME at `Context.getFilesDir()`.
	Some(std::path::PathBuf::from(std::env::var_os("HOME")?))
}

/// Plans from the day cache and hands the plan to the scheduler. Blocking:
/// it reads the database, so call it off the UI thread.
#[cfg(target_os = "android")]
pub fn publish(config: &Config) {
	crate::sleep_alarms::publish(config);
	use std::sync::atomic::{AtomicBool, Ordering};
	use timeparagon_core::fsutil::{Kind, write_atomic};

	// The first publish in a process always re-arms, in case the alarms were
	// lost (an update, a force stop) while the plan on disk stayed the same.
	static ARMED: AtomicBool = AtomicBool::new(false);
	// Settings changes and database sync can publish concurrently. Read and
	// publish in order so an older plan cannot replace a newer alarm edit.
	static PUBLISH: std::sync::Mutex<()> = std::sync::Mutex::new(());
	let _publishing = PUBLISH.lock().unwrap_or_else(|error| error.into_inner());

	let Some(path) = files_dir().map(|dir| dir.join("reminders.json")) else {
		return;
	};
	let mut plan = plan(config, due(config, timeparagon_core::clock::now()));
	let Some(database) = timeparagon_core::task_db::path() else {
		return;
	};
	let Ok(library) = timeparagon_core::alarms::read(&database) else {
		return;
	};
	append_alarms(
		&mut plan,
		library,
		timeparagon_core::clock::now(),
		config.appearance.time_format,
	);
	let Ok(json) = serde_json::to_vec(&plan) else {
		return;
	};
	let unchanged = std::fs::read(&path).is_ok_and(|current| current == json);
	if unchanged && ARMED.load(Ordering::Relaxed) {
		return;
	}
	if !unchanged && write_atomic(&path, &json, Kind::Private).is_err() {
		// Nothing to arm from; the next publish tries again.
		return;
	}
	ARMED.store(true, Ordering::Relaxed);
	broadcast(ACTION_SYNC, None);
}

#[cfg(target_os = "android")]
const ACTION_SYNC: &str = "dev.kofler.timeparagon.reminders.SYNC";
#[cfg(target_os = "android")]
const ACTION_TEST: &str = "dev.kofler.timeparagon.reminders.TEST";
#[cfg(target_os = "android")]
const ACTION_DEVICE_INFO: &str = "dev.kofler.timeparagon.reminders.DEVICE_INFO";
#[cfg(target_os = "android")]
const PERMISSION_ACTIVITY: &str = "dev.kofler.timeparagon.reminders.PermissionActivity";

/// Sends an intent to the app's own reminder receiver, or starts one of its
/// activities. Only framework classes are looked up, because this runs on
/// threads whose class loader cannot see the app's.
#[cfg(target_os = "android")]
pub(crate) fn send(action: Option<&str>, extras: &[(&str, &str)], activity_class: Option<&str>) {
	use jni::{JValue, jni_sig, jni_str, objects::JObject};

	let context = ndk_context::android_context();
	let vm = unsafe { jni::JavaVM::from_raw(context.vm().cast()) };
	// Attachment bounds local references and clears Java exceptions on return.
	let _ = vm.attach_current_thread(|env| -> jni::errors::Result<()> {
		// Borrow the runtime-owned context; do not delete its global reference.
		let raw_activity = context.context().cast();
		let activity = unsafe { env.as_cast_raw::<JObject>(&raw_activity) }?;
		let intent = env.new_object(jni_str!("android/content/Intent"), jni_sig!("()V"), &[])?;
		let package = env
			.call_method(
				&activity,
				jni_str!("getPackageName"),
				jni_sig!("()Ljava/lang/String;"),
				&[],
			)?
			.l()?;
		if let Some(action) = action {
			let action = env.new_string(action)?;
			env.call_method(
				&intent,
				jni_str!("setAction"),
				jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"),
				&[JValue::Object(&action)],
			)?;
		}
		for (name, value) in extras {
			let name = env.new_string(name)?;
			let value = env.new_string(value)?;
			env.call_method(
				&intent,
				jni_str!("putExtra"),
				jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
				&[JValue::Object(&name), JValue::Object(&value)],
			)?;
		}
		match activity_class {
			Some(class) => {
				let class = env.new_string(class)?;
				env.call_method(
					&intent,
					jni_str!("setClassName"),
					jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
					&[JValue::Object(&package), JValue::Object(&class)],
				)?;
				env.call_method(
					&activity,
					jni_str!("startActivity"),
					jni_sig!("(Landroid/content/Intent;)V"),
					&[JValue::Object(&intent)],
				)?;
			}
			None => {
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
			}
		}
		Ok(())
	});
}

#[cfg(target_os = "android")]
fn broadcast(action: &str, category: Option<&str>) {
	let extras: Vec<_> = category
		.map(|category| ("category", category))
		.into_iter()
		.collect();
	send(Some(action), &extras, None);
}

/// Sends an intent with string extras to the app's own reminder receiver,
/// which also owns the sleep timer's notification.
#[cfg(target_os = "android")]
pub(crate) fn broadcast_extras(action: &str, extras: &[(&str, &str)]) {
	send(Some(action), extras, None);
}

/// Tests the draft sound without saving the alarm or waiting for a re-plan.
fn test(category: Category, sound: &Sound) {
	#[cfg(target_os = "android")]
	if let Ok(json) = serde_json::to_string(&sound_plan(sound)) {
		broadcast_extras(
			ACTION_TEST,
			&[("category", category.id()), ("sound", &json)],
		);
	}
	#[cfg(not(target_os = "android"))]
	let _ = (category, sound);
}

/// Asks for the device's notification sounds and permission state, which
/// arrive in `reminder-device.json`.
pub(crate) fn request_device_info() {
	#[cfg(target_os = "android")]
	broadcast(ACTION_DEVICE_INFO, None);
}

/// Shows Android's "allow notifications" prompt where the system has one.
pub fn request_permission() {
	#[cfg(target_os = "android")]
	send(None, &[], Some(PERMISSION_ACTIVITY));
}

/// What the device told us about itself.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(crate) struct DeviceInfo {
	pub notifications_enabled: Option<bool>,
	pub exact_alarms_enabled: Option<bool>,
	pub alarm_channel_enabled: Option<bool>,
	pub alarm_full_screen_allowed: Option<bool>,
	pub alarm_dnd_access: Option<bool>,
	pub alarm_dnd_allowed: Option<bool>,
	pub sleep_automations_supported: Option<bool>,
	pub alarm_sounds: Vec<DeviceSound>,
	sounds: Vec<DeviceSound>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct DeviceSound {
	pub name: String,
	pub uri: String,
}

pub(crate) fn device_info() -> Option<DeviceInfo> {
	#[cfg(target_os = "android")]
	{
		let path = files_dir()?.join("reminder-device.json");
		serde_json::from_slice(&std::fs::read(path).ok()?).ok()
	}
	#[cfg(not(target_os = "android"))]
	None
}

/// Whether Android has said notifications are switched off for the app.
pub fn notifications_blocked() -> bool {
	device_info().is_some_and(|info| info.notifications_enabled == Some(false))
}

/// Saves the reminder settings and returns the config as it now reads.
fn save(settings: &ReminderSettings) -> Result<Config, String> {
	timeparagon_core::config::save_reminders(settings)
		.map_err(|error| format!("Could not save the reminder settings: {error}"))?;
	Ok(Config::load())
}

/// Re-plans in the background after a settings change.
pub fn republish(config: &Config) {
	#[cfg(target_os = "android")]
	{
		let config = config.clone();
		std::thread::spawn(move || publish(&config));
	}
	#[cfg(not(target_os = "android"))]
	let _ = config;
}

fn sound_choices(info: &DeviceInfo, settings: &ReminderSettings) -> Vec<Sound> {
	let mut sounds = Sound::builtin_choices();
	sounds.extend(info.sounds.iter().map(|sound| Sound::Device {
		name: sound.name.clone(),
		uri: sound.uri.clone(),
	}));
	for category in Category::ALL {
		for alarm in &settings.get(category).alarms {
			if !sounds.contains(&alarm.sound) {
				sounds.push(alarm.sound.clone());
			}
		}
	}
	sounds
}

/// The Reminders part of the settings sheet.
#[component]
pub fn ReminderSection(config: Signal<Config>) -> Element {
	let mut error = use_signal(|| None::<String>);
	let mut info = use_signal(|| device_info().unwrap_or_default());
	let mut editing = use_signal(|| None::<(Category, Option<usize>, Alarm)>);
	use_future(move || async move {
		request_device_info();
		for _ in 0..8 {
			tokio::time::sleep(std::time::Duration::from_millis(400)).await;
			if let Some(found) = device_info()
				&& found != *info.peek()
			{
				info.set(found);
			}
		}
	});
	let apply = use_callback(move |change: Box<dyn FnOnce(&mut ReminderSettings)>| {
		let mut settings = config.peek().reminders.clone();
		change(&mut settings);
		match save(&settings) {
			Ok(saved) => {
				republish(&saved);
				config.set(saved);
				error.set(None);
				true
			}
			Err(message) => {
				error.set(Some(message));
				false
			}
		}
	});
	let settings = config.read().reminders.clone();
	let calendar = config.read().calendar.clone();
	let enabled = settings.enabled;
	let calendar_reminders = settings.use_calendar_reminders;
	let blocked = enabled && info().notifications_enabled == Some(false);
	let categories = Category::ALL.into_iter().map(|category| {
		let current = settings.get(category);
		let on = current.enabled;
		let swatch = format!("background:{};", crate::css_color(category.color(&calendar)));
		let alarms = current.alarms.iter().enumerate().map(|(index, alarm)| {
			let alarm = alarm.clone();
			let on = alarm.enabled;
			let timing = alarm.timing_label();
			let sound = alarm.sound.label();
			rsx! {
				div { key: "{index}", class: "reminder-alarm-row",
					span { class: "reminder-alarm-summary", "At " em { "{timing}" } ", play " em { "{sound}" } }
					button { class: "btn", r#type: "button", aria_label: "Edit {category.label()} alarm {index + 1}",
						onclick: move |_| { error.set(None); editing.set(Some((category, Some(index), alarm.clone()))); }, "Edit"
					}
					button { class: "source-row reminder-alarm-switch", r#type: "button", role: "switch",
						aria_label: "Enable {category.label()} alarm {index + 1}", aria_checked: "{on}",
						onclick: move |_| { apply.call(Box::new(move |settings| {
							if let Some(alarm) = settings.get_mut(category).alarms.get_mut(index) { alarm.enabled = !on; }
						})); },
						span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
					}
				}
			}
		}).collect::<Vec<_>>();
		rsx! {
			div { key: "{category.id()}", class: "reminder-category",
				button { class: "source-row", r#type: "button", role: "switch", aria_checked: "{on}",
					onclick: move |_| { apply.call(Box::new(move |settings| settings.get_mut(category).enabled = !on)); },
					span { class: "source-swatch", style: "{swatch}" }
					span { class: "source-name", "{category.label()}" }
					span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
				}
				div { class: "reminder-details",
					{alarms.into_iter()}
					button { class: "btn reminder-add", r#type: "button", aria_label: "Add {category.label()} alarm",
						onclick: move |_| { error.set(None); editing.set(Some((category, None, Alarm::default()))); }, "Add alarm"
					}
				}
			}
		}
	}).collect::<Vec<_>>();
	let editor = editing().map(|(category, index, alarm)| {
		rsx! {
			ReminderAlarmEditor {
				key: "{category.id()}-{index:?}", category, alarm, existing: index.is_some(),
				choices: sound_choices(&info(), &settings), error: error(),
				on_close: move |_| editing.set(None),
				on_save: move |alarm| {
					if apply.call(Box::new(move |settings| {
						let alarms = &mut settings.get_mut(category).alarms;
						if let Some(index) = index {
							if let Some(current) = alarms.get_mut(index) { *current = alarm; }
						} else { alarms.push(alarm); }
					})) { editing.set(None); }
				},
				on_delete: move |_| {
					if apply.call(Box::new(move |settings| {
						let alarms = &mut settings.get_mut(category).alarms;
						if let Some(index) = index.filter(|index| *index < alarms.len()) { alarms.remove(index); }
					})) { editing.set(None); }
				},
			}
		}
	});
	rsx! {
		h3 { class: "settings-heading", "Reminders" }
		div { class: "editor-reminder-default",
			button { class: "source-row", r#type: "button", role: "switch", aria_checked: "{enabled}",
				onclick: move |_| {
					if !enabled { request_permission(); }
					apply.call(Box::new(move |settings| settings.enabled = !enabled));
				},
				span { class: "source-name", "Remind me of what is coming up" }
				span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
			}
			details { class: "editor-reminder-info",
				summary { aria_label: "About reminders", title: "About reminders", "ⓘ" }
				p { "T-0 is the start, bedtime, or departure time. T-10 is 10 minutes before; T+10 is 10 minutes after. Android notification sounds can also be adjusted in system settings." }
			}
		}
		div { class: "editor-reminder-default",
			button { class: "source-row", r#type: "button", role: "switch", aria_checked: "{calendar_reminders}",
				onclick: move |_| { apply.call(Box::new(move |settings| settings.use_calendar_reminders = !calendar_reminders)); },
				span { class: "source-name", "Use Google Calendar reminders for each event" }
				span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
			}
			details { class: "editor-reminder-info",
				summary { aria_label: "About Google Calendar reminders", title: "About Google Calendar reminders", "ⓘ" }
				p { "Events follow their Google Calendar reminder times when available; otherwise they use the Events alarms below. Calendar and per-event reminders use the first enabled alarm’s sound. Google Calendar’s own app may also notify you." }
			}
		}
		if let Some(message) = error() { p { class: "error-text", role: "alert", "{message}" } }
		if blocked {
			div { class: "reminder-blocked",
				p { class: "hint", "Notifications are turned off for TimeParagon." }
				button { class: "btn", r#type: "button", onclick: move |_| request_permission(), "Allow notifications" }
			}
		}
		if enabled { {categories.into_iter()} }
		{editor}
	}
}

#[component]
fn ReminderAlarmEditor(
	category: Category,
	alarm: Alarm,
	existing: bool,
	choices: Vec<Sound>,
	error: Option<String>,
	on_save: Callback<Alarm>,
	on_delete: Callback<()>,
	on_close: Callback<()>,
) -> Element {
	let mut draft = use_signal(|| alarm.clone());
	let mut direction = use_signal(|| if alarm.minutes_before < 0 { -1 } else { 1 });
	let mut minutes = use_signal(|| alarm.minutes_before.unsigned_abs().to_string());
	let valid_minutes = minutes()
		.parse::<i32>()
		.ok()
		.filter(|value| (0..=60).contains(value));
	let current = draft();
	let selected = choices.iter().position(|sound| sound == &current.sound);
	let options = choices
		.iter()
		.enumerate()
		.map(|(index, sound)| {
			rsx! {
				option { value: "{index}", selected: Some(index) == selected, "{sound.label()}" }
			}
		})
		.collect::<Vec<_>>();
	let reference = match category {
		Category::Sleep => "bedtime",
		Category::Travel => "departure",
		_ => "start",
	};
	rsx! {
		div { class: "modal-backdrop reminder-editor-backdrop", onclick: move |_| on_close.call(()),
			form { class: "modal reminder-editor", role: "dialog", aria_modal: "true", aria_labelledby: "reminder-alarm-title",
				onclick: move |event| event.stop_propagation(),
				onkeydown: move |event| { if event.key() == Key::Escape { event.prevent_default(); on_close.call(()); } },
				onsubmit: move |event| {
					event.prevent_default();
					if let Some(minutes) = valid_minutes {
						let mut alarm = draft(); alarm.minutes_before = minutes * direction(); on_save.call(alarm);
					}
				},
				div { class: "modal-head",
					h2 { id: "reminder-alarm-title", class: "modal-title", "{category.label()} alarm" }
					button { class: "modal-close", r#type: "button", aria_label: "Close reminder alarm",
						onmounted: move |mounted| async move { let _ = mounted.set_focus(true).await; },
						onclick: move |_| on_close.call(()), "×"
					}
				}
				div { class: "modal-body",
					if let Some(message) = error { p { class: "error-text", role: "alert", "{message}" } }
					button { class: "source-row", r#type: "button", role: "switch", aria_checked: "{current.enabled}",
						onclick: move |_| { let enabled = draft.peek().enabled; draft.write().enabled = !enabled; },
						span { class: "source-name", "Enabled" }
						span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
					}
					label { class: "alarm-field", span { "Timing" }
						select { class: "client-input", value: "{direction}",
							onchange: move |event: FormEvent| { if let Ok(value) = event.value().parse::<i32>() { direction.set(value); } },
							option { value: "1", selected: direction() == 1, "Before" }
							option { value: "-1", selected: direction() == -1, "After" }
						}
					}
					label { class: "alarm-field", span { "Minutes (0–60)" }
						input { class: "client-input", r#type: "number", inputmode: "numeric", min: "0", max: "60", step: "1", required: true,
							value: "{minutes}", oninput: move |event| minutes.set(event.value())
						}
					}
					p { class: "hint", "Relative to {reference}. 0 means at the time." }
					if valid_minutes.is_none() { p { class: "error-text", "Enter 0 to 60 minutes." } }
					label { class: "alarm-field", span { "Sound" }
						select { class: "client-input", value: "{selected.unwrap_or(0)}",
							onchange: move |event: FormEvent| {
								if let Some(sound) = event.value().parse::<usize>().ok().and_then(|index| choices.get(index).cloned()) { draft.write().sound = sound; }
							}, {options.into_iter()}
						}
					}
					button { class: "btn", r#type: "button", disabled: !cfg!(target_os = "android"),
						onclick: move |_| test(category, &draft.peek().sound), "Test"
					}
				}
				div { class: "modal-foot reminder-editor-actions",
					if existing { button { class: "btn danger", r#type: "button", onclick: move |_| on_delete.call(()), "Delete" } }
					button { class: "btn", r#type: "button", onclick: move |_| on_close.call(()), "Cancel" }
					button { class: "btn primary", r#type: "submit", disabled: valid_minutes.is_none(), "Save" }
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use timeparagon_core::reminders::Due;

	#[test]
	fn a_desktop_sound_file_synced_to_the_phone_plays_the_default_sound() {
		let phone = sound_plan(&Sound::Device {
			name: "Chime".into(),
			uri: "content://media/internal/audio/media/12".into(),
		});
		assert_eq!(
			(phone.kind, phone.uri.as_str()),
			("device", "content://media/internal/audio/media/12")
		);
		let desktop = sound_plan(&Sound::Device {
			name: "Ocean · Bell".into(),
			uri: "/usr/share/sounds/ocean/stereo/bell.oga".into(),
		});
		assert_eq!((desktop.kind, desktop.uri.as_str()), ("default", ""));
	}
	use timeparagon_core::sounds::Tone;

	#[test]
	fn alarms_are_planned_independently_of_reminders_and_keep_their_sound() {
		use timeparagon_core::alarms::{Alarm, AlarmProfile, Library, SoundChoice};
		let config = Config::default();
		let now = timeparagon_core::clock::now();
		let mut profile = AlarmProfile::default();
		profile.sound.choice = SoundChoice::Builtin(Tone::Bell);
		let alarm = Alarm {
			id: 42,
			at: now + chrono::Duration::days(3),
			label: "Tea".into(),
			profile,
		};
		let mut plan = plan(&config, vec![]);
		append_alarms(
			&mut plan,
			Library {
				alarms: vec![alarm.clone()],
			},
			now,
			config.appearance.time_format,
		);
		assert!(plan.enabled);
		assert!(
			plan.categories
				.iter()
				.filter(|c| c.id != "alarm-42")
				.all(|c| !c.enabled)
		);
		let category = plan.categories.last().unwrap();
		assert!(category.enabled);
		assert_eq!(category.sound.resource, "timeparagon_tone_bell");
		assert_eq!(plan.reminders[0].title, "Tea");
		assert_eq!(plan.reminders[0].at, alarm.at.timestamp_millis());
		let mut expired = alarm;
		expired.at = now - chrono::Duration::minutes(6);
		let count = plan.reminders.len();
		append_alarms(
			&mut plan,
			Library {
				alarms: vec![expired],
			},
			now,
			config.appearance.time_format,
		);
		assert_eq!(plan.reminders.len(), count);
	}

	#[test]
	fn each_alarm_uses_its_own_android_sound_channel() {
		let mut config = Config::default();
		config.reminders.enabled = true;
		let at: DateTime<Local> = DateTime::from_timestamp(1_800_000_000, 0).unwrap().into();
		let due = [Tone::Knock, Tone::Bell]
			.into_iter()
			.map(|tone| Due {
				key: format!("events:x:1:{}", tone.name()),
				category: Category::Events,
				event_id: "x".into(),
				title: "Standup".into(),
				body: "Now".into(),
				at,
				sound: Sound::Tone { tone },
			})
			.collect();
		let plan = plan(&config, due);
		assert_eq!(plan.reminders.len(), 2);
		assert_ne!(plan.reminders[0].category, plan.reminders[1].category);
		for (item, tone) in plan.reminders.iter().zip([Tone::Knock, Tone::Bell]) {
			let channel = plan
				.categories
				.iter()
				.find(|category| category.id == item.category)
				.unwrap();
			assert!(channel.enabled);
			assert_eq!(channel.sound.resource, tone.android_resource());
		}
	}

	fn section_preview(config: Config) -> Element {
		let config = use_signal(|| config);
		rsx! { main { class: "settings-page", section { class: "settings-section", ReminderSection { config } } } }
	}

	#[test]
	fn settings_list_each_alarm_and_keep_help_behind_info_icons() {
		let mut config = Config::default();
		config.reminders.enabled = true;
		config.reminders.events.alarms = vec![
			Alarm {
				sound: Sound::Tone { tone: Tone::Knock },
				..Alarm::default()
			},
			Alarm {
				minutes_before: -5,
				sound: Sound::Tone { tone: Tone::Bell },
				enabled: false,
			},
		];
		let mut dom = VirtualDom::new_with_props(section_preview, config);
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		assert!(
			html.find("Remind me of what is coming up").unwrap()
				< html
					.find("Use Google Calendar reminders for each event")
					.unwrap()
		);
		assert!(html.contains("<em>T-0</em>, play <em>Knock</em>"));
		assert!(html.contains("<em>T+5</em>, play <em>Bell</em>"));
		assert!(html.contains("Enable Events alarm 2"));
		assert!(html.contains("<details class=\"editor-reminder-info\""));
		assert!(!html.contains("Each kind gets its own Android"));
	}

	#[test]
	fn the_plan_carries_every_category_and_each_reminder() {
		let mut config = Config::default();
		config.reminders.enabled = true;
		config.reminders.tasks.alarms[0].sound = Sound::Tone {
			tone: Tone::Kalimba,
		};
		config.reminders.sleep.alarms[0].sound = Sound::Device {
			name: "Chirp".into(),
			uri: "content://media/internal/audio/media/7".into(),
		};
		let at: DateTime<Local> = DateTime::from_timestamp(1_800_000_000, 0).unwrap().into();
		let plan = plan(
			&config,
			vec![Due {
				sound: Sound::Default,
				key: "events:x:1:10".into(),
				category: Category::Events,
				event_id: "x".into(),
				title: "Standup".into(),
				body: "In 10 min".into(),
				at,
			}],
		);
		let json = serde_json::to_value(&plan).unwrap();

		assert_eq!(json["enabled"], true);
		assert_eq!(json["categories"].as_array().unwrap().len(), 6);
		assert_eq!(json["categories"][1]["sound"]["kind"], "tone");
		assert_eq!(
			json["categories"][1]["sound"]["resource"],
			"timeparagon_tone_kalimba"
		);
		assert_eq!(json["categories"][4]["sound"]["kind"], "device");
		assert_eq!(json["reminders"][0]["at"], 1_800_000_000_000_i64);
		assert_eq!(json["reminders"][0]["category"], "events");
	}
}
