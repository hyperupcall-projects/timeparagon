//! Desktop editing for the wake-up alarms that ring on Android.

use iced::Task;
use timeparagon_core::reminders::Sound;

use crate::app::{self, Message, State};

#[derive(Debug)]
pub struct Editor {
	pub id: u64,
	pub minutes: String,
}

#[derive(Debug, Clone)]
pub enum Action {
	Add,
	Edit(u64),
	Close,
	Delete(u64),
	Enabled(bool),
	Direction(i32),
	Minutes(String),
	Sound(Sound),
	Volume(u8),
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	match action {
		Action::Add => {
			let id = state.config.sleep_alarms.add();
			state.sleep_alarm_editor = Some(Editor {
				id,
				minutes: "1".into(),
			});
		}
		Action::Edit(id) => {
			if let Some(alarm) = state
				.config
				.sleep_alarms
				.alarms
				.iter()
				.find(|alarm| alarm.id == id)
			{
				state.sleep_alarm_editor = Some(Editor {
					id,
					minutes: alarm
						.offset_minutes
						.unsigned_abs()
						.clamp(1, 1440)
						.to_string(),
				});
			}
			return Task::none();
		}
		Action::Close => {
			state.sleep_alarm_editor = None;
			return Task::none();
		}
		Action::Delete(id) => {
			state
				.config
				.sleep_alarms
				.alarms
				.retain(|alarm| alarm.id != id);
			state.sleep_alarm_editor = None;
		}
		change => {
			let Some(editor) = &mut state.sleep_alarm_editor else {
				return Task::none();
			};
			let Some(alarm) = state
				.config
				.sleep_alarms
				.alarms
				.iter_mut()
				.find(|alarm| alarm.id == editor.id)
			else {
				return Task::none();
			};
			match change {
				Action::Enabled(enabled) => alarm.enabled = enabled,
				Action::Direction(direction) => {
					let minutes = editor.minutes.parse::<i32>().unwrap_or(1).clamp(1, 1440);
					editor.minutes = minutes.to_string();
					alarm.offset_minutes = direction.clamp(-1, 1) * minutes;
				}
				Action::Minutes(value) => {
					editor.minutes = value;
					let Ok(minutes @ 1..=1440) = editor.minutes.parse::<i32>() else {
						return Task::none();
					};
					alarm.offset_minutes = alarm.offset_minutes.signum() * minutes;
				}
				Action::Sound(sound) => alarm.sound = sound,
				Action::Volume(volume) => alarm.volume = volume.min(100),
				_ => unreachable!(),
			}
		}
	}
	app::queue_save(state)
}
