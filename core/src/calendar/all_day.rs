//! Whether an event takes clock time, whole days, or both.
//!
//! "All-day combined" keeps one event as two on Google: the timed event, and
//! an all-day event over the same days with the same title, description,
//! color, projects, labels, reminders and repeat. Both carry the same
//! [`PROPERTY`], which is how either finds the other. The editor shows the
//! pair as one: it opens with the timed half's times whichever half was
//! opened, and saving writes both.

use super::{EditDraft, Event, SaveScope, api, operations};
use chrono::{DateTime, Local};

/// The private extended property both halves of a combined pair share.
pub const PROPERTY: &str = "ttAllDayPair";

/// The three positions of the All-day control, left to right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
	/// Clock times only.
	#[default]
	Intraday,
	/// The timed event plus an all-day event over the same days.
	Combined,
	/// Whole days only.
	Only,
}

impl Mode {
	pub const ALL: [Self; 3] = [Self::Intraday, Self::Combined, Self::Only];

	pub fn label(self) -> &'static str {
		match self {
			Self::Intraday => "Intraday",
			Self::Combined => "All-day combined",
			Self::Only => "All-day only",
		}
	}

	/// The control's icon, from [`crate::theme::all_day_icons`].
	pub fn icon(self) -> &'static str {
		use crate::theme::all_day_icons;
		match self {
			Self::Intraday => all_day_icons::INTRADAY,
			Self::Combined => all_day_icons::COMBINED,
			Self::Only => all_day_icons::ONLY,
		}
	}
}

/// The other half of `event`'s combined pair among `events`: the one with
/// the same pair key and the other shape. For a repeating pair it is the
/// occurrence on the same day.
pub fn partner<'a>(
	event: &Event,
	events: impl IntoIterator<Item = &'a Event>,
) -> Option<&'a Event> {
	partner_by(event, event.details.all_day_pair.as_deref()?, events)
}

fn partner_by<'a>(
	event: &Event,
	key: &str,
	events: impl IntoIterator<Item = &'a Event>,
) -> Option<&'a Event> {
	let mut fallback = None;
	for other in events {
		if other.id == event.id
			|| other.all_day == event.all_day
			|| other.details.all_day_pair.as_deref() != Some(key)
		{
			continue;
		}
		let (timed, whole) = if event.all_day {
			(other, event)
		} else {
			(event, other)
		};
		let day = timed.start.date_naive();
		// An all-day end is the exclusive midnight after its last day.
		if whole.start.date_naive() <= day && day < whole.end.date_naive() {
			return Some(other);
		}
		if !other.is_occurrence() && !event.is_occurrence() {
			fallback.get_or_insert(other);
		}
	}
	fallback
}

impl EditDraft {
	/// Where the All-day control stands.
	pub fn all_day_mode(&self) -> Mode {
		if self.combined {
			Mode::Combined
		} else if self.all_day {
			Mode::Only
		} else {
			Mode::Intraday
		}
	}

	/// Moves the All-day control. Combined shows the timed half's times, so
	/// it switches to clock times like Intraday does. Leaving Combined lets
	/// go of the pair's key, which is what tells a save to delete the other
	/// half (see [`plan`]).
	pub fn set_all_day_mode(&mut self, mode: Mode) {
		self.set_all_day(mode == Mode::Only);
		self.combined = mode == Mode::Combined;
		if mode != Mode::Combined {
			self.all_day_pair = None;
		}
	}

	/// Opens `self`, the draft of one half of a combined pair, as the pair:
	/// with the timed half's times, whichever half it was made from.
	pub fn with_partner(mut self, partner: &Event) -> Self {
		if self.all_day && !partner.all_day {
			let id = std::mem::take(&mut self.id);
			let timed = Self::from_event(partner);
			self.start = timed.start;
			self.end = timed.end;
			self.start_text = timed.start_text;
			self.end_text = timed.end_text;
			self.date_text = timed.date_text;
			self.end_date_text = timed.end_date_text;
			self.all_day = false;
			self.id = id;
		}
		self.combined = true;
		self
	}

	/// The other half of the pair this draft of `original` belongs to, among
	/// `events`: by the key `original` has, or, before the copy of `original`
	/// loaded has one, by the key given in this editor.
	pub fn partner_in<'a>(
		&self,
		original: &Event,
		events: impl IntoIterator<Item = &'a Event>,
	) -> Option<&'a Event> {
		let key = original
			.details
			.all_day_pair
			.as_deref()
			.or(self.all_day_pair.as_deref())?;
		partner_by(original, key, events)
	}

	/// Gives a combined draft the key its two events will share, if it has
	/// none yet. Kept in the editor, a second save finds the same pair.
	pub fn ensure_pair_key(&mut self) -> Result<(), String> {
		if self.combined && self.all_day_pair.is_none() {
			self.all_day_pair = Some(operations::new_id()?);
		}
		Ok(())
	}

	/// [`Self::with_partner`] with the partner looked up among `events`.
	pub fn paired_in<'a>(self, event: &Event, events: impl IntoIterator<Item = &'a Event>) -> Self {
		match partner(event, events) {
			Some(partner) => self.with_partner(partner),
			None => self,
		}
	}

	/// This draft as the all-day half of its pair.
	fn whole_days(&self) -> Self {
		let mut draft = self.clone();
		draft.combined = false;
		draft.set_all_day(true);
		draft
	}

	/// This draft's shared fields, written to `target`, the pair's other
	/// half. What belongs to one event only, such as its guests, notes and
	/// visibility, stays the target's own.
	fn mirrored_onto(&self, target: &Event) -> Self {
		let own = Self::from_event(target);
		let mut draft = self.clone();
		draft.id = own.id;
		draft.meeting = own.meeting;
		draft.sleep = own.sleep;
		draft.series_id = own.series_id;
		draft.hidden_today = None;
		draft.notes.clear();
		draft.habit_changed = false;
		draft.habit_id = None;
		draft.combined = false;
		draft
	}
}

/// One write a save of a pair makes. At most two live at once, so their
/// size does not matter.
#[allow(clippy::large_enum_variant)]
enum Write {
	Save(Event, EditDraft),
	Create(EditDraft),
	Delete(Event),
}

/// The writes saving `draft` over `original` with `scope` makes, with
/// `partner` the other half of its pair when it has one.
fn plan(
	original: &Event,
	partner: Option<&Event>,
	draft: &EditDraft,
	scope: SaveScope,
) -> Result<Vec<Write>, String> {
	let mut draft = draft.clone();
	if !draft.combined {
		// A draft that still holds the key was not moved off Combined: one
		// made for a drag, say. It changes this event alone.
		if draft.all_day_pair.is_some() {
			return Ok(vec![Write::Save(original.clone(), draft)]);
		}
		// Back to one event: the other half goes.
		let mut writes = vec![Write::Save(original.clone(), draft)];
		writes.extend(partner.cloned().map(Write::Delete));
		return Ok(writes);
	}
	draft.ensure_pair_key()?;
	draft.combined = false;
	let whole = draft.whole_days();
	// Each event keeps the shape it has, so only what changed is written.
	let (mine, other) = if original.all_day {
		(whole, draft)
	} else {
		(draft, whole)
	};
	Ok(vec![
		Write::Save(original.clone(), mine),
		match partner {
			Some(partner) => Write::Save(partner.clone(), other.mirrored_onto(partner)),
			// Combining one occurrence on its own gives it an other half of
			// its own, on that day only, not a second series.
			None if original.is_occurrence() && scope == SaveScope::Current => {
				Write::Create(other.one_off())
			}
			None => Write::Create(other),
		},
	])
}

impl EditDraft {
	/// This draft without its repeat.
	fn one_off(mut self) -> Self {
		self.rule = crate::recurrence::Rule::from_recurrence(
			self.start.date_naive(),
			&crate::recurrence::Recurrence::from_lines(&[]),
		);
		self.recurrence_changed = true;
		self
	}
}

/// Where `partner`, the other half of a pair, goes when its other half moves
/// from `from` to `to`: as many days on, with its own times. `None` when
/// the move keeps the day, which only changes the timed half.
pub fn follow(
	partner: &Event,
	from: DateTime<Local>,
	to: DateTime<Local>,
) -> Option<(DateTime<Local>, DateTime<Local>)> {
	let days = (to.date_naive() - from.date_naive()).num_days();
	if days == 0 {
		return None;
	}
	let day = partner.start.date_naive() + chrono::Duration::days(days);
	Some(super::move_start_day(
		partner.start,
		partner.end,
		day,
		partner.all_day,
	))
}

/// Saves `draft` over `original` as [`super::save_event_scope`] does, and
/// brings the other half of its pair along: created, updated or deleted as
/// the All-day control now says. `partner` is that half when it exists.
pub fn save_scope(
	original: &Event,
	partner: Option<&Event>,
	draft: &EditDraft,
	scope: SaveScope,
	description: &str,
) -> Result<api::Saved, String> {
	let mut saved = None;
	for write in plan(original, partner, draft, scope)? {
		match write {
			Write::Save(target, draft) => {
				let result = super::save_event_scope(&target, &draft, scope, description, None)?;
				saved.get_or_insert(result);
			}
			Write::Create(draft) => {
				super::create_event_from(&draft.calendar_id, &draft, description, None)?;
			}
			Write::Delete(target) => {
				super::delete_event_scope(&target.calendar_id, &target.id, scope, false)?;
			}
		}
	}
	saved.ok_or_else(|| "Nothing to save".to_owned())
}

/// Creates the event `draft` describes on `calendar_id`, and its all-day
/// half too when it is combined. Guests are invited to the timed event only.
pub fn create(
	calendar_id: &str,
	draft: &EditDraft,
	description: &str,
	meeting: Option<&super::meeting::Form>,
) -> Result<api::Inserted, String> {
	if !draft.combined {
		return super::create_event_from(calendar_id, draft, description, meeting);
	}
	let mut timed = draft.clone();
	timed.ensure_pair_key()?;
	timed.combined = false;
	let inserted = super::create_event_from(calendar_id, &timed, description, meeting)?;
	super::create_event_from(calendar_id, &timed.whole_days(), description, None)?;
	Ok(inserted)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::calendar::{Details, at_clock};
	use chrono::NaiveDate;

	fn day(d: u32) -> NaiveDate {
		NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
	}

	fn event(id: &str, all_day: bool, pair: Option<&str>) -> Event {
		let (start, end) = if all_day {
			(at_clock(day(4), 0, 0), at_clock(day(5), 0, 0))
		} else {
			(at_clock(day(4), 9, 0), at_clock(day(4), 10, 30))
		};
		Event {
			id: id.into(),
			calendar_id: "cal".into(),
			title: "Offsite".into(),
			start,
			end,
			all_day,
			color: crate::calendar::colors::DEFAULT_EVENT,
			completed: false,
			details: Details {
				all_day_pair: pair.map(str::to_owned),
				..Default::default()
			},
		}
	}

	#[test]
	fn modes_read_back_from_the_draft() {
		let mut draft = EditDraft::from_event(&event("a", false, None));
		assert_eq!(draft.all_day_mode(), Mode::Intraday);
		draft.set_all_day_mode(Mode::Combined);
		assert_eq!(draft.all_day_mode(), Mode::Combined);
		assert!(!draft.all_day);
		draft.set_all_day_mode(Mode::Only);
		assert_eq!(draft.all_day_mode(), Mode::Only);
		assert!(draft.all_day);
		draft.set_all_day_mode(Mode::Intraday);
		assert_eq!(draft.all_day_mode(), Mode::Intraday);
	}

	#[test]
	fn each_half_finds_the_other_on_its_day() {
		let timed = event("t", false, Some("k"));
		let whole = event("w", true, Some("k"));
		let stranger = event("s", true, Some("other"));
		let events = [timed.clone(), whole.clone(), stranger];
		assert_eq!(partner(&timed, &events).map(|e| e.id.as_str()), Some("w"));
		assert_eq!(partner(&whole, &events).map(|e| e.id.as_str()), Some("t"));
		assert!(partner(&event("x", false, None), &events).is_none());
	}

	#[test]
	fn opening_the_all_day_half_shows_the_timed_halfs_times() {
		let timed = event("t", false, Some("k"));
		let whole = event("w", true, Some("k"));
		let draft = EditDraft::from_event(&whole).paired_in(&whole, [&timed, &whole]);
		assert_eq!(draft.id, "w");
		assert_eq!(draft.all_day_mode(), Mode::Combined);
		assert_eq!(draft.start, timed.start);
		assert_eq!(draft.end, timed.end);
		assert_eq!(draft.start_text, "09:00");
	}

	#[test]
	fn combining_creates_the_all_day_half_with_the_same_details() {
		let original = event("t", false, None);
		let mut draft = EditDraft::from_event(&original);
		draft.title = "Retreat".into();
		draft.labels = vec!["away".into()];
		draft.set_all_day_mode(Mode::Combined);
		let writes = plan(&original, None, &draft, SaveScope::Current).unwrap();
		let [Write::Save(target, mine), Write::Create(other)] = &writes[..] else {
			panic!("expected a save and a create");
		};
		assert_eq!(target.id, "t");
		assert!(!mine.all_day);
		assert!(other.all_day);
		assert_eq!(other.title, "Retreat");
		assert_eq!(other.labels, vec!["away".to_owned()]);
		assert!(mine.all_day_pair.is_some());
		assert_eq!(mine.all_day_pair, other.all_day_pair);
		assert_eq!(other.start.date_naive(), day(4));
		assert_eq!(other.end.date_naive(), day(5));
	}

	#[test]
	fn a_combined_pair_saves_each_half_in_its_own_shape() {
		let timed = event("t", false, Some("k"));
		let whole = event("w", true, Some("k"));
		let mut draft = EditDraft::from_event(&whole).with_partner(&timed);
		draft.title = "Renamed".into();
		let writes = plan(&whole, Some(&timed), &draft, SaveScope::Current).unwrap();
		let [Write::Save(first, a), Write::Save(second, b)] = &writes[..] else {
			panic!("expected two saves");
		};
		assert_eq!(
			(first.id.as_str(), a.id.as_str(), a.all_day),
			("w", "w", true)
		);
		assert_eq!(
			(second.id.as_str(), b.id.as_str(), b.all_day),
			("t", "t", false)
		);
		assert_eq!(b.start, timed.start);
		assert!(a.title == "Renamed" && b.title == "Renamed");
		// Only the rename is new to either half.
		let mut renamed = whole.clone();
		renamed.title = "Renamed".into();
		assert!(!a.changes(&renamed));
		renamed = timed.clone();
		renamed.title = "Renamed".into();
		assert!(!b.changes(&renamed));
	}

	#[test]
	fn a_draft_still_holding_the_key_leaves_the_other_half_alone() {
		// As a drag makes one: not combined, but not moved off Combined.
		let timed = event("t", false, Some("k"));
		let whole = event("w", true, Some("k"));
		let mut draft = EditDraft::from_event(&timed);
		draft.start += chrono::Duration::hours(1);
		let writes = plan(&timed, Some(&whole), &draft, SaveScope::Current).unwrap();
		let [Write::Save(target, saved)] = &writes[..] else {
			panic!("expected one save");
		};
		assert_eq!(target.id, "t");
		assert_eq!(saved.all_day_pair.as_deref(), Some("k"));
	}

	#[test]
	fn combining_one_occurrence_adds_a_one_off_all_day_event() {
		let mut occurrence = event("t_20261204", false, None);
		occurrence.details.recurring_event_id = Some("t".into());
		let mut draft = EditDraft::from_event(&occurrence);
		draft.rule = crate::recurrence::Rule::from_recurrence(
			day(4),
			&crate::recurrence::Recurrence::from_lines(&["RRULE:FREQ=WEEKLY".to_owned()]),
		);
		draft.set_all_day_mode(Mode::Combined);
		let created = |scope| {
			let writes = plan(&occurrence, None, &draft, scope).unwrap();
			let Some(Write::Create(other)) = writes.into_iter().nth(1) else {
				panic!("expected the all-day half to be created");
			};
			other.recurrence_lines().unwrap()
		};
		assert!(created(SaveScope::Current).is_empty());
		assert!(!created(SaveScope::All).is_empty());
	}

	#[test]
	fn the_other_half_follows_a_move_to_another_day_only() {
		let timed = event("t", false, Some("k"));
		let whole = event("w", true, Some("k"));
		// Later the same day: the all-day half stays.
		assert!(
			follow(
				&whole,
				timed.start,
				timed.start + chrono::Duration::hours(3)
			)
			.is_none()
		);
		// Two days on, either way round.
		let (start, end) =
			follow(&whole, timed.start, timed.start + chrono::Duration::days(2)).unwrap();
		assert_eq!(
			(start, end),
			(at_clock(day(6), 0, 0), at_clock(day(7), 0, 0))
		);
		let (start, end) = follow(&timed, whole.start, at_clock(day(3), 0, 0)).unwrap();
		assert_eq!(
			(start, end),
			(at_clock(day(3), 9, 0), at_clock(day(3), 10, 30))
		);
	}

	#[test]
	fn leaving_combined_deletes_the_other_half_and_the_key() {
		let timed = event("t", false, Some("k"));
		let whole = event("w", true, Some("k"));
		let mut draft = EditDraft::from_event(&timed).with_partner(&whole);
		draft.set_all_day_mode(Mode::Intraday);
		let writes = plan(&timed, Some(&whole), &draft, SaveScope::Current).unwrap();
		let [Write::Save(_, saved), Write::Delete(gone)] = &writes[..] else {
			panic!("expected a save and a delete");
		};
		assert_eq!(gone.id, "w");
		assert!(saved.all_day_pair.is_none());
		assert!(saved.changes(&timed));
	}
}
