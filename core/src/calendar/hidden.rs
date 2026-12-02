//! Events hidden until the next local midnight, independently of the viewed date.

use chrono::{DateTime, Local, NaiveDate};
use serde::{Deserialize, Serialize};

use super::Event;

pub const HELP: &str =
	"Hide this event from all views until midnight. Find it in View → Other to unhide it sooner.";

/// Keep enough to restore an event even after navigating outside its loaded range.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HiddenEvent {
	pub calendar_id: String,
	pub id: String,
	pub title: String,
	pub start: DateTime<Local>,
	pub all_day: bool,
	pub hidden_on: NaiveDate,
}

impl HiddenEvent {
	pub fn matches(&self, event: &Event) -> bool {
		self.id == event.id && self.calendar_id == event.calendar_id
	}

	pub fn active(&self) -> bool {
		self.hidden_on == crate::clock::now().date_naive()
	}
}

impl crate::config::CalendarSettings {
	pub fn event_hidden(&self, event: &Event) -> bool {
		self.hidden_events
			.iter()
			.any(|entry| entry.active() && entry.matches(event))
	}

	pub fn set_event_hidden(&mut self, event: &Event, hidden: bool) {
		self.hidden_events
			.retain(|entry| entry.active() && !entry.matches(event));
		if hidden {
			self.hidden_events.push(HiddenEvent {
				calendar_id: event.calendar_id.clone(),
				id: event.id.clone(),
				title: event.title.clone(),
				start: event.start,
				all_day: event.all_day,
				hidden_on: crate::clock::now().date_naive(),
			});
		}
	}

	/// Returns whether expired entries were removed, so reactive views can refresh.
	pub fn reset_hidden_events(&mut self) -> bool {
		let before = self.hidden_events.len();
		self.hidden_events.retain(HiddenEvent::active);
		before != self.hidden_events.len()
	}

	pub fn unhide_event(&mut self, calendar_id: &str, id: &str) {
		self.hidden_events.retain(|entry| {
			entry.active() && !(entry.calendar_id == calendar_id && entry.id == id)
		});
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::calendar::{self, Store, at_clock};
	use crate::config::{CalendarSettings, Config};

	#[test]
	fn hiding_expires_at_midnight_even_while_viewing_a_different_day() {
		let snapshot = calendar::sample_snapshot();
		let event = snapshot.events[0].clone();
		let today = event.start.date_naive().succ_opt().unwrap();
		let _clock = crate::clock::freeze(at_clock(today, 23, 59).to_utc());
		let mut settings = CalendarSettings {
			day_end_hour: 3,
			..Default::default()
		};
		settings.set_event_hidden(&event, true);
		settings.set_event_hidden(&event, true);
		assert_eq!(settings.hidden_events.len(), 1);
		assert!(!calendar::event_enabled(
			&snapshot.calendars,
			&event,
			&settings
		));
		let mut other_calendar = event.clone();
		other_calendar.calendar_id.push_str("-another");
		assert!(!settings.event_hidden(&other_calendar));
		let mut next_occurrence = event.clone();
		next_occurrence.id.push_str("-next-occurrence");
		assert!(!settings.event_hidden(&next_occurrence));
		let _midnight = crate::clock::freeze(at_clock(today.succ_opt().unwrap(), 0, 0).to_utc());
		assert!(!settings.event_hidden(&event));
		assert!(calendar::event_enabled(
			&snapshot.calendars,
			&event,
			&settings
		));
		assert!(settings.reset_hidden_events());
		assert!(settings.hidden_events.is_empty());
	}

	#[test]
	fn hidden_events_survive_restart_and_can_be_unhidden_outside_the_loaded_range() {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("events.sqlite3");
		let event = calendar::sample_snapshot().events.remove(0);
		let baseline = Config::default();
		let mut config = baseline.clone();
		config.calendar.set_event_hidden(&event, true);
		crate::settings::save(&path, &baseline, &config).unwrap();
		let loaded: Config = crate::settings::load(&path, |_| {}).unwrap().value;
		assert!(loaded.calendar.event_hidden(&event));
		assert_eq!(loaded.calendar.hidden_events[0].title, event.title);
		crate::settings::update(&path, |config: &mut Config| {
			config.calendar.unhide_event(&event.calendar_id, &event.id)
		})
		.unwrap();
		let loaded: Config = crate::settings::load(&path, |_| {}).unwrap().value;
		assert!(!loaded.calendar.event_hidden(&event));
	}

	#[test]
	fn hiding_removes_timed_and_all_day_events_from_every_store_projection() {
		let mut snapshot = calendar::sample_snapshot();
		let event = snapshot
			.events
			.iter()
			.find(|event| !event.all_day && !event.is_task())
			.unwrap()
			.clone();
		let mut all_day = event.clone();
		all_day.id.push_str("-all-day");
		all_day.all_day = true;
		snapshot.events.push(all_day.clone());
		let store = Store::with_snapshot(snapshot);
		let mut settings = CalendarSettings::default();
		for event in [&event, &all_day] {
			settings.set_event_hidden(event, true);
		}
		let shown = |candidate: &Event| candidate.id == event.id || candidate.id == all_day.id;
		assert!(!store.visible_events(&settings).any(shown));
		assert!(!store.timed_events(&settings).any(shown));
		assert!(!store.all_day_events(&settings).any(shown));
		assert!(
			!store
				.timed_events_on(store.day, &settings)
				.into_iter()
				.any(shown)
		);
		assert!(
			!store.timed_events_on_days(&[store.day], &settings)[0]
				.iter()
				.any(|event| shown(event))
		);
		assert!(!store.all_day_events_on(store.day, &settings).any(shown));
		assert!(
			!store
				.task_list_events_on(store.day, &settings)
				.into_iter()
				.any(shown)
		);
		// Hiding is a view preference; the event and its calendar fields stay intact.
		assert_eq!(store.event(&event.id).unwrap(), &event);
		let mut draft = calendar::EditDraft::from_event(&event);
		draft.hidden_today = Some(true);
		assert!(!draft.changes(&event));
	}
}
