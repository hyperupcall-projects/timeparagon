//! Desktop work sessions, distractions, and Pomodoro coordination.
use crate::app::{Message, State};
use crate::calendar::{self, Event};
use crate::timeblocking::{assigned_all, block_key_of, event};
use chrono::{Local, NaiveDate, TimeZone};
use iced::Task;
use timeparagon_core::task_db::TaskData;
use timeparagon_core::timeblocking::{TaskStatus, block_key, task_key, task_status};

#[derive(Debug, Clone)]
pub enum Action {
	StartWork(String),
	StopWork(String),
	WorkTick,
	/// End the break now and go back to work.
	SkipBreak,
	/// Show or hide the Pomodoro's settings.
	PomodoroMenu(bool),
	/// Start the Pomodoro over on a fresh work interval.
	PomodoroReset,
	/// Lengthen or shorten work (true) or breaks (false) by this many minutes.
	PomodoroMinutes(bool, i32),
	/// Open the editor for the work session at this index in the log.
	EditSession(usize),
	SessionStart(String),
	SessionEnd(String),
	SaveSession,
	CloseSession,
	DeleteSession,
	/// Ask what distracted from the focused block, and for how long.
	OpenDistraction,
	CloseDistraction,
	/// Answer what the distraction was, which moves on to how long it lasted.
	ChooseDistraction(DistractionCause),
	/// Record this many distracted minutes against the focused block, then
	/// open the habit that caused them, if one did.
	AddDistraction(u32),
	/// Take back the focused block's latest distraction.
	UndoDistraction,
	/// The task with this ID, which had no TimeParagon ID, has been given one
	/// to start work under (see [`identify`]). It goes on the loaded task,
	/// and work on it starts.
	Identified(String, Result<TaskData, String>),
}

pub fn update(state: &mut State, action: Action) -> Task<Message> {
	match action {
		Action::WorkTick => {
			let now = crate::clock::utc_now();
			state.work_tracking.work_now = Some(now);
			// Work can also stop elsewhere, as when its task is completed.
			if sync_pomodoro(state, now) {
				return crate::app::queue_save(state);
			}
			return Task::none();
		}
		Action::SkipBreak => {
			let now = crate::clock::utc_now();
			advance_pomodoro(state, now);
			let eligible = eligible_tasks(state);
			state
				.config
				.pomodoro
				.skip_break(&mut state.config.task_work, now, |key| {
					eligible.contains(key)
				});
			state.work_tracking.work_now = Some(now);
			return crate::app::queue_save(state);
		}
		Action::PomodoroMenu(open) => {
			state.work_tracking.pomodoro_menu = open;
			return Task::none();
		}
		Action::PomodoroReset => {
			let now = crate::clock::utc_now();
			advance_pomodoro(state, now);
			state.config.pomodoro.reset();
			// Work under way carries on, on a fresh interval.
			sync_pomodoro(state, now);
			state.work_tracking.pomodoro_menu = false;
			return crate::app::queue_save(state);
		}
		Action::PomodoroMinutes(work, delta) => {
			advance_pomodoro(state, crate::clock::utc_now());
			state.config.pomodoro.change_minutes(work, delta);
			return crate::app::queue_save(state);
		}
		Action::EditSession(index) => {
			let Some(session) = state.config.task_work.sessions.get(index) else {
				return Task::none();
			};
			let start = session.started_at.with_timezone(&Local);
			state.work_tracking.session_date = Some(start.date_naive());
			state.work_tracking.session_start = start.format("%H:%M").to_string();
			state.work_tracking.session_end = session
				.stopped_at
				.map(|end| end.with_timezone(&Local).format("%H:%M").to_string())
				.unwrap_or_default();
			state.work_tracking.session_error = None;
			state.work_tracking.session_edit = Some(index);
			return iced::widget::operation::focus(iced::widget::Id::new("work-session-start"));
		}
		Action::SessionStart(value) => {
			state.work_tracking.session_start = value;
			state.work_tracking.session_error = None;
			return Task::none();
		}
		Action::SessionEnd(value) => {
			state.work_tracking.session_end = value;
			state.work_tracking.session_error = None;
			return Task::none();
		}
		Action::SaveSession => {
			let Some(index) = state.work_tracking.session_edit else {
				return Task::none();
			};
			let Some(day) = state.work_tracking.session_date else {
				return Task::none();
			};
			let Some((sh, sm)) = calendar::parse_clock(state.work_tracking.session_start.trim())
			else {
				state.work_tracking.session_error = Some("Enter a start time as HH:MM".into());
				return Task::none();
			};
			let Some(start) = Local
				.from_local_datetime(&day.and_hms_opt(sh, sm, 0).unwrap())
				.earliest()
			else {
				state.work_tracking.session_error =
					Some("This start time does not exist in your time zone".into());
				return Task::none();
			};
			let end_text = state.work_tracking.session_end.trim();
			let end = if end_text.is_empty() {
				None
			} else {
				let Some((eh, em)) = calendar::parse_clock(end_text) else {
					state.work_tracking.session_error = Some("Enter an end time as HH:MM".into());
					return Task::none();
				};
				let end_day = if (eh, em) <= (sh, sm) {
					match day.succ_opt() {
						Some(day) => day,
						None => return Task::none(),
					}
				} else {
					day
				};
				let Some(end) = Local
					.from_local_datetime(&end_day.and_hms_opt(eh, em, 0).unwrap())
					.earliest()
				else {
					state.work_tracking.session_error =
						Some("This end time does not exist in your time zone".into());
					return Task::none();
				};
				if end <= start {
					state.work_tracking.session_error =
						Some("The session must end after it starts".into());
					return Task::none();
				}
				Some(end)
			};
			let Some(session) = state.config.task_work.sessions.get_mut(index) else {
				state.work_tracking.session_edit = None;
				return Task::none();
			};
			session.started_at = start.with_timezone(&chrono::Utc);
			session.stopped_at = end.map(|end| end.with_timezone(&chrono::Utc));
			state.work_tracking.session_edit = None;
			state.work_tracking.session_error = None;
			state.work_tracking.work_now = Some(crate::clock::utc_now());
			return crate::app::queue_save(state);
		}
		Action::CloseSession => {
			state.work_tracking.session_edit = None;
			state.work_tracking.session_error = None;
			return Task::none();
		}
		Action::DeleteSession => {
			let Some(index) = state.work_tracking.session_edit.take() else {
				return Task::none();
			};
			if index < state.config.task_work.sessions.len() {
				state.config.task_work.sessions.remove(index);
				state.work_tracking.session_error = None;
				state.work_tracking.work_now = Some(crate::clock::utc_now());
				return crate::app::queue_save(state);
			}
			return Task::none();
		}
		Action::OpenDistraction => {
			state.work_tracking.distraction_open = state.timeblocking.focus.is_some();
			state.work_tracking.distraction_cause = None;
			return Task::none();
		}
		Action::CloseDistraction => {
			state.work_tracking.distraction_open = false;
			return Task::none();
		}
		Action::ChooseDistraction(cause) => {
			state.work_tracking.distraction_cause = Some(cause);
			return Task::none();
		}
		Action::AddDistraction(minutes) => {
			state.work_tracking.distraction_open = false;
			let cause = state.work_tracking.distraction_cause.take();
			let Some(key) = focused_block_key(state) else {
				return Task::none();
			};
			state
				.config
				.task_work
				.distractions
				.push(crate::task_work::Distraction::new(
					key,
					minutes,
					crate::clock::utc_now(),
				));
			let saved = crate::app::queue_save(state);
			return match cause {
				Some(DistractionCause::Habit(id)) => {
					Task::batch([saved, crate::habits::open_happened_now(state, id)])
				}
				_ => saved,
			};
		}
		Action::UndoDistraction => {
			let Some(key) = focused_block_key(state) else {
				return Task::none();
			};
			state.config.task_work.undo_distraction(&key);
			return crate::app::queue_save(state);
		}
		Action::StartWork(id) => {
			let now = crate::clock::utc_now();
			advance_pomodoro(state, now);
			let Some(task) = event(state, &id).filter(|e| {
				e.is_task() && !e.completed && !state.task_operations.busy.contains_task(&id)
			}) else {
				return Task::none();
			};
			if task.details.task_data.is_none() {
				return identify(task.clone());
			}
			if state.config.pomodoro.running()
				&& state.config.pomodoro.phase == crate::pomodoro::Phase::Break
			{
				state.config.pomodoro.target = Some(resume_target(state, task, now));
				return crate::app::queue_save(state);
			}
			let block = block_key_of(state, task);
			state
				.config
				.task_work
				.start(task_key(task), task.title.clone(), block, now);
			state.config.pomodoro.target = state.config.task_work.active().cloned();
			sync_pomodoro(state, now);
			state.work_tracking.work_now = Some(now);
			return crate::app::queue_save(state);
		}
		Action::StopWork(id) => {
			let now = crate::clock::utc_now();
			advance_pomodoro(state, now);
			if let Some(task) = event(state, &id) {
				let key = task_key(task);
				state.config.task_work.stop(&key, now);
				if state
					.config
					.pomodoro
					.target
					.as_ref()
					.is_some_and(|target| target.task_key == key)
				{
					state.config.pomodoro.target = None;
				}
				sync_pomodoro(state, now);
				state.work_tracking.work_now = Some(now);
				return crate::app::queue_save(state);
			}
			return Task::none();
		}
		Action::Identified(id, Ok(data)) => {
			let loaded = state
				.calendar
				.events
				.iter_mut()
				.chain(state.calendar.detail_event.iter_mut())
				.chain(
					state
						.inbox
						.draft
						.as_mut()
						.and_then(|draft| draft.event.as_mut()),
				)
				.filter(|event| event.id == id);
			for task in loaded {
				task.details.task_data.get_or_insert_with(|| data.clone());
			}
			// Only once the task has its ID, so a task that has gone in the
			// meantime is not sent to get one again.
			if event(state, &id).is_some_and(|task| task.details.task_data.is_some()) {
				return update(state, Action::StartWork(id));
			}
			return Task::none();
		}
		Action::Identified(_, Err(error)) => {
			log::warn!("could not give the task an ID to record work against: {error}");
			state.calendar.error = Some(error);
			return Task::none();
		}
	}
}

/// Work is recorded against a task's TimeParagon ID, which stays the same
/// when the task moves, where its Google identity does not. A Google Task
/// that has no ID yet is given one first, off the interface thread.
fn identify(task: Event) -> Task<Message> {
	let id = task.id.clone();
	crate::blocking::run(move || crate::task_db::open()?.import(&task))
		.map(move |result| Action::Identified(id.clone(), result).into())
}

fn focused_block_key(state: &State) -> Option<String> {
	let id = state.timeblocking.focus.as_deref()?;
	state.calendar.event(id).map(block_key)
}

/// Tasks that can still be worked on, by their work log key.
fn eligible_tasks(state: &State) -> std::collections::HashSet<String> {
	state
		.calendar
		.events
		.iter()
		.filter(|e| e.is_task() && task_status(e) == TaskStatus::Active)
		.map(task_key)
		.collect()
}

pub(crate) fn advance_pomodoro(state: &mut State, now: chrono::DateTime<chrono::Utc>) -> bool {
	let eligible = eligible_tasks(state);
	state
		.config
		.pomodoro
		.advance(&mut state.config.task_work, now, |key| {
			eligible.contains(key)
		})
}

/// Bring the clock up to `now`, then keep it in step with work: a work
/// interval runs exactly while a task is being worked on, and work started
/// during a break ends the break. Whether anything worth saving changed.
pub(crate) fn sync_pomodoro(state: &mut State, now: chrono::DateTime<chrono::Utc>) -> bool {
	let mut changed = advance_pomodoro(state, now);
	let working = state.config.task_work.active().is_some();
	let timer = &mut state.config.pomodoro;
	let on_break = timer.phase == crate::pomodoro::Phase::Break;
	if working && (!timer.running() || on_break) {
		if on_break {
			timer.running_since = None;
		}
		timer.start(now);
		changed = true;
	} else if !working && timer.running() && !on_break {
		timer.pause(now);
		changed = true;
	}
	changed
}

/// What the Pomodoro should start next: a marker, never an active work session.
fn resume_target(
	state: &State,
	task: &Event,
	now: chrono::DateTime<chrono::Utc>,
) -> crate::task_work::Session {
	crate::task_work::Session {
		id: String::new(),
		task_key: task_key(task),
		task_title: task.title.clone(),
		block_key: block_key_of(state, task),
		started_at: now,
		stopped_at: Some(now),
	}
}

/// The task a block is on: the one running, else the one the Pomodoro will
/// resume, else the first still to do.
pub fn current_task<'a>(state: &'a State, block: &Event) -> Option<&'a Event> {
	let open: Vec<_> = assigned_all(state, block)
		.into_iter()
		.filter(|task| task_status(task) == TaskStatus::Active)
		.collect();
	let find = |key: &str| open.iter().copied().find(|task| task_key(task) == key);
	state
		.config
		.task_work
		.active()
		.and_then(|session| find(&session.task_key))
		.or_else(|| {
			let target = state.config.pomodoro.target.as_ref()?;
			find(&target.task_key)
		})
		.or_else(|| open.first().copied())
}

#[derive(Debug, Default, Clone)]
pub struct Workspace {
	pub work_now: Option<chrono::DateTime<chrono::Utc>>,
	/// The work session open in the editor, as an index into the work log.
	pub session_edit: Option<usize>,
	/// The day the edited session started, so its times can be parsed back.
	pub session_date: Option<NaiveDate>,
	/// The start and end being edited, as local `HH:MM`.
	pub session_start: String,
	pub session_end: String,
	pub session_error: Option<String>,
	/// The questions about a distraction are open.
	pub distraction_open: bool,
	/// What the open distraction was, once that has been answered.
	pub distraction_cause: Option<DistractionCause>,
	/// The Pomodoro's settings are open.
	pub pomodoro_menu: bool,
}

/// The answer to what a distraction was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DistractionCause {
	/// One of the distraction habits, by id.
	Habit(String),
	/// Something no distraction habit covers.
	Other,
}

impl From<Action> for Message {
	fn from(action: Action) -> Self {
		Self::WorkTracking(action)
	}
}
