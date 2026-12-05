//! Desktop recurring task and habit membership in time blocks.
use super::{
	PendingInto, PendingJoin, PendingRecurring, RecurringItem, add_block_item, block_repeats,
	day_start_hour, event, save,
};
use crate::app::{Message, State};
use crate::calendar::{self, Event};
use crate::{blocking, task_operations::BusyKey};
use chrono::NaiveDate;
use iced::Task;
use timeparagon_core::task_edit::Change;
use timeparagon_core::timeblocking::{
	Metadata, block_key, can_repeat_with, is_block, is_follower, membership, metadata,
};

#[derive(Debug, Clone)]
pub enum Action {
	/// Move the recurring item being confirmed into its block. `true` also
	/// deletes the item's future occurrences.
	MoveRecurring(bool),
	CancelRecurring,
	/// Add to a repeating block's occurrence only (`true`), or repeat with
	/// the block (`false`).
	OneOff(bool),
	/// Take a task repeating with its block out of it from this occurrence
	/// on: this occurrence and the later ones are deleted.
	StopRepeating(String),
	/// Have a one-off task or habit (first) in a repeating block (second)
	/// repeat with the block from this occurrence on.
	RepeatWithBlock(String, String),
	/// Go ahead with the habit waiting in [`Workspace::pending_join`].
	ConfirmRepeatWithBlock,
	CancelRepeatWithBlock,
	/// Put a task or habit dragged on the calendar grid (first) into a time
	/// block (second). One that repeats asks which occurrences go in first.
	IntoBlock(String, String),
	/// Put these occurrences of the item waiting in
	/// [`Workspace::pending_into`] into its block.
	IntoBlockScoped(calendar::SaveScope),
	CancelIntoBlock,
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	match action {
		Action::CancelRecurring => {
			state.timeblocking.pending_recurring = None;
			Task::none()
		}
		Action::OneOff(one_off) => {
			state.timeblocking.one_off = one_off;
			Task::none()
		}
		Action::StopRepeating(id) => stop_repeating(state, &id),
		Action::RepeatWithBlock(task, block) => repeat_with_block(state, &task, &block, false),
		Action::ConfirmRepeatWithBlock => {
			let Some(PendingJoin { task, block }) = state.timeblocking.pending_join.take() else {
				return Task::none();
			};
			repeat_with_block(state, &task, &block, true)
		}
		Action::CancelRepeatWithBlock => {
			state.timeblocking.pending_join = None;
			Task::none()
		}
		Action::MoveRecurring(future) => move_recurring(state, future),
		Action::IntoBlock(item, block) => into_block(state, &item, &block),
		Action::IntoBlockScoped(scope) => into_block_scoped(state, scope),
		Action::CancelIntoBlock => {
			state.timeblocking.pending_into = None;
			Task::none()
		}
	}
}

/// How many minutes `event` would take up in a time block if it were dragged
/// into one on the calendar grid. `None` for what cannot go into a block:
/// only open tasks on the app's calendar and open occurrences of a habit's
/// own event can. Time blocks, nights, meetings and finished items are moved
/// in time instead.
pub fn minutes_in_block(state: &State, event: &Event) -> Option<u32> {
	if event.all_day
		|| event.completed
		|| event.details.sleep.is_some()
		|| is_block(event, &state.config.calendar)
	{
		return None;
	}
	if event.is_calendar_task() {
		return u32::try_from(membership::task_minutes(event)).ok();
	}
	(!event.is_task() && event.details.habit && state.habits.habit_of(event).is_some())
		.then(|| habit_minutes(event))
}

/// A habit event's length, which the habit keeps once it is planned in a
/// block.
fn habit_minutes(event: &Event) -> u32 {
	match (event.end - event.start).num_minutes() {
		minutes @ 1..=1440 => minutes as u32,
		_ => 30,
	}
}

/// Puts a task or habit dragged on the calendar grid into a time block, as
/// that one occurrence, even when the block repeats. A task is assigned to
/// the block; a habit's own event is replaced by the habit planned in the
/// block. One that repeats waits in [`super::Workspace::pending_into`] for
/// which of its occurrences go in.
pub(super) fn into_block(state: &mut State, item_id: &str, block_id: &str) -> Task<Message> {
	// The grid drag that sent this has ended.
	state.calendar_dragging = false;
	if !state.task_operations.busy.is_empty() {
		return Task::none();
	}
	let Some((item, block)) = into_parts(state, item_id, block_id) else {
		return Task::none();
	};
	if membership::in_block(&item, &block, day_start_hour(state)) {
		return Task::none();
	}
	if item.is_recurring() {
		state.timeblocking.pending_into = Some(PendingInto {
			item: item.id,
			block: block.id,
		});
		return Task::none();
	}
	if item.is_task() {
		return crate::task_operations::edit(
			state,
			item.id,
			Change::Block(block_key(&block), block.start, block.end),
			None,
		);
	}
	move_into(state, &item, &block, calendar::SaveScope::Current)
}

/// Puts the occurrences in `scope` of the repeating item waiting in
/// [`super::Workspace::pending_into`] into its block.
pub(super) fn into_block_scoped(state: &mut State, scope: calendar::SaveScope) -> Task<Message> {
	if !state.task_operations.busy.is_empty() {
		return Task::none();
	}
	let Some(PendingInto { item, block }) = state.timeblocking.pending_into.take() else {
		return Task::none();
	};
	let Some((item, block)) = into_parts(state, &item, &block) else {
		return Task::none();
	};
	move_into(state, &item, &block, scope)
}

/// The item and the block it is going into, while both still can.
fn into_parts(state: &State, item_id: &str, block_id: &str) -> Option<(Event, Event)> {
	let block = event(state, block_id).filter(|block| is_block(block, &state.config.calendar))?;
	let item = event(state, item_id).filter(|item| minutes_in_block(state, item).is_some())?;
	Some((item.clone(), block.clone()))
}

/// Plans `item` in `block` in place of its occurrences in `scope`, which are
/// deleted. Taking the later occurrences too (`CurrentAndFuture` or `All`)
/// has it repeat with the block from here on, when the block repeats;
/// otherwise it is a one-off in this occurrence of the block.
fn move_into(
	state: &mut State,
	item: &Event,
	block: &Event,
	scope: calendar::SaveScope,
) -> Task<Message> {
	let repeat = scope != calendar::SaveScope::Current && block_repeats(block);
	let (title, notes, planned) = if item.is_task() {
		let mut copy = metadata(item);
		copy.block = None;
		copy.block_series = None;
		copy.repeat_source = None;
		copy.created_at = None;
		(
			item.title.clone(),
			calendar::task_metadata::prose(&item.details.description).to_owned(),
			copy,
		)
	} else {
		let Some(habit) = state
			.habits
			.habit_of(item)
			.and_then(|id| state.habits.library.habit(id))
			.cloned()
		else {
			return Task::none();
		};
		(
			habit.name,
			habit.notes,
			Metadata {
				habit_id: Some(habit.id),
				minutes: habit_minutes(item),
				..Default::default()
			},
		)
	};
	add_block_item(
		state,
		&block.id,
		title,
		notes,
		Some(planned),
		vec![(item.calendar_id.clone(), item.id.clone(), scope)],
		repeat,
	)
}

/// Moves the recurring task or habit awaiting confirmation into its block.
/// Either way the block gets a new task and the occurrence it replaces is
/// deleted. With `future` the ones after it are deleted too, and the new
/// task repeats with the block when the block repeats; otherwise it is a
/// one-off in this occurrence.
pub(super) fn move_recurring(state: &mut State, future: bool) -> Task<Message> {
	if !state.task_operations.busy.is_empty() {
		return Task::none();
	}
	let Some(PendingRecurring { item, block }) = state.timeblocking.pending_recurring.take() else {
		return Task::none();
	};
	let Some((day, repeats)) = event(state, &block)
		.filter(|event| is_block(event, &state.config.calendar))
		.map(|event| (event.start.date_naive(), block_repeats(event)))
	else {
		return Task::none();
	};
	let repeat = future && repeats;
	let scope = if future {
		calendar::SaveScope::CurrentAndFuture
	} else {
		calendar::SaveScope::Current
	};
	match item {
		RecurringItem::Task(id) => {
			let Some(task) = event(state, &id).filter(|task| task.is_task()).cloned() else {
				return Task::none();
			};
			let mut copy = metadata(&task);
			copy.block = None;
			copy.block_series = None;
			copy.repeat_source = None;
			copy.created_at = None;
			add_block_item(
				state,
				&block,
				task.title.clone(),
				calendar::task_metadata::prose(&task.details.description).to_owned(),
				Some(copy),
				vec![(task.calendar_id, task.id, scope)],
				repeat,
			)
		}
		RecurringItem::Habit(habit_id) => {
			let Some(habit) = state.habits.library.habit(&habit_id).cloned() else {
				return Task::none();
			};
			let deletions = habit_occurrences(state, &habit_id, day, future)
				.into_iter()
				.map(|event| (event.calendar_id.clone(), event.id.clone(), scope))
				.collect();
			add_block_item(
				state,
				&block,
				habit.name,
				habit.notes,
				Some(Metadata {
					habit_id: Some(habit_id),
					minutes: 30,
					..Default::default()
				}),
				deletions,
				repeat,
			)
		}
	}
}

/// Ends a task repeating with its block at this occurrence: it and the
/// later ones are deleted, the earlier ones stay as they were.
pub(super) fn stop_repeating(state: &mut State, id: &str) -> Task<Message> {
	if !state.task_operations.busy.is_empty() {
		return Task::none();
	}
	let Some(task) = event(state, id).filter(|task| is_follower(task)).cloned() else {
		return Task::none();
	};
	let scope = calendar::SaveScope::CurrentAndFuture;
	// The occurrences deleted stay in view, locked, until Google confirms
	// (see `Overlay::apply`), as for any other delete.
	state.task_operations.revision += 1;
	crate::task_operations::begin(state, task.id.clone());
	let key = BusyKey::from(task.id.clone());
	blocking::run(move || {
		calendar::delete_event_scope(&task.calendar_id, &task.id, scope, false)?;
		Ok(Vec::new())
	})
	.map(move |result| {
		Message::TaskOperations(crate::task_operations::Action::SavedMany(
			key.clone(),
			result,
		))
	})
}

/// Has a one-off task or habit in a repeating block repeat with the block
/// from this occurrence on. A habit that also repeats on its own is asked
/// about first: once `confirmed`, its own repeat ends from this day, so it
/// is not on the calendar twice.
pub(super) fn repeat_with_block(
	state: &mut State,
	task_id: &str,
	block_id: &str,
	confirmed: bool,
) -> Task<Message> {
	if !state.task_operations.busy.is_empty() {
		return Task::none();
	}
	let hour = day_start_hour(state);
	let Some(block) = event(state, block_id)
		.filter(|block| is_block(block, &state.config.calendar))
		.cloned()
	else {
		return Task::none();
	};
	let Some(task) = event(state, task_id)
		.filter(|task| can_repeat_with(task, &block, hour))
		.cloned()
	else {
		return Task::none();
	};
	let Some(join) = Change::join_block_series(&block) else {
		return Task::none();
	};
	let habit = metadata(&task).habit_id;
	if !confirmed
		&& let Some(habit) = &habit
		&& repeats_on_its_own(state, habit)
	{
		state.timeblocking.pending_join = Some(PendingJoin {
			task: task.id.clone(),
			block: block.id.clone(),
		});
		return Task::none();
	}
	let ended = habit.filter(|_| confirmed);
	let from = calendar::at_clock(membership::planning_day(block.start, hour), hour.min(23), 0);
	let settings = state.config.calendar.clone();
	let order = metadata(&task).order;
	state.task_operations.revision += 1;
	crate::task_operations::begin(state, task.id.clone());
	let key = BusyKey::from(task.id.clone());
	blocking::run(move || {
		// Found before anything is written, so failing to look leaves the
		// habit as it was rather than on the calendar twice.
		let ended = match ended {
			Some(habit) => calendar::habit_repeats_from(&settings, &habit, from)?,
			None => Vec::new(),
		};
		let saved = save(task, &settings, join, order)?;
		for (calendar_id, occurrence) in ended {
			calendar::delete_event_scope(
				&calendar_id,
				&occurrence,
				calendar::SaveScope::CurrentAndFuture,
				false,
			)?;
		}
		Ok(vec![saved])
	})
	.map(move |result| {
		Message::TaskOperations(crate::task_operations::Action::SavedMany(
			key.clone(),
			result,
		))
	})
}

/// Whether the habit has a repeating event of its own on the calendar.
pub fn repeats_on_its_own(state: &State, habit_id: &str) -> bool {
	state.habits.series.iter().any(|series| {
		series.habit_id.as_deref() == Some(habit_id) && !series.recurrence.lines().is_empty()
	})
}

/// Per repeating event of the habit, the occurrence a block on `day` takes
/// the place of: the one that day, or with `future` the first from then on.
fn habit_occurrences<'a>(
	state: &'a State,
	habit_id: &str,
	day: NaiveDate,
	future: bool,
) -> Vec<&'a Event> {
	let mut chosen: Vec<&Event> = Vec::new();
	let mut occurrences: Vec<_> = state
		.calendar
		.events
		.iter()
		.filter(|event| {
			event.details.habit
				&& event.details.recurring_event_id.is_some()
				&& event.details.habit_id.as_deref() == Some(habit_id)
				&& if future {
					event.start.date_naive() >= day
				} else {
					event.start.date_naive() == day
				}
		})
		.collect();
	occurrences.sort_by_key(|event| event.start);
	for event in occurrences {
		if !chosen.iter().any(|other| {
			other.calendar_id == event.calendar_id
				&& other.details.recurring_event_id == event.details.recurring_event_id
		}) {
			chosen.push(event);
		}
	}
	chosen
}

/// Drops a deleted occurrence, and with "this and following" the later ones
/// of its series (with "all", every one), from view. The next sync
/// reconciles the cache.
pub(super) fn forget_occurrences(
	state: &mut State,
	calendar_id: &str,
	id: &str,
	scope: calendar::SaveScope,
) {
	let Some(occurrence) = state
		.calendar
		.events
		.iter()
		.find(|event| event.id == id && event.calendar_id == calendar_id)
		.cloned()
	else {
		return;
	};
	let gone: Vec<String> = state
		.calendar
		.events
		.iter()
		.filter(|event| {
			event.id == id
				|| (scope != calendar::SaveScope::Current
					&& event.calendar_id == calendar_id
					&& event.details.recurring_event_id.is_some()
					&& event.details.recurring_event_id == occurrence.details.recurring_event_id
					&& (scope == calendar::SaveScope::All || event.start >= occurrence.start))
		})
		.map(|event| event.id.clone())
		.collect();
	for id in gone {
		if state.range_view_active() {
			state.calendar.forget_event(&id);
		} else {
			state.calendar.events.retain(|event| event.id != id);
		}
	}
}
