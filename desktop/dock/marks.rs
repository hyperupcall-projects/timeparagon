//! What the icons on the strip's spans are looked up in. The dock runs in a
//! process of its own, so it reads the notes and habits for itself.

use timeparagon_core::calendar::Event;
use timeparagon_core::config::CalendarSettings;
use timeparagon_core::habits::Library as Habits;
use timeparagon_core::notes::{self, Library as Notes};
use timeparagon_core::places::{self, Place};

#[derive(Default)]
pub struct Sources {
	notes: Notes,
	/// The habits whose notes show on their events.
	habits: Habits,
	/// The notes directory's fingerprint when it was last read.
	notes_seen: Option<u64>,
}

impl Sources {
	pub fn load() -> Self {
		let mut sources = Self::default();
		sources.refresh_notes();
		sources.refresh_habits();
		sources
	}

	/// Rereads the notes when their files or connections have changed since
	/// they were last read. Returns whether they had.
	pub fn refresh_notes(&mut self) -> bool {
		let Some(directory) = notes::directory() else {
			let changed = !self.notes.notes.is_empty();
			*self = Self {
				habits: std::mem::take(&mut self.habits),
				..Self::default()
			};
			return changed;
		};
		let seen = notes::fingerprint(&directory);
		if self.notes_seen == Some(seen) {
			return false;
		}
		match Notes::read(&directory) {
			Ok(library) => {
				self.notes = library;
				self.notes_seen = Some(seen);
				true
			}
			Err(error) => {
				log::warn!("the dock could not read the notes: {error}");
				false
			}
		}
	}

	/// Rereads the habits, which say whose notes a habit event shows.
	pub fn refresh_habits(&mut self) {
		match timeparagon_core::habits::store::Storage::load(crate::task_db::path()) {
			Ok((_, habits)) => self.habits = habits,
			Err(error) => log::warn!("the dock could not read the habits: {error}"),
		}
	}

	/// Whether an event has notes and a location, for the icons on its span.
	pub fn marked(
		&self,
		event: &Event,
		settings: &CalendarSettings,
		places: &[Place],
	) -> (bool, bool) {
		let note = notes::calendar_target(event, settings, &self.habits, std::iter::empty())
			.is_some_and(|link| self.notes.any_linked(&link));
		(note, places::has_location(places, event))
	}
}
