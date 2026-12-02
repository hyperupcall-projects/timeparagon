//! Desktop editing for the sleep alarms and mode changes that run on Android.

use iced::Task;
use timeparagon_core::reminders::Sound;
use timeparagon_core::sleep_alarms::{PhoneMode, SleepAnchor};

use crate::app::{self, Message, State};

#[derive(Debug)]
pub struct Editor {
	pub id: u64,
	pub minutes: String,
	pub automation: bool,
}

#[derive(Debug, Clone)]
pub enum Action {
	Add,
	AddAutomation(SleepAnchor),
	Edit(u64),
	EditAutomation(u64),
	Close,
	Delete(u64),
	DeleteAutomation(u64),
	Enabled(bool),
	Direction(i32),
	Minutes(String),
	Sound(Sound),
	Volume(u8),
	Mode(PhoneMode),
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	match action {
		Action::Add => {
			let id = state.config.sleep_alarms.add();
			state.sleep_alarm_editor = Some(Editor {
				id,
				minutes: "1".into(),
				automation: false,
			});
		}
		Action::AddAutomation(anchor) => {
			let id = state.config.sleep_automations.add(anchor);
			state.sleep_alarm_editor = Some(Editor {
				id,
				minutes: "1".into(),
				automation: true,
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
					automation: false,
				});
			}
			return Task::none();
		}
		Action::EditAutomation(id) => {
			if let Some(rule) = state
				.config
				.sleep_automations
				.rules
				.iter()
				.find(|rule| rule.id == id)
			{
				state.sleep_alarm_editor = Some(Editor {
					id,
					minutes: rule
						.offset_minutes
						.unsigned_abs()
						.clamp(1, 1440)
						.to_string(),
					automation: true,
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
		Action::DeleteAutomation(id) => {
			state
				.config
				.sleep_automations
				.rules
				.retain(|rule| rule.id != id);
			state.sleep_alarm_editor = None;
		}
		change => {
			let Some(editor) = &mut state.sleep_alarm_editor else {
				return Task::none();
			};
			let changed = if editor.automation {
				let Some(rule) = state
					.config
					.sleep_automations
					.rules
					.iter_mut()
					.find(|rule| rule.id == editor.id)
				else {
					return Task::none();
				};
				match change {
					Action::Mode(mode) => {
						rule.mode = mode;
						true
					}
					change => change_timing(
						change,
						&mut editor.minutes,
						&mut rule.offset_minutes,
						&mut rule.enabled,
					),
				}
			} else {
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
					Action::Sound(sound) => {
						alarm.sound = sound;
						true
					}
					Action::Volume(volume) => {
						alarm.volume = volume.min(100);
						true
					}
					change => change_timing(
						change,
						&mut editor.minutes,
						&mut alarm.offset_minutes,
						&mut alarm.enabled,
					),
				}
			};
			if !changed {
				return Task::none();
			}
		}
	}
	app::queue_save(state)
}

fn change_timing(change: Action, draft: &mut String, offset: &mut i32, enabled: &mut bool) -> bool {
	match change {
		Action::Enabled(value) => *enabled = value,
		Action::Direction(direction) => {
			let minutes = draft.parse::<i32>().unwrap_or(1).clamp(1, 1440);
			*draft = minutes.to_string();
			*offset = direction.clamp(-1, 1) * minutes;
		}
		Action::Minutes(value) => {
			*draft = value;
			let Ok(minutes @ 1..=1440) = draft.parse::<i32>() else {
				return false;
			};
			*offset = offset.signum() * minutes;
		}
		_ => return false,
	}
	true
}
