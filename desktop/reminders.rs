//! Reminders on the desktop.
//!
//! What is due comes from `timeparagon_core::reminders`, planned from the same
//! day cache the phone uses. Delivery is the freedesktop way: a notification
//! through the session's notification daemon, with the sound either left to
//! the daemon's sound theme or played here through PipeWire.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Local};
use iced::Task;

use crate::app::{self, Message, State, SystemMessage};
use crate::{alarm, blocking, config};

pub use timeparagon_core::reminders::{Alarm, Category, Due, ReminderSettings, Sound};

/// How often the calendar is checked while reminders are on. A minute's
/// resolution is what a reminder needs; every 20 seconds keeps a reminder
/// within a third of that, and planning is a cheap read of the day cache.
pub const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(20);

/// The sound theme name a notification daemon plays for an ordinary
/// notification. See the freedesktop sound naming specification.
const DEFAULT_SOUND_NAME: &str = "message-new-instant";

/// Fallback names tried in the sound theme, in order, when looking for the
/// default sound to play ourselves.
const DEFAULT_SOUND_NAMES: [&str; 4] =
	[DEFAULT_SOUND_NAME, "message", "dialog-information", "bell"];

/// The reminder state the app keeps between polls.
#[derive(Debug, Default)]
pub struct Reminders {
	pub editor: Option<Editor>,
	/// Keys of the reminders already delivered, so overlapping polls never
	/// deliver one twice.
	delivered: HashSet<String>,
	/// Where the last poll's window ended.
	checked_until: Option<DateTime<Local>>,
	/// Whether a poll is running on a worker thread.
	polling: bool,
	/// Set in the one long-running instance, the side panel. The task
	/// popover is its own short-lived process and must not remind too.
	pub active: bool,
}

#[derive(Debug, Clone)]
pub struct Editor {
	pub category: Category,
	pub index: Option<usize>,
	pub alarm: Alarm,
	pub direction: i32,
	pub minutes: String,
}

impl Editor {
	pub fn valid_minutes(&self) -> Option<i32> {
		self.minutes
			.parse::<i32>()
			.ok()
			.filter(|minutes| (0..=60).contains(minutes))
	}
}

#[derive(Debug, Clone)]
pub enum Action {
	Poll,
	Planned {
		until: DateTime<Local>,
		due: Vec<Due>,
	},
	Toggled(bool),
	CalendarRemindersToggled(bool),
	CategoryToggled(Category, bool),
	Add(Category),
	Edit(Category, usize),
	AlarmToggled(Category, usize, bool),
	Enabled(bool),
	Direction(i32),
	Minutes(String),
	Sound(Sound),
	Save,
	Close,
	Delete,
	Test,
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	match action {
		Action::Poll => poll(state),
		Action::Planned { until, due } => {
			state.reminders.polling = false;
			state.reminders.checked_until = Some(until);
			let fresh: Vec<Due> = due
				.into_iter()
				.filter(|due| state.reminders.delivered.insert(due.key.clone()))
				.collect();
			if state.reminders.delivered.len() > 512 {
				// Polls cover back-to-back windows, so a key only needs to
				// outlive the poll after the one that delivered it.
				state.reminders.delivered = fresh.iter().map(|due| due.key.clone()).collect();
			}
			Task::batch(fresh.into_iter().map(|due| deliver(state, due)))
		}
		Action::Toggled(enabled) => {
			state.config.reminders.enabled = enabled;
			// Start from now: turning reminders on must not replay the past.
			state.reminders.checked_until = None;
			app::queue_save(state)
		}
		Action::CalendarRemindersToggled(enabled) => {
			state.config.reminders.use_calendar_reminders = enabled;
			app::queue_save(state)
		}
		Action::CategoryToggled(category, enabled) => {
			state.config.reminders.get_mut(category).enabled = enabled;
			app::queue_save(state)
		}
		Action::Add(category) => {
			state.reminders.editor = Some(Editor {
				category,
				index: None,
				alarm: Alarm::default(),
				direction: 1,
				minutes: "0".into(),
			});
			Task::none()
		}
		Action::Edit(category, index) => {
			if let Some(alarm) = state.config.reminders.get(category).alarms.get(index) {
				state.reminders.editor = Some(Editor {
					category,
					index: Some(index),
					alarm: alarm.clone(),
					direction: if alarm.minutes_before < 0 { -1 } else { 1 },
					minutes: alarm.minutes_before.unsigned_abs().to_string(),
				});
			}
			Task::none()
		}
		Action::AlarmToggled(category, index, enabled) => {
			if let Some(alarm) = state
				.config
				.reminders
				.get_mut(category)
				.alarms
				.get_mut(index)
			{
				alarm.enabled = enabled;
			}
			app::queue_save(state)
		}
		Action::Enabled(enabled) => {
			if let Some(editor) = &mut state.reminders.editor {
				editor.alarm.enabled = enabled;
			}
			Task::none()
		}
		Action::Direction(direction) => {
			if let Some(editor) = &mut state.reminders.editor {
				editor.direction = direction;
			}
			Task::none()
		}
		Action::Minutes(minutes) => {
			if let Some(editor) = &mut state.reminders.editor {
				editor.minutes = minutes;
			}
			Task::none()
		}
		Action::Sound(sound) => {
			if let Some(editor) = &mut state.reminders.editor {
				editor.alarm.sound = sound;
			}
			Task::none()
		}
		Action::Save => {
			let Some(mut editor) = state.reminders.editor.clone() else {
				return Task::none();
			};
			let Some(minutes) = editor.valid_minutes() else {
				return Task::none();
			};
			editor.alarm.minutes_before = minutes * editor.direction;
			let alarms = &mut state.config.reminders.get_mut(editor.category).alarms;
			if let Some(index) = editor.index {
				if let Some(alarm) = alarms.get_mut(index) {
					*alarm = editor.alarm;
				}
			} else {
				alarms.push(editor.alarm);
			}
			state.reminders.editor = None;
			app::queue_save(state)
		}
		Action::Delete => {
			if let Some(editor) = state.reminders.editor.take() {
				let alarms = &mut state.config.reminders.get_mut(editor.category).alarms;
				if let Some(index) = editor.index.filter(|index| *index < alarms.len()) {
					alarms.remove(index);
				}
			}
			app::queue_save(state)
		}
		Action::Close => {
			state.reminders.editor = None;
			Task::none()
		}
		Action::Test => {
			let Some(editor) = &state.reminders.editor else {
				return Task::none();
			};
			let title = format!("{} reminder", editor.category.label());
			let sound = editor.alarm.sound.clone();
			deliver_with(
				state,
				title,
				"This is how TimeParagon reminds you.".to_owned(),
				&sound,
			)
		}
	}
}

/// Whether the poll subscription should run.
pub fn needs_poll(state: &State) -> bool {
	state.reminders.active && state.config.reminders.any_enabled()
}

fn poll(state: &mut State) -> Task<Message> {
	if state.reminders.polling || !needs_poll(state) {
		return Task::none();
	}
	let Some(database) = timeparagon_core::task_db::path() else {
		return Task::none();
	};

	let now = crate::clock::now();
	let earliest = now - Duration::minutes(timeparagon_core::reminders::LATE_GRACE_MINUTES);
	// The first poll starts at now, so a restart does not replay reminders
	// that went off before it.
	let from = state
		.reminders
		.checked_until
		.map_or(now, |checked| checked.max(earliest))
		.min(now);

	state.reminders.polling = true;
	let settings = state.config.reminders.clone();
	let calendar = state.config.calendar.clone();
	let travel = &state.config.travel;
	let places = timeparagon_core::places::PlaceSettings {
		api_key: String::new(),
		home: travel.home,
		places: travel.places.clone(),
		event_places: travel.event_places.clone(),
		default_mode: travel.default_mode,
		map_app: travel.map_app,
		modes: travel.modes.clone(),
		show: travel.show,
		routes: travel.routes.clone(),
	};
	let time_format = state.config.appearance.time_format;

	blocking::run(move || {
		Some(timeparagon_core::reminders::plan_from_cache(
			&database,
			&settings,
			&calendar,
			&places,
			time_format,
			from,
			now,
		))
	})
	.map(move |due| {
		Message::Reminders(Action::Planned {
			until: now,
			due: due.unwrap_or_default(),
		})
	})
}

fn deliver(state: &mut State, due: Due) -> Task<Message> {
	deliver_with(state, due.title, due.body, &due.sound)
}

fn deliver_with(state: &mut State, title: String, body: String, sound: &Sound) -> Task<Message> {
	let (played, hint) = resolve(sound);
	let notification = crate::notify::Reminder {
		summary: title,
		body,
		sound_name: hint,
		silent: played.is_some() || matches!(sound, Sound::Silent),
	};

	let mut tasks = vec![
		blocking::run(move || crate::notify::show_reminder(&notification))
			.map(|result| Message::System(SystemMessage::NotificationPosted(result))),
	];
	if let Some(choice) = played {
		tasks.push(play(state, choice));
	}
	Task::batch(tasks)
}

fn play(state: &mut State, choice: config::SoundChoice) -> Task<Message> {
	// The alarm's volume is the app's one volume setting.
	let gain = state.config.alarm.sound.gain();
	let actions = alarm::Actions {
		sound: Some(alarm::Sound {
			choice,
			gain,
			repeats: 1,
			fade_in: std::time::Duration::ZERO,
		}),
		..alarm::Actions::none()
	};
	app::perform(state, actions)
}

/// What to play here, if anything, and otherwise which sound to ask the
/// notification daemon for.
fn resolve(sound: &Sound) -> (Option<config::SoundChoice>, Option<&'static str>) {
	match sound {
		Sound::Silent => (None, None),
		Sound::Tone { tone } => (Some(config::SoundChoice::Builtin(*tone)), None),
		Sound::Device { uri, .. } if Path::new(uri).is_file() => (
			Some(config::SoundChoice::Custom {
				file: PathBuf::from(uri),
			}),
			None,
		),
		// A sound that went away with its theme plays the default instead.
		Sound::Device { .. } | Sound::Default => match default_sound_file() {
			Some(file) => (Some(config::SoundChoice::Custom { file }), None),
			// No theme installed: leave it to the daemon, which may have one.
			None => (None, Some(DEFAULT_SOUND_NAME)),
		},
	}
}

/// Where sound themes are installed, most specific first.
fn sound_dirs() -> Vec<PathBuf> {
	let mut dirs = Vec::new();
	if let Some(home) = std::env::var_os("XDG_DATA_HOME")
		.map(PathBuf::from)
		.or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
	{
		dirs.push(home.join("sounds"));
	}
	let data_dirs = std::env::var("XDG_DATA_DIRS")
		.ok()
		.filter(|dirs| !dirs.is_empty())
		.unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
	dirs.extend(
		data_dirs
			.split(':')
			.filter(|dir| !dir.is_empty())
			.map(|dir| Path::new(dir).join("sounds")),
	);
	dirs
}

/// The sound theme the desktop is set to, as far as can be told without a
/// settings daemon: KDE writes it to `kdeglobals`.
fn current_theme() -> Option<String> {
	let config = std::env::var_os("XDG_CONFIG_HOME")
		.map(PathBuf::from)
		.or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
	let text = std::fs::read_to_string(config.join("kdeglobals")).ok()?;
	theme_from_kdeglobals(&text)
}

fn theme_from_kdeglobals(text: &str) -> Option<String> {
	let mut in_sounds = false;
	for line in text.lines().map(str::trim) {
		if line.starts_with('[') {
			in_sounds = line == "[Sounds]";
		} else if in_sounds && let Some(value) = line.strip_prefix("Theme=") {
			return Some(value.trim().to_owned()).filter(|theme| !theme.is_empty());
		}
	}
	None
}

/// Theme names to search, in order of preference.
fn theme_order() -> Vec<String> {
	let mut themes: Vec<String> = current_theme().into_iter().collect();
	let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| desktop.contains("KDE"));
	if kde {
		themes.push("ocean".to_owned());
	}
	themes.push("freedesktop".to_owned());
	themes.dedup();
	themes
}

const EXTENSIONS: [&str; 4] = ["oga", "ogg", "wav", "flac"];

/// The file the desktop would play for an ordinary notification.
fn default_sound_file() -> Option<PathBuf> {
	let dirs = sound_dirs();
	theme_order().iter().find_map(|theme| {
		DEFAULT_SOUND_NAMES.iter().find_map(|name| {
			dirs.iter().find_map(|dir| {
				EXTENSIONS.iter().find_map(|extension| {
					let file = dir
						.join(theme)
						.join("stereo")
						.join(format!("{name}.{extension}"));
					file.is_file().then_some(file)
				})
			})
		})
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_kde_sound_theme_is_read_from_its_section() {
		let text = "[General]\nTheme=breeze\n\n[Sounds]\nEnable=true\nTheme=ocean\n";
		assert_eq!(theme_from_kdeglobals(text).as_deref(), Some("ocean"));
		assert_eq!(theme_from_kdeglobals("[General]\nTheme=x\n"), None);
	}

	#[test]
	fn silent_and_tones_never_ask_the_daemon_for_a_sound() {
		assert_eq!(resolve(&Sound::Silent), (None, None));
		let (played, hint) = resolve(&Sound::Tone {
			tone: crate::audio::Tone::Ding,
		});
		assert!(played.is_some());
		assert!(hint.is_none());
	}

	#[test]
	fn the_default_sound_is_played_or_left_to_the_daemon() {
		let (played, hint) = resolve(&Sound::Default);
		assert!(played.is_some() != hint.is_some());
	}
}
