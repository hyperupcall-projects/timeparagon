//! Writes to Google, sent as soon as they are made.
//!
//! An edit is recorded locally first (the item's wanted state in
//! `google_entities`, marked as sending) so the interface can show it, greyed
//! out and locked, straight away. A worker thread then sends it to Google.
//! Success clears the mark; failure drops the local copy so the item falls
//! back to what Google has. Nothing is retried and nothing waits in a queue:
//! every write is logged (see [`log_since`]) instead.
use super::*;
use crate::{config::CalendarSettings, task_db, task_edit};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use std::{
	collections::HashMap,
	path::{Path, PathBuf},
	sync::{
		Mutex, OnceLock,
		atomic::{AtomicU64, Ordering},
		mpsc,
	},
};

mod resolve;

#[derive(Clone, Serialize, Deserialize)]
pub enum Job {
	Edit {
		original: Box<Event>,
		draft: EditDraft,
		scope: SaveScope,
		description: String,
		color: Option<String>,
	},
	Time {
		calendar: String,
		id: String,
		start: DateTime<Local>,
		end: DateTime<Local>,
		notify: bool,
	},
	Location {
		calendar: String,
		id: String,
		location: String,
	},
	Status {
		task: Event,
		status: crate::timeblocking::TaskStatus,
	},
	TaskEdit {
		task: Event,
		change: task_edit::Change,
		order: i64,
		/// The event a task leaving Google Tasks becomes, named when the
		/// edit was recorded: the one shown since, so the one Google gets.
		#[serde(default)]
		scheduled_as: Option<String>,
	},
	Delete {
		calendar: String,
		id: String,
		scope: SaveScope,
		notify: bool,
		/// The block as shown, when the tasks planned in the occurrences
		/// deleted go too rather than being taken out of the block.
		#[serde(default)]
		with_tasks: Option<Box<Event>>,
	},
	DeleteTask {
		task: Event,
		calendar: Option<String>,
	},
	Create {
		id: String,
		calendar: String,
		title: String,
		description: String,
		color: Option<String>,
		start: DateTime<Local>,
		end: DateTime<Local>,
		recurrence: Vec<String>,
		projects: Vec<u64>,
		// Jobs queued before labels were sent have none.
		#[serde(default)]
		labels: Vec<String>,
		all_day: bool,
		/// The key shared with the other half of an All-day combined pair.
		#[serde(default)]
		pair: Option<String>,
		options: Option<event_options::EventOptions>,
		meeting: Option<meeting::Form>,
	},
	Sleep {
		event: Event,
		new: bool,
	},
	HabitCompleted {
		event: Event,
	},
	Reply {
		/// The occurrence or one-off answered, as it will show once answered.
		event: Event,
		email: String,
		response: meeting::Response,
		/// The series answered along with it: its master is what is sent,
		/// and its occurrences are fetched again once Google takes the
		/// answer, as the answer only holds the master. Replies queued
		/// before series could be answered have none.
		#[serde(default)]
		series: Option<String>,
	},
	CreateHabit {
		id: String,
		draft: EditDraft,
		color: Option<String>,
		habit: String,
	},
	CreateCalendarTask {
		task: Box<Event>,
	},
	CreateTask {
		task: Box<Event>,
		notes: String,
		due: Option<NaiveDate>,
		metadata: Option<crate::timeblocking::Metadata>,
	},
}
/// A write that has been recorded locally and is on its way to Google.
#[derive(Clone)]
struct Write {
	/// `google_entities.id` of the item it changes.
	entity: String,
	/// What it does, for the log: "Edit task Title “Buy milk”".
	label: String,
	job: Job,
	/// Told Google's answer, for a caller waiting on it (see [`submit_and_wait`]).
	done: Option<mpsc::Sender<Result<(), String>>>,
}

/// What a delete on its way to Google takes away besides the item it names,
/// so everything it deletes is shown deleting (locked, as an edit on its way
/// is) and leaves together once Google confirms it. Kept per
/// `google_entities` row in the local-only document [`DELETES`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Deleting {
	/// An event deleted with `scope`: with "this and following" or "all",
	/// the other occurrences of its series that go too. `block` is the block
	/// as shown when the tasks planned in the occurrences deleted go too.
	Event {
		scope: SaveScope,
		block: Option<Box<Event>>,
	},
	/// A task, which can also show on the list it was moved from.
	Task,
}

/// The `documents` key holding each pending delete's [`Deleting`], by
/// `google_entities` row. Not shared with other devices.
const DELETES: &str = task_db::keys::GOOGLE_DELETES;

/// How long after Google confirmed a delete the other items it took along
/// are still kept out of view. A fetch made since shows them gone anyway;
/// this only covers the moment before one has.
const DELETE_SETTLING: chrono::Duration = chrono::Duration::minutes(2);

impl Deleting {
	fn of(job: &Job) -> Option<Self> {
		match job {
			Job::Delete {
				scope, with_tasks, ..
			} => Some(Self::Event {
				scope: *scope,
				block: with_tasks.clone(),
			}),
			Job::DeleteTask { .. } => Some(Self::Task),
			_ => None,
		}
	}

	/// Whether deleting the item `id` on `calendar` this way also deletes
	/// `event`, another item.
	fn takes(&self, calendar: &str, id: &str, event: &Event, day_start_hour: u32) -> bool {
		match self {
			Self::Task => event.id == id,
			Self::Event { scope, block } => {
				let target = block
					.as_deref()
					.cloned()
					.unwrap_or_else(|| deleted_block(calendar, id));
				occurrence_in_scope(event, &target, *scope)
					|| (block.is_some() && task_in_scope(event, &target, *scope, day_start_hour))
			}
		}
	}
}

/// Whether deleting or editing `target` with `scope` takes `event` along as
/// another occurrence of its series, as [`api::delete_event_scope`] does.
fn occurrence_in_scope(event: &Event, target: &Event, scope: SaveScope) -> bool {
	if scope == SaveScope::Current || event.calendar_id != target.calendar_id {
		return false;
	}
	// Something that is not an occurrence, such as a habit's series deleted
	// by its master, goes whole.
	let (series, from) = match &target.details.recurring_event_id {
		Some(series) => (
			series.as_str(),
			(scope == SaveScope::CurrentAndFuture)
				.then(|| crate::timeblocking::membership::original_start(target)),
		),
		None => (target.id.as_str(), None),
	};
	let on_series =
		event.details.recurring_event_id.as_deref() == Some(series) || event.id == series;
	on_series
		&& from.is_none_or(|from| crate::timeblocking::membership::original_start(event) >= from)
}

/// Whether deleting the block `block` with `scope`, tasks included, deletes
/// the task `event`, or editing it moves the task along: a one-off in an
/// occurrence in scope, or an occurrence of a task repeating with the block
/// on a day in scope (see `send::delete_followers`).
fn task_in_scope(event: &Event, block: &Event, scope: SaveScope, day_start_hour: u32) -> bool {
	use crate::timeblocking::membership::{deleted_with, original_start, planning_day};
	if !event.is_task() {
		return false;
	}
	if !crate::timeblocking::is_follower(event) {
		return deleted_with(event, block, scope, day_start_hour);
	}
	let Some(series) = &block.details.recurring_event_id else {
		return false;
	};
	let name = format!("{}/{series}", block.calendar_id);
	if crate::timeblocking::metadata(event).block_series.as_deref() != Some(name.as_str()) {
		return false;
	}
	let day = |e: &Event| planning_day(original_start(e), day_start_hour);
	match scope {
		SaveScope::All => true,
		SaveScope::CurrentAndFuture => day(event) >= day(block),
		SaveScope::Current => day(event) == day(block),
	}
}

/// Every pending delete's [`Deleting`], by `google_entities` row.
fn read_deletes(tx: &rusqlite::Connection) -> Result<HashMap<String, Deleting>, String> {
	read_records(tx, DELETES)
}

/// The records kept by `google_entities` row in the document `key`.
fn read_records<T: serde::de::DeserializeOwned>(
	tx: &rusqlite::Connection,
	key: &str,
) -> Result<HashMap<String, T>, String> {
	let json: Option<String> = tx
		.query_row("SELECT value FROM device_state WHERE key=?1", [key], |r| {
			r.get(0)
		})
		.optional()
		.map_err(|e| e.to_string())?;
	// An unreadable record only costs the other items' locked look.
	Ok(json
		.and_then(|json| serde_json::from_str(&json).ok())
		.unwrap_or_default())
}

fn write_records<T: Serialize>(
	tx: &rusqlite::Connection,
	key: &str,
	records: &HashMap<String, T>,
) -> Result<(), String> {
	let json = serde_json::to_string(records).map_err(|e| e.to_string())?;
	tx.execute(
        "INSERT INTO device_state(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, json],
    )
    .map_err(|e| e.to_string())?;
	Ok(())
}

/// Records how the write to row `entity` deletes (`None`: it does not), and
/// forgets the records of rows that are gone or long confirmed.
fn write_delete(
	tx: &rusqlite::Connection,
	entity: &str,
	deleting: Option<Deleting>,
) -> Result<(), String> {
	let mut deletes = read_deletes(tx)?;
	let had = !deletes.is_empty();
	match deleting {
		Some(deleting) => {
			deletes.insert(entity.to_owned(), deleting);
		}
		None => {
			deletes.remove(entity);
		}
	}
	if deletes.is_empty() && !had {
		return Ok(());
	}
	// Compared as instants: rows confirmed by older builds carry a local
	// offset, and text only orders times written in the same one.
	let settled = (crate::clock::utc_now() - DELETE_SETTLING).to_rfc3339();
	let mut live = HashMap::new();
	for (key, deleting) in deletes {
		let current = tx
            .query_row(
                "SELECT 1 FROM google_entities WHERE calendar_id=?1 AND event_id=?2 AND event IS NULL AND (sending_since IS NOT NULL OR julianday(acknowledged_at) > julianday(?3))",
                params![columns(&key).0, columns(&key).1, settled],
                |_| Ok(()),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .is_some();
		if current || key == entity {
			live.insert(key, deleting);
		}
	}
	write_records(tx, DELETES, &live)
}

/// An edit to "this and following" or "all" occurrences of a series, which
/// changes occurrences besides the one it names: those, and the tasks
/// planned in them when the series is a time block's, are shown locked with
/// it until Google's copy of the changed series is back (see
/// [`settle_series`]). Kept per `google_entities` row in the local-only
/// document [`SERIES_EDITS`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct SeriesEdit {
	scope: SaveScope,
	/// The occurrence edited, as it was before the edit.
	original: Box<Event>,
}

/// The `documents` key holding each pending series edit's [`SeriesEdit`],
/// by `google_entities` row. Not shared with other devices. Its counter
/// counts towards the overlay's (see [`crate::local_changes`]), so settling
/// an edit unlocks what it locked.
pub const SERIES_EDITS: &str = task_db::keys::GOOGLE_SERIES_EDITS;

/// How long after Google confirmed a series edit what it changed may stay
/// locked, should the process that sent it stop before settling it.
const SERIES_SETTLING: chrono::Duration = chrono::Duration::minutes(2);

impl SeriesEdit {
	fn of(job: &Job) -> Option<Self> {
		match job {
			Job::Edit {
				original, scope, ..
			} if *scope != SaveScope::Current && original.is_recurring() => Some(Self {
				scope: *scope,
				original: original.clone(),
			}),
			// An answer for a whole series locks every occurrence, which
			// keeps its old answer until Google's copy of the series is back.
			Job::Reply {
				event,
				series: Some(_),
				..
			} if event.is_recurring() => Some(Self {
				scope: SaveScope::All,
				original: Box::new(event.clone()),
			}),
			_ => None,
		}
	}

	/// Whether the edit changes `event` too: another occurrence in its
	/// scope, or a task planned in one of those.
	fn takes(&self, event: &Event, day_start_hour: u32) -> bool {
		occurrence_in_scope(event, &self.original, self.scope)
			|| task_in_scope(event, &self.original, self.scope, day_start_hour)
	}
}

/// Records the series edit the write to row `entity` makes, and forgets the
/// records of rows that are gone or long confirmed.
fn write_series_edit(
	tx: &rusqlite::Connection,
	entity: &str,
	edit: SeriesEdit,
) -> Result<(), String> {
	let mut edits: HashMap<String, SeriesEdit> = read_records(tx, SERIES_EDITS)?;
	let settled = (crate::clock::utc_now() - SERIES_SETTLING).to_rfc3339();
	let mut live = HashMap::new();
	for (key, edit) in edits.drain() {
		let current = tx
            .query_row(
                "SELECT 1 FROM google_entities WHERE calendar_id=?1 AND event_id=?2 AND (sending_since IS NOT NULL OR julianday(acknowledged_at) > julianday(?3))",
                params![columns(&key).0, columns(&key).1, settled],
                |_| Ok(()),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .is_some();
		if current {
			live.insert(key, edit);
		}
	}
	live.insert(entity.to_owned(), edit);
	write_records(tx, SERIES_EDITS, &live)
}

/// Unlocks what the series edit to row `entity` locked, once Google's copy
/// of the series is back and every write for the row has been answered.
/// Called after each write is sent; a no-op for rows without a series edit.
fn settle_series(path: &Path, entity: &str) -> Result<(), String> {
	if in_flight(path, entity) {
		return Ok(());
	}
	let mut db = task_db::Database::open(path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|e| e.to_string())?;
	let mut edits: HashMap<String, SeriesEdit> = read_records(&tx, SERIES_EDITS)?;
	if edits.remove(entity).is_none() {
		return Ok(());
	}
	write_records(&tx, SERIES_EDITS, &edits)?;
	tx.commit().map_err(|e| e.to_string())
}

/// One write the log mentions: being sent, saved, or refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
	/// Increases with every entry, so a reader can ask for what is new.
	pub sequence: u64,
	pub at: DateTime<Local>,
	pub text: String,
	pub failed: bool,
}

static LOG: Mutex<Vec<LogEntry>> = Mutex::new(Vec::new());
static LOG_SEQUENCE: AtomicU64 = AtomicU64::new(0);
/// How many entries [`LOG`] keeps.
const LOG_LIMIT: usize = 200;

/// Log entries written after `sequence`, oldest first.
pub fn log_since(sequence: u64) -> Vec<LogEntry> {
	LOG.lock()
		.map(|log| {
			log.iter()
				.filter(|entry| entry.sequence > sequence)
				.cloned()
				.collect()
		})
		.unwrap_or_default()
}

fn log_write(text: String, failed: bool) {
	if failed {
		log::warn!("Google: {text}");
	} else {
		log::info!("Google: {text}");
	}
	if let Ok(mut log) = LOG.lock() {
		log.push(LogEntry {
			sequence: LOG_SEQUENCE.fetch_add(1, Ordering::Relaxed) + 1,
			at: crate::clock::now(),
			text,
			failed,
		});
		let excess = log.len().saturating_sub(LOG_LIMIT);
		log.drain(..excess);
	}
}

/// Writes recorded by this process and not yet answered, per database and
/// item. An item's mark is only cleared when its last write is answered.
static IN_FLIGHT: Mutex<Option<HashMap<(PathBuf, String), usize>>> = Mutex::new(None);

fn begin(path: &Path, entity: &str) {
	if let Ok(mut map) = IN_FLIGHT.lock() {
		*map.get_or_insert_with(HashMap::new)
			.entry((path.to_owned(), entity.to_owned()))
			.or_default() += 1;
	}
}

/// Counts one write for `entity` as answered. True when it was the last.
fn end(path: &Path, entity: &str) -> bool {
	let Ok(mut map) = IN_FLIGHT.lock() else {
		return true;
	};
	let map = map.get_or_insert_with(HashMap::new);
	let key = (path.to_owned(), entity.to_owned());
	match map.get_mut(&key) {
		Some(count) if *count > 1 => {
			*count -= 1;
			false
		}
		_ => {
			map.remove(&key);
			true
		}
	}
}

/// Whether a write for `entity` is still waiting on Google.
fn in_flight(path: &Path, entity: &str) -> bool {
	IN_FLIGHT.lock().is_ok_and(|map| {
		map.as_ref()
			.is_some_and(|map| map.contains_key(&(path.to_owned(), entity.to_owned())))
	})
}

/// How many writes this process is still waiting on Google for.
pub fn sending() -> usize {
	IN_FLIGHT
		.lock()
		.ok()
		.and_then(|map| map.as_ref().map(|map| map.values().sum()))
		.unwrap_or(0)
}

/// A write still marked as sending after this long was cut off (the process
/// that sent it quit or crashed). Its item is unlocked and falls back to what
/// Google has.
const STALE_SENDING: chrono::Duration = chrono::Duration::minutes(10);

fn stale_cutoff() -> String {
	(crate::clock::utc_now() - STALE_SENDING).to_rfc3339()
}

/// Forgets local copies whose write was cut off before Google answered.
fn release_stale(tx: &rusqlite::Connection) -> rusqlite::Result<usize> {
	tx.execute(
		"DELETE FROM google_entities WHERE sending_since IS NOT NULL AND sending_since < ?1",
		[stale_cutoff()],
	)
}

pub fn new_id() -> Result<String, String> {
	let mut b = [0u8; 16];
	getrandom::fill(&mut b).map_err(|e| e.to_string())?;
	Ok(b.iter().map(|v| format!("{v:02x}")).collect())
}
/// An item's identity in memory: the calendar and ID its `google_entities`
/// row is keyed by, joined. It names writes and keys the local-only
/// documents [`DELETES`] and [`SERIES_EDITS`]; [`columns`] splits it for SQL.
fn key(calendar: &str, id: &str) -> String {
	format!("{calendar}\n{id}")
}

/// The `(calendar_id, event_id)` of an identity from [`key`].
fn columns(entity: &str) -> (&str, &str) {
	entity.split_once('\n').unwrap_or((entity, ""))
}

/// Shows `event` (or, for `None`, the item's removal) locally at once, locked
/// until Google answers, and sends `job` to Google in the background.
pub fn submit(job: Job, event: Option<&Event>, calendar: &str, id: &str) -> Result<(), String> {
	let path = task_db::path().ok_or("Cannot locate database")?;
	let writes = record_in(&path, job, event, calendar, id)?;
	dispatch(&path, writes)
}

/// [`submit`], then waits for Google's answer to the write itself (not to
/// the edits it brings along), for a caller with nothing to show until then.
/// Blocking: call it from a worker thread.
pub fn submit_and_wait(
	job: Job,
	event: Option<&Event>,
	calendar: &str,
	id: &str,
) -> Result<(), String> {
	let path = task_db::path().ok_or("Cannot locate database")?;
	let mut writes = record_in(&path, job, event, calendar, id)?;
	let (sender, answer) = mpsc::channel();
	writes[0].done = Some(sender);
	dispatch(&path, writes)?;
	answer
		.recv()
		.map_err(|_| "The Google worker stopped before answering".to_owned())?
}

fn dispatch(path: &Path, writes: Vec<Write>) -> Result<(), String> {
	for write in writes {
		log_write(format!("Saving to Google: {}", write.label), false);
		// Test runs keep everything local: nothing may reach Google.
		if crate::config::isolated() {
			let entity = write.entity.clone();
			send_in(path, write, |_| Ok(None))?;
			settle_series(path, &entity)?;
		} else {
			worker(path).send(Work::Write(Box::new(write)));
		}
	}
	Ok(())
}

/// What the worker thread is asked to do.
enum Work {
	Write(Box<Write>),
	/// Bring time blocks back in step with Google once the writes are sent.
	Reconcile,
}

/// The thread that sends this process's writes, one at a time and in the
/// order they were made, so an edit cannot overtake its item's creation.
/// Once it has sent everything it was given, and a write touched the app's
/// calendar or a sync asked for it, it brings time blocks back in step (see
/// [`crate::timeblocking::reconcile`]).
struct Worker(Mutex<mpsc::Sender<Work>>);

impl Worker {
	fn send(&self, work: Work) {
		let sent = self.0.lock().is_ok_and(|sender| sender.send(work).is_ok());
		if !sent {
			log_write("Could not hand a write to the Google worker".into(), true);
		}
	}
}

/// Where a caller waiting on a write is told Google's answer.
type Answer = mpsc::Sender<Result<(), String>>;

/// For an answer to a whole series, takes the caller's wait out of `write`,
/// handing back where its answer will arrive instead: Google's reply holds
/// only the series' master, so the caller is told only once the occurrences
/// are fetched again and unlocked, and shows the answer on all of them at once.
fn deferred_answer(write: &mut Write) -> Option<(Answer, mpsc::Receiver<Result<(), String>>)> {
	if !matches!(
		write.job,
		Job::Reply {
			series: Some(_),
			..
		}
	) {
		return None;
	}
	let done = write.done.take()?;
	let (sender, answer) = mpsc::channel();
	write.done = Some(sender);
	Some((done, answer))
}

fn worker(path: &Path) -> &'static Worker {
	static WORKER: OnceLock<Worker> = OnceLock::new();
	WORKER.get_or_init(|| {
		let (sender, receiver) = mpsc::channel::<Work>();
		let path = path.to_owned();
		std::thread::spawn(move || {
			let mut stale = false;
			// Rows whose series edits are settled once this batch is done.
			let mut settling: Vec<String> = Vec::new();
			// Callers told Google's answer only once the series their write
			// changed is back and unlocked (see `deferred_answer`).
			let mut deferred: Vec<(Answer, Result<(), String>)> = Vec::new();
			while let Ok(mut work) = receiver.recv() {
				loop {
					match work {
						Work::Write(mut write) => {
							let waiting = deferred_answer(&mut write);
							let app = crate::config::Config::load().calendar.app_calendar;
							stale |= touches_blocks(&write.job, app.as_deref());
							let entity = write.entity.clone();
							if !settling.contains(&entity) {
								settling.push(entity.clone());
							}
							super::series::take_noted();
							let local_id = columns(&write.entity).1.to_owned();
							let result = send_in(&path, *write, |job| {
								let settings = crate::config::Config::load().calendar;
								execute(
									&GoogleClient::from_settings(&settings),
									&settings,
									job,
									&local_id,
								)
							});
							if let Err(error) = result {
								log_write(
									format!("Could not record a Google answer: {error}"),
									true,
								);
							}
							// A write that changed a whole series has been
							// acknowledged by now, so a fetch from here on
							// shows it on every day.
							super::series::refresh(&path, &entity, super::series::take_noted());
							if let Some((done, answer)) = waiting {
								let answer = answer.try_recv().unwrap_or_else(|_| {
									Err("The Google worker stopped before answering".into())
								});
								deferred.push((done, answer));
							}
						}
						Work::Reconcile => stale = true,
					}
					match receiver.try_recv() {
						Ok(next) => work = next,
						Err(_) => break,
					}
				}
				if std::mem::take(&mut stale) {
					reconcile_blocks(&path);
				}
				// Only now are the series these writes changed back from
				// Google, along with the tasks repeating with a block moved
				// with it (by the reconcile above), so what they locked is
				// unlocked showing what they should.
				for entity in settling.drain(..) {
					if let Err(error) = settle_series(&path, &entity) {
						log::warn!("could not unlock a series edit: {error}");
					}
				}
				for (done, answer) in deferred.drain(..) {
					// The caller may have stopped waiting; nothing is lost.
					let _ = done.send(answer);
				}
			}
		});
		Worker(Mutex::new(sender))
	})
}

/// Whether a write can leave time blocks out of step: anything on the app's
/// calendar (`app`), where blocks and the tasks repeating with them live,
/// and any task edit.
fn touches_blocks(job: &Job, app: Option<&str>) -> bool {
	let on_app = |calendar: &str| app == Some(calendar);
	match job {
		Job::Edit { original, .. } => on_app(&original.calendar_id),
		Job::Time { calendar, .. }
		| Job::Delete { calendar, .. }
		| Job::Create { calendar, .. } => on_app(calendar),
		Job::TaskEdit { .. } | Job::CreateCalendarTask { .. } | Job::DeleteTask { .. } => true,
		Job::Location { .. }
		| Job::Status { .. }
		| Job::Sleep { .. }
		| Job::HabitCompleted { .. }
		| Job::Reply { .. }
		| Job::CreateHabit { .. }
		| Job::CreateTask { .. } => false,
	}
}

/// How far ahead time blocks are kept in step. Further days are put right
/// once they come this close.
const RECONCILE_DAYS: i64 = 56;

/// When a sync last asked for time blocks to be brought in step, so a fast
/// sync interval does not reconcile every time.
static LAST_REQUEST: Mutex<Option<DateTime<Local>>> = Mutex::new(None);

/// Asks the worker to bring time blocks back in step with Google, as after a
/// sync, which may have brought changes made elsewhere. At most every few
/// minutes; writes from this app always do it.
pub fn request_reconcile() {
	if crate::config::isolated() {
		return;
	}
	let now = crate::clock::now();
	{
		let Ok(mut last) = LAST_REQUEST.lock() else {
			return;
		};
		if last.is_some_and(|last| now - last < chrono::Duration::minutes(5)) {
			return;
		}
		*last = Some(now);
	}
	if let Some(path) = task_db::path() {
		worker(&path).send(Work::Reconcile);
	}
}

/// Brings the app calendar's time blocks back in step with Google from
/// today on, then fetches the series it changed again for the caches.
/// Failure only means waiting for the next try, so it is logged.
fn reconcile_blocks(path: &Path) {
	let settings = crate::config::Config::load().calendar;
	let Some(calendar) = settings.app_calendar.clone() else {
		return;
	};
	let hour = settings.day_start_hour();
	let today = day_at(crate::clock::now(), hour);
	let first = at_clock(today, hour, 0);
	let last = first + chrono::Duration::days(RECONCILE_DAYS);
	let token = match GoogleClient::from_settings(&settings).access_token() {
		Ok(token) => token,
		Err(error) => {
			log::warn!("time blocks not reconciled: {error}");
			return;
		}
	};
	let mut remote = api::block_sync::GoogleRemote::new(token, &settings, &calendar);
	let result =
		crate::timeblocking::reconcile::reconcile(&mut remote, &calendar, first, last, hour, today);
	match result {
		Ok(fixes) if fixes.is_empty() => {}
		Ok(fixes) => log_write(
			format!("Kept {} time block change(s) in step", fixes.len()),
			false,
		),
		Err(error) => log_write(format!("Could not keep time blocks in step: {error}"), true),
	}
	let changed: Vec<super::series::SeriesRef> = remote
		.changed
		.iter()
		.map(|id| super::series::SeriesRef {
			calendar: calendar.clone(),
			id: id.clone(),
			calendars: vec![calendar.clone()],
		})
		.collect();
	super::series::refresh(path, "", changed);
}

/// Records the wanted state locally, marked as sending, in one transaction,
/// and returns the writes that carry it to Google.
fn record_in(
	path: &Path,
	job: Job,
	event: Option<&Event>,
	calendar: &str,
	id: &str,
) -> Result<Vec<Write>, String> {
	let mut db = task_db::Database::open(path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|e| e.to_string())?;
	let mut writes = vec![record_tx(&tx, job.clone(), event, calendar, id)?];
	if let Job::Delete {
		calendar,
		id,
		scope,
		with_tasks,
		..
	} = &job
	{
		// Removing a container releases its children; deleting the container
		// and recording all child edits is one local transaction. Which tasks
		// are its one-offs is decided as everywhere else, so one placed
		// before its series was retimed still counts. Tasks repeating with
		// it are not released: the reconciler deletes that day of them.
		let block = with_tasks
			.as_deref()
			.cloned()
			.unwrap_or_else(|| deleted_block(calendar, id));
		let hour = crate::config::Config::load().calendar.day_start_hour();
		let children = super::repository::events(&tx, None)?;

		if with_tasks.is_some() {
			// The one-offs in every occurrence deleted go with them. Tasks
			// repeating with the block are their own series, which sending
			// the delete ends (see `send::delete_followers`).
			for task in children.iter().filter(|child| {
				!crate::timeblocking::is_follower(child)
					&& crate::timeblocking::membership::deleted_with(child, &block, *scope, hour)
			}) {
				writes.push(record_tx(
					&tx,
					Job::DeleteTask {
						task: task.clone(),
						calendar: None,
					},
					None,
					&task.calendar_id,
					&task.id,
				)?);
			}
		}
		for original in children.into_iter().filter(|child| {
			with_tasks.is_none()
				&& !crate::timeblocking::is_follower(child)
				&& crate::timeblocking::in_block(child, &block, hour)
		}) {
			let mut released = original.clone();
			let data = released
				.details
				.task_data
				.as_mut()
				.ok_or("Assigned task has no metadata")?;
			data.metadata.block = None;
			data.metadata.repeat_source = None;
			released.all_day = true;
			released.start = at_clock(original.start.date_naive(), 0, 0);
			released.end = released.start + chrono::Duration::days(1);
			writes.push(record_tx(
				&tx,
				Job::TaskEdit {
					task: original.clone(),
					change: task_edit::Change::Unassign,
					order: 0,
					scheduled_as: None,
				},
				Some(&released),
				&original.calendar_id,
				&original.id,
			)?);
		}
	}
	tx.commit().map_err(|e| e.to_string())?;
	for write in &writes {
		begin(path, &write.entity);
	}
	Ok(writes)
}

/// Enough of a deleted event, known only by its ID, to tell which tasks
/// were in it: for an occurrence, its series and original start, which its
/// ID holds.
fn deleted_block(calendar: &str, id: &str) -> Event {
	let instance = crate::timeblocking::membership::parse_instance_id(id);
	let start = instance.map_or_else(crate::clock::now, |(_, start)| start);
	Event {
		id: id.to_owned(),
		calendar_id: calendar.to_owned(),
		title: String::new(),
		start,
		end: start,
		all_day: false,
		color: colors::DEFAULT_EVENT,
		completed: false,
		details: Details {
			recurring_event_id: instance.map(|(series, _)| series.to_owned()),
			original_start: instance.map(|(_, start)| start),
			..Default::default()
		},
	}
}

/// What a job does, as the log says it.
fn describe(job: &Job, event: Option<&Event>) -> String {
	let kind = match job {
		Job::Edit { .. } => "Edit event",
		Job::Time { .. } => "Change time",
		Job::Location { .. } => "Change location",
		Job::Status { .. } => "Task status",
		Job::TaskEdit { .. } => "Edit task",
		Job::Delete { .. } => "Delete event",
		Job::DeleteTask { .. } => "Delete task",
		Job::Create { .. } => "Create event",
		Job::CreateTask { .. } | Job::CreateCalendarTask { .. } => "Create task",
		Job::Sleep { .. } => "Save sleep",
		Job::HabitCompleted { .. } => "Habit completion",
		Job::Reply { .. } => "Reply to invitation",
		Job::CreateHabit { .. } => "Create habit",
	};
	let lane = match job {
		Job::TaskEdit { change, .. } => serde_json::to_value(change)
			.ok()
			.and_then(|value| {
				value
					.as_object()
					.and_then(|o| o.keys().next().cloned())
					.or_else(|| value.as_str().map(str::to_owned))
			})
			.unwrap_or_default(),
		Job::Edit { scope, .. } => format!("{scope:?}"),
		_ => String::new(),
	};
	let title = match job {
		Job::DeleteTask { task, .. } | Job::Status { task, .. } => Some(task.title.as_str()),
		Job::Create { title, .. } => Some(title.as_str()),
		_ => event.map(|event| event.title.as_str()),
	}
	.filter(|title| !title.trim().is_empty());
	let mut label = format!("{kind} {lane}").trim().to_owned();
	if let Some(title) = title {
		label.push_str(&format!(" “{}”", title.trim()));
	}
	label
}

fn record_tx(
	tx: &rusqlite::Connection,
	job: Job,
	event: Option<&Event>,
	calendar: &str,
	id: &str,
) -> Result<Write, String> {
	let mut entity = key(calendar, id);
	let label = describe(&job, event);
	let saved = event
		.map(serde_json::to_string)
		.transpose()
		.map_err(|e| e.to_string())?;
	if let Some(existing) = tx
        .query_row(
            "SELECT calendar_id,event_id FROM google_entities WHERE json_extract(event,'$.id')=?1 AND ((calendar_id=?2 AND event_id=?1) OR json_extract(event,'$.calendar_id')=?2) LIMIT 1",
            params![id, calendar],
            |r| Ok(key(&r.get::<_, String>(0)?, &r.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
    {
        entity = existing;
    }
	// One row per item. A row recorded for this item under an ID Google has
	// since renamed it from is the same item: this write takes that row over,
	// and any others are dropped, so no older copy can be shown beside it.
	if let Some(wanted) = event {
		let hour = crate::config::CalendarSettings::stored_day_start_hour(tx);
		let rows = {
			let mut q = tx
				.prepare(
					"SELECT calendar_id,event_id,event FROM google_entities WHERE event IS NOT NULL",
				)
				.map_err(|e| e.to_string())?;
			q.query_map([], |r| {
				Ok((
					key(&r.get::<_, String>(0)?, &r.get::<_, String>(1)?),
					r.get::<_, String>(2)?,
				))
			})
			.map_err(|e| e.to_string())?
			.collect::<Result<Vec<_>, _>>()
			.map_err(|e| e.to_string())?
		};
		let mut same: Vec<String> = rows
			.into_iter()
			.filter(|(key, json)| {
				*key != entity
					&& serde_json::from_str::<Event>(json).is_ok_and(|saved| {
						crate::timeblocking::membership::same_item(&saved, wanted, hour)
					})
			})
			.map(|(key, _)| key)
			.collect();
		let own_row = tx
			.query_row(
				"SELECT 1 FROM google_entities WHERE calendar_id=?1 AND event_id=?2",
				[columns(&entity).0, columns(&entity).1],
				|_| Ok(()),
			)
			.optional()
			.map_err(|e| e.to_string())?
			.is_some();
		if !own_row && !same.is_empty() {
			entity = same.remove(0);
		}
		for other in same {
			tx.execute(
				"DELETE FROM google_entities WHERE calendar_id=?1 AND event_id=?2",
				[columns(&other).0, columns(&other).1],
			)
			.map_err(|e| e.to_string())?;
		}
	}

	(|| -> rusqlite::Result<()> {
        tx.execute(
            "INSERT INTO google_entities(calendar_id,event_id,event,acknowledged_at,observed_at,sending_since) VALUES(?1,?2,?3,NULL,NULL,?4) ON CONFLICT(calendar_id,event_id) DO UPDATE SET event=excluded.event,acknowledged_at=NULL,observed_at=NULL,sending_since=excluded.sending_since",
            params![columns(&entity).0, columns(&entity).1, saved, crate::clock::utc_now().to_rfc3339()],
        )?;
        if let Some(event) = event
            && let Some(data) = &event.details.task_data {
                tx.execute(
                    "INSERT INTO tasks(id,metadata) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET metadata=excluded.metadata",
                    params![data.id, serde_json::to_string(&data.metadata).unwrap()],
                )?;
                tx.execute(
                    task_db::ALIAS,
                    params![event.calendar_id, event.id, data.id],
                )?;
            }
        Ok(())
    })()
    .map_err(|e| e.to_string())?;
	write_delete(tx, &entity, Deleting::of(&job))?;
	// A write that is not a series edit leaves a pending one's record be: it
	// is settled once every write for the row is answered.
	if let Some(edit) = SeriesEdit::of(&job) {
		write_series_edit(tx, &entity, edit)?;
	}
	Ok(Write {
		entity,
		label,
		job,
		done: None,
	})
}
/// Desired operations and stable IDs, read by the repository in its source
/// transaction and applied exactly once while assembling a view.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Overlay {
	/// Remote ID to the local ID it was created under, so an item keeps the
	/// ID the interface already knows it by.
	aliases: HashMap<(String, String), String>,
	entities: Vec<OverlayEntity>,
	/// Decides which planning day an occurrence is on, and so which renamed
	/// occurrence is the same item (see [`apply`](Self::apply)).
	day_start_hour: u32,
}

#[derive(Debug, Clone, PartialEq)]
struct OverlayEntity {
	calendar: String,
	id: String,
	/// `None` for an item deleted locally.
	event: Option<Event>,
	acknowledged_at: Option<DateTime<chrono::FixedOffset>>,
	/// Its write is on its way to Google, so the item is shown locked.
	sending: bool,
	/// A fetch begun after Google confirmed the write has shown the item.
	observed: bool,
	/// For a delete, what else it deletes.
	deleting: Option<Deleting>,
	/// For a series edit not yet settled, what else it changes.
	series: Option<SeriesEdit>,
}

/// Reads the local snapshots of edited items and the ID map.
#[cfg(test)]
fn load_overlay(database: &std::path::Path) -> Result<Overlay, String> {
	let mut db = task_db::Database::open(database)?;
	let tx = db.connection().transaction().map_err(|e| e.to_string())?;
	read_overlay(&tx)
}

pub(super) fn read_overlay(tx: &rusqlite::Connection) -> Result<Overlay, String> {
	let mut aliases = HashMap::new();
	{
		let mut q = tx
			.prepare("SELECT local,remote,calendar FROM google_id_map")
			.map_err(|e| e.to_string())?;
		for row in q
			.query_map([], |r| {
				Ok((
					r.get::<_, String>(0)?,
					r.get::<_, String>(1)?,
					r.get::<_, String>(2)?,
				))
			})
			.map_err(|e| e.to_string())?
		{
			let (local, remote, calendar) = row.map_err(|e| e.to_string())?;
			if local != remote {
				aliases.entry((calendar, remote)).or_insert(local);
			}
		}
	}
	let mut entities = Vec::new();
	let mut deletes = read_deletes(tx)?;
	let mut series_edits: HashMap<String, SeriesEdit> = read_records(tx, SERIES_EDITS)?;
	let settled = crate::clock::now() - SERIES_SETTLING;
	{
		let mut q = tx
			.prepare(
				"SELECT calendar_id,event_id,event,acknowledged_at,sending_since,observed_at IS NOT NULL FROM google_entities",
			)
			.map_err(|e| e.to_string())?;
		let cutoff = stale_cutoff();
		for row in q
			.query_map([], |r| {
				Ok((
					r.get::<_, String>(0)?,
					r.get::<_, String>(1)?,
					r.get::<_, Option<String>>(2)?,
					r.get::<_, Option<String>>(3)?,
					r.get::<_, Option<String>>(4)?,
					r.get::<_, bool>(5)?,
				))
			})
			.map_err(|e| e.to_string())?
		{
			let (calendar, id, json, ack, sending_since, observed) =
				row.map_err(|e| e.to_string())?;
			// A write cut off long ago no longer counts: the item is unlocked
			// and shows what Google has.
			if sending_since.as_ref().is_some_and(|since| *since < cutoff) {
				continue;
			}
			let key = key(&calendar, &id);
			let deleting = deletes.remove(&key).filter(|_| json.is_none());
			let acknowledged_at = ack.and_then(|ack| DateTime::parse_from_rfc3339(&ack).ok());
			// Settled once Google's copy of the series is back; one left by
			// a process that stopped before that only holds a moment.
			let series = series_edits.remove(&key).filter(|_| {
				json.is_some()
					&& (sending_since.is_some() || acknowledged_at.is_some_and(|ack| ack > settled))
			});
			entities.push(OverlayEntity {
				calendar: calendar.to_owned(),
				id: id.to_owned(),
				event: json
					.map(|json| serde_json::from_str(&json))
					.transpose()
					.map_err(|e| e.to_string())?,
				acknowledged_at,
				sending: sending_since.is_some(),
				observed,
				deleting,
				series,
			});
		}
	}
	Ok(Overlay {
		aliases,
		entities,
		day_start_hour: crate::config::CalendarSettings::stored_day_start_hour(tx),
	})
}

impl Overlay {
	/// The ID the interface knows `id` by: the local ID it was created under,
	/// following moves that changed it more than once. Task IDs are mapped
	/// without their `task:` prefix.
	fn local_id(&self, calendar: &str, id: &str) -> Option<String> {
		if let Some(local) = self.follow(calendar, id) {
			return Some(local);
		}
		let bare = id.strip_prefix(ids::TASK)?;
		self.follow(calendar, bare)
			.map(|local| ids::event_id(&local))
	}

	fn follow(&self, calendar: &str, id: &str) -> Option<String> {
		let mut current = self.aliases.get(&(calendar.to_owned(), id.to_owned()))?;
		// A chain is at most as long as the map; a cycle stops there too.
		for _ in 0..self.aliases.len() {
			// Intermediate moves may have used a different calendar. Only
			// follow an unambiguous predecessor once the first hop is scoped.
			let mut predecessors = self
				.aliases
				.iter()
				.filter(|((_, remote), _)| remote == current)
				.map(|(_, local)| local);
			match (predecessors.next(), predecessors.next()) {
				(Some(next), None) if next != current => current = next,
				_ => break,
			}
		}
		Some(current.clone())
	}

	/// Puts the database's desired state over `events`.
	///
	/// Synchronization observes acknowledged writes before any view is assembled.
	/// The repository always projects the remaining desired state over source rows.
	///
	/// Items are matched with [`same_item`](crate::timeblocking::membership::same_item),
	/// so an occurrence Google renamed is replaced rather than shown twice.
	pub(super) fn apply(&self, events: &mut Vec<Event>) {
		let mut remapped = std::collections::HashSet::new();
		if !self.aliases.is_empty() {
			for event in events.iter_mut() {
				if let Some(local) = self.local_id(&event.calendar_id, &event.id) {
					event.id = local;
					let candidates: Vec<_> = self
						.entities
						.iter()
						.filter(|entity| entity.id == event.id)
						.collect();
					let origin = candidates
						.iter()
						.copied()
						.find(|entity| {
							entity.calendar == event.calendar_id
								|| entity
									.event
									.as_ref()
									.is_some_and(|saved| saved.calendar_id == event.calendar_id)
						})
						.or_else(|| (candidates.len() == 1).then(|| candidates[0]));
					if let Some(origin) = origin {
						remapped.insert((
							origin.calendar.clone(),
							event.calendar_id.clone(),
							event.id.clone(),
						));
					}
				}
			}
		}

		// There is one row per item (see `record_tx`), but rows written
		// before that held may still overlap. The most current goes last so
		// it is the one left standing: an edit on its way, then one Google
		// confirmed, then what a fetch showed.
		let mut entities: Vec<&OverlayEntity> = self.entities.iter().collect();
		entities.sort_by_key(|entity| (!entity.observed, entity.sending));
		let hour = self.day_start_hour;
		let by_id = |entity: &OverlayEntity, e: &Event| {
			e.id == entity.id
				&& (e.calendar_id == entity.calendar
					|| entity
						.event
						.as_ref()
						.is_some_and(|saved| saved.calendar_id == e.calendar_id)
					|| remapped.contains(&(
						entity.calendar.clone(),
						e.calendar_id.clone(),
						e.id.clone(),
					)))
		};
		// Whether the delete `entity` takes `e` along besides its own item.
		let takes = |entity: &OverlayEntity, e: &Event| {
			entity
				.deleting
				.as_ref()
				.is_some_and(|deleting| deleting.takes(&entity.calendar, &entity.id, e, hour))
		};
		// Being locked is the overlay's to say: an item it no longer covers
		// (its write answered or given up on) is unlocked.
		for event in events.iter_mut() {
			event.details.sending = false;
		}
		let now = crate::clock::now();
		let mut deleting = Vec::new();
		let mut deleted = Vec::new();
		let mut series = Vec::new();
		for entity in entities {
			if let Some(edit) = &entity.series {
				series.push(edit);
			}
			if entity.event.is_none() {
				// A delete on its way leaves the item showing, locked, until
				// Google answers, as an edit on its way is shown.
				if entity.sending {
					deleting.push(entity);
					continue;
				}
				if entity
					.acknowledged_at
					.is_some_and(|ack| now - ack.with_timezone(&Local) < DELETE_SETTLING)
				{
					deleted.push(entity);
				}
			}
			events.retain(|e| {
				let same = entity.event.as_ref().is_some_and(|saved| {
					crate::timeblocking::membership::same_item(saved, e, hour)
						|| (saved.calendar_id == e.calendar_id
							&& saved
								.details
								.sleep
								.as_ref()
								.zip(e.details.sleep.as_ref())
								.is_some_and(|(a, b)| a.wake_date == b.wake_date))
				});
				!by_id(entity, e) && !same
			});
			if let Some(event) = &entity.event {
				let mut event = event.clone();
				event.details.sending = entity.sending;
				events.push(event);
			}
		}
		// Once every edit is in place, so none of them brings back an item a
		// delete takes along: what a confirmed delete took leaves with it,
		// and what one on its way takes is locked with it.
		for entity in deleted {
			events.retain(|e| !takes(entity, e));
		}
		for entity in deleting {
			for e in events.iter_mut() {
				if by_id(entity, e) || takes(entity, e) {
					e.details.sending = true;
				}
			}
		}
		// What a series edit changes besides its own item stays locked
		// until Google's copy of the series is back, as the item itself is
		// until Google answers.
		for edit in series {
			for e in events.iter_mut() {
				if edit.takes(e, hour) {
					e.details.sending = true;
				}
			}
		}
	}
}

/// Apply the database's desired state after every cache read and Google fetch.
/// Confirmed writes remain protected against fetches that began before the ack.
#[cfg(test)]
pub(super) fn overlay(
	database: &std::path::Path,
	events: &mut Vec<Event>,
	fetched_at: Option<DateTime<Local>>,
) -> Result<(), String> {
	// Exercise the same observe-then-project lifecycle as a real refresh.
	if let Some(fetched) = fetched_at {
		let first = events
			.iter()
			.map(|event| event.start.date_naive())
			.min()
			.unwrap_or_else(|| crate::clock::now().date_naive());
		let last = events
			.iter()
			.map(|event| event.end.date_naive())
			.max()
			.unwrap_or(first);
		observe_range(database, events, first, last, fetched, 0, true)?;
	}
	load_overlay(database)?.apply(events);
	Ok(())
}

pub fn cached_event(calendar: &str, id: &str) -> Result<Option<Event>, String> {
	let path = task_db::path().ok_or("Cannot locate database")?;
	super::repository::event(&path, calendar, id)
}

/// A successful write that gave something a new ID: the local ID, Google's,
/// and the calendar or task list it is on.
type Mapping = Option<(String, String, String)>;

/// Sends one recorded write and records Google's answer: on success the item
/// is unlocked, on failure its local copy is dropped so it shows what Google
/// has. Either way the outcome is logged.
fn send_in(
	path: &Path,
	write: Write,
	run: impl FnOnce(Job) -> Result<Mapping, google::GoogleError>,
) -> Result<(), String> {
	let Write {
		entity,
		label,
		job,
		done,
	} = write;
	let deletes = matches!(job, Job::Delete { .. } | Job::DeleteTask { .. });
	let outcome = remapped(path, job)
		.map_err(google::GoogleError::from)
		.and_then(run);
	let last = end(path, &entity);
	let recorded = finish(path, &entity, &outcome, last, deletes);
	match &outcome {
		Ok(_) => log_write(format!("Saved to Google: {label}"), false),
		Err(error) => log_write(format!("Could not save to Google: {label}: {error}"), true),
	}
	if let Some(done) = done {
		let answer = match (&outcome, &recorded) {
			(Err(error), _) => Err(error.to_string()),
			(Ok(_), Err(error)) => Err(error.clone()),
			(Ok(_), Ok(())) => Ok(()),
		};
		// The caller may have stopped waiting; nothing is lost.
		let _ = done.send(answer);
	}
	recorded
}

fn finish(
	path: &Path,
	entity: &str,
	outcome: &Result<Mapping, google::GoogleError>,
	last: bool,
	deletes: bool,
) -> Result<(), String> {
	let mut db = task_db::Database::open(path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|e| e.to_string())?;
	match outcome {
		Ok(mapping) => {
			if let Some((local, remote, calendar)) = mapping {
				tx.execute("INSERT INTO google_id_map(local,remote,calendar) VALUES(?1,?2,?3) ON CONFLICT(local) DO UPDATE SET remote=excluded.remote,calendar=excluded.calendar",params![local,remote,calendar]).map_err(|e|e.to_string())?;
			}
			if deletes {
				let (calendar, id) = columns(entity);
				tx.execute("DELETE FROM google_task_records WHERE id=?1", [id])
					.map_err(|e| e.to_string())?;
				tx.execute(
					"DELETE FROM google_sync_events WHERE calendar_id=?1 AND id=?2",
					params![calendar, id],
				)
				.map_err(|e| e.to_string())?;
			}

			// A later write for the same item is still on its way, and its
			// wanted state is the one to keep showing, locked.
			if last {
				tx.execute(
					"UPDATE google_entities SET acknowledged_at=?3,sending_since=NULL WHERE calendar_id=?1 AND event_id=?2",
					params![columns(entity).0, columns(entity).1, crate::clock::utc_now().to_rfc3339()],
				)
				.map_err(|e| e.to_string())?;
			}
		}
		Err(_) if last => {
			tx.execute(
				"DELETE FROM google_entities WHERE calendar_id=?1 AND event_id=?2",
				[columns(entity).0, columns(entity).1],
			)
			.map_err(|e| e.to_string())?;
		}
		Err(_) => {}
	}
	tx.commit().map_err(|e| e.to_string())
}

/// The job with any local IDs replaced by the IDs Google has given those
/// items since it was made (an edit made just after a creation names the
/// item by the ID it was created under).
fn remapped(path: &Path, job: Job) -> Result<Job, String> {
	let mut db = task_db::Database::open(path)?;
	resolve::job(job, &id_map(db.connection())?)
}

/// Every `(local, remote, calendar)` row of `google_id_map`.
fn id_map(db: &rusqlite::Connection) -> Result<Vec<(String, String, String)>, String> {
	let mut q = db
		.prepare("SELECT local,remote,calendar FROM google_id_map")
		.map_err(|e| e.to_string())?;
	q.query_map([], |r| {
		Ok((
			r.get::<_, String>(0)?,
			r.get::<_, String>(1)?,
			r.get::<_, String>(2)?,
		))
	})
	.map_err(|e| e.to_string())?
	.collect::<Result<Vec<_>, _>>()
	.map_err(|e| e.to_string())
}

fn execute(
	client: &GoogleClient,
	s: &CalendarSettings,
	job: Job,
	local_id: &str,
) -> Result<Mapping, google::GoogleError> {
	match job {
		Job::Edit {
			original,
			draft,
			scope,
			description,
			color,
		} => {
			send::event_scope(
				client,
				&original,
				&draft,
				scope,
				&description,
				color.as_deref(),
			)?;
		}
		Job::Time {
			calendar,
			id,
			start,
			end,
			notify,
		} => send::event_time(client, &calendar, &id, start, end, notify)?,
		Job::Location {
			calendar,
			id,
			location,
		} => send::event_location(client, &calendar, &id, &location)?,
		Job::Status { task, status } => {
			send::task_status(client, &task, status, local_id)?;
		}
		Job::TaskEdit {
			task,
			change,
			order,
			scheduled_as,
		} => {
			let old = ids::bare_task(&task.id).to_owned();
			let token = client.access_token()?;
			let saved = task_edit::send_from(
				task,
				s,
				change,
				order,
				&token,
				local_id,
				scheduled_as.as_deref(),
			)?;
			if ids::bare_task(&saved.id) != old {
				return Ok(Some((
					old,
					ids::bare_task(&saved.id).into(),
					saved.calendar_id,
				)));
			}
		}
		Job::Delete {
			calendar,
			id,
			scope,
			notify,
			with_tasks,
		} => {
			send::delete_event_scope(client, &calendar, &id, scope, notify)?;
			super::sleep::forget(&calendar, &id);
			if with_tasks.is_some() {
				send::delete_followers(client, s, &calendar, &id, scope)?;
			}
		}
		Job::DeleteTask { mut task, calendar } => {
			let mut db = task_db::open()?;
			let data = db.import_remote(&task)?;
			task.details.task_data = Some(data);
			send::delete_task(client, &task, calendar.as_deref())?
		}
		Job::Create {
			id,
			calendar,
			title,
			description,
			color,
			start,
			end,
			recurrence,
			projects,
			labels,
			all_day,
			pair,
			options,
			meeting,
		} => {
			let result = send::create_event(
				client,
				&id,
				&calendar,
				&title,
				&description,
				color.as_deref(),
				start,
				end,
				&recurrence,
				&projects,
				&labels,
				all_day,
				pair.as_deref(),
				options.as_ref(),
				meeting.as_ref(),
			);
			let saved = result?;
			return Ok(Some((id, saved.id, calendar)));
		}
		Job::CreateHabit {
			id,
			draft,
			color,
			habit,
		} => {
			let result = send::create_habit(client, &id, &draft, color.as_deref(), &habit);
			let saved = result?;
			return Ok(Some((id, saved.id, saved.calendar_id)));
		}
		Job::Sleep { event, new } => {
			super::sleep::send(client, event, new)?;
		}
		Job::HabitCompleted { event } => send::habit_completed(client, &event)?,
		Job::Reply {
			event,
			email,
			response,
			series,
		} => {
			let target = series.as_deref().unwrap_or(&event.id);
			send::reply(client, &event.calendar_id, target, &email, response)?;
			// Google's answer is the series' master alone, so its occurrences
			// are fetched again before what they locked is unlocked.
			if let Some(series) = &series {
				super::series::note(&event.calendar_id, series, vec![event.calendar_id.clone()]);
			}
		}
		Job::CreateCalendarTask { mut task } => {
			let old = task.id.clone();
			let token = client.access_token()?;
			super::calendar_tasks::create(&token, &mut task, s)?;
			return Ok(Some((old, task.id, task.calendar_id)));
		}
		Job::CreateTask {
			task,
			notes,
			due,
			metadata,
		} => {
			let token = client.access_token()?;
			let list = scheduled::inbox_destination(&token, s.inbox_list.as_deref())?;
			let data = task
				.details
				.task_data
				.as_ref()
				.ok_or("Missing task metadata")?;
			let existing = api::fetch_task_list(&token, &list)?
				.into_iter()
				.find(|entry| {
					task_metadata::read(&entry.notes)
						.ok()
						.flatten()
						.is_some_and(|d| d.id == data.id)
				});
			if let Some(existing) = existing {
				return Ok(Some((
					ids::bare_task(&task.id).into(),
					existing.id,
					ids::calendar_id(&list),
				)));
			}
			let notes = task_metadata::write(&notes, data)?;
			let saved = task_edit::send_inbox_task(
				s,
				&token,
				&task.title,
				&notes,
				due,
				metadata,
				local_id,
			)?;
			return Ok(Some((
				ids::bare_task(&task.id).into(),
				ids::bare_task(&saved.id).into(),
				saved.calendar_id,
			)));
		}
	}
	Ok(None)
}

pub fn edit_task(
	task: Event,
	settings: &CalendarSettings,
	change: task_edit::Change,
	order: i64,
) -> Result<Event, String> {
	if leaves_series(&task, &change) {
		return detach(task, settings, change, order);
	}
	if matches!(change, task_edit::Change::JoinBlockSeries { .. })
		&& task.details.recurring_event_id.is_some()
	{
		return Err("A task that already repeats cannot also repeat with a time block".into());
	}
	let (calendar, id) = (task.calendar_id.clone(), task.id.clone());
	let (shown, job) = task_edit_job(task, settings, change, order)?;
	submit(job, Some(&shown), &calendar, &id)?;
	Ok(shown)
}

/// The task as `change` leaves it, to show until Google answers, and the job
/// that sends the change.
///
/// A task leaving Google Tasks becomes a new event, named after the Google
/// Task it leaves (see [`calendar_tasks::scheduled_id`]). The task shown may
/// still carry an ID it had before, such as the one it was created under,
/// so the name is worked out from the ID Google knows it by now, and the job
/// carries it. Named again once sent, it could differ from the one shown,
/// which a later edit would then create as a second copy of the task.
///
/// [`calendar_tasks::scheduled_id`]: super::calendar_tasks::scheduled_id
fn task_edit_job(
	mut task: Event,
	settings: &CalendarSettings,
	change: task_edit::Change,
	order: i64,
) -> Result<(Event, Job), String> {
	let mut db = task_db::open()?;
	if task.details.task_data.is_none() {
		task.details.task_data = Some(db.import(&task)?);
	}
	let original = task.clone();
	task = super::calendar_tasks::apply(task, settings, &change, order)?;
	let scheduled_as = if original.task_ref().is_some() && task.task_ref().is_none() {
		let (mut calendar, mut id) = (original.calendar_id.clone(), original.id.clone());
		resolve::identity(&id_map(db.connection())?, &mut calendar, &mut id)?;
		if calendar.starts_with(ids::TASK_LIST) && id.starts_with(ids::TASK) {
			let data = task
				.details
				.task_data
				.as_ref()
				.ok_or("Missing task metadata")?;
			task.id = super::calendar_tasks::scheduled_id(data.id, &id);
		} else {
			// It has left Google Tasks already, so this changes that event.
			task.id = id;
			task.calendar_id = calendar;
		}
		Some(task.id.clone())
	} else {
		None
	};
	let job = Job::TaskEdit {
		task: original,
		change,
		order,
		scheduled_as,
	};
	Ok((task, job))
}
/// Whether `change` takes one occurrence of a repeating task out of its
/// series. An item in a time block either repeats with the block or is a
/// one-off, so:
///
/// - an occurrence of a task repeating with a block that leaves the block
///   (for another block, another day, a time of its own, or the task lists)
///   leaves its series too, and
/// - an occurrence of a task with a repeat of its own goes into a block only
///   as a one-off, and goes back to the task lists as a task of its own,
///   leaving the rest of its series where it is.
fn leaves_series(task: &Event, change: &task_edit::Change) -> bool {
	use task_edit::Change;
	if !task.is_task() || task.details.recurring_event_id.is_none() {
		return false;
	}
	let block = matches!(change, Change::Block(..));
	if crate::timeblocking::is_follower(task) {
		block
			|| matches!(
				change,
				Change::Unassign
					| Change::Day(_)
					| Change::Time(..)
					| Change::Timed { .. }
					| Change::ClearSchedule
					| Change::Backlog(_)
					| Change::Inbox
					| Change::Triaged
			)
	} else {
		block
			|| matches!(
				change,
				Change::ClearSchedule | Change::Backlog(_) | Change::Inbox | Change::Triaged
			)
	}
}

/// Takes one occurrence out of its series: a task standing on its own takes
/// its place, with `change` made, and the occurrence is deleted.
fn detach(
	task: Event,
	settings: &CalendarSettings,
	change: task_edit::Change,
	order: i64,
) -> Result<Event, String> {
	let mut metadata = crate::timeblocking::metadata(&task);
	metadata.block = None;
	metadata.block_series = None;
	metadata.repeat_source = None;
	metadata.created_at = None;
	let notes = super::task_metadata::prose(&task.details.description).to_owned();
	let created = create_task(
		settings,
		&task.title,
		&notes,
		Some(task.start.date_naive()),
		Some(metadata),
	)?;
	submit(
		Job::Delete {
			calendar: task.calendar_id.clone(),
			id: task.id.clone(),
			scope: SaveScope::Current,
			notify: false,
			with_tasks: None,
		},
		None,
		&task.calendar_id,
		&task.id,
	)?;
	if matches!(change, task_edit::Change::Unassign) {
		return Ok(created);
	}
	edit_task(created, settings, change, order)
}

pub fn create_task(
	settings: &CalendarSettings,
	title: &str,
	notes: &str,
	due: Option<NaiveDate>,
	metadata: Option<crate::timeblocking::Metadata>,
) -> Result<Event, String> {
	create_task_at(settings, title, notes, due, metadata, None)
}

/// Like [`create_task`], but returns only after Google has answered. Blocking:
/// call it from a short-lived process that exits as soon as it is done, such as
/// the browser extension's native host.
pub fn create_task_blocking(
	settings: &CalendarSettings,
	title: &str,
	notes: &str,
	due: Option<NaiveDate>,
	metadata: Option<crate::timeblocking::Metadata>,
) -> Result<Event, String> {
	create_task_at_with(settings, title, notes, due, metadata, None, true)
}

/// Creates the complete reviewed draft in one write, including an optional clock time.
pub fn create_task_at(
	settings: &CalendarSettings,
	title: &str,
	notes: &str,
	due: Option<NaiveDate>,
	metadata: Option<crate::timeblocking::Metadata>,
	schedule: Option<(DateTime<Local>, DateTime<Local>)>,
) -> Result<Event, String> {
	create_task_at_with(settings, title, notes, due, metadata, schedule, false)
}

fn create_task_at_with(
	settings: &CalendarSettings,
	title: &str,
	notes: &str,
	due: Option<NaiveDate>,
	metadata: Option<crate::timeblocking::Metadata>,
	schedule: Option<(DateTime<Local>, DateTime<Local>)>,
	wait: bool,
) -> Result<Event, String> {
	let due = if let Some((start, end)) = schedule {
		if end <= start {
			return Err("The task must end after it starts".into());
		}
		Some(start.date_naive())
	} else {
		due
	};

	let list = settings
		.inbox_list
		.as_deref()
		.unwrap_or("local-inbox")
		.trim_start_matches("tasks:");
	let start = at_clock(due.unwrap_or(crate::timeblocking::UNDATED), 0, 0);
	let mut task = Event {
		id: format!("task:{}", new_id()?),
		calendar_id: ids::calendar_id(list),
		title: title.into(),
		start,
		end: start + chrono::Duration::days(1),
		all_day: true,
		color: colors::TASK,
		completed: false,
		details: Details {
			description: notes.into(),
			..Default::default()
		},
	};
	let mut db = task_db::open()?;
	let mut data = db.import(&task)?;
	if let Some(metadata) = &metadata {
		data.metadata = metadata.clone();
	}
	data.metadata.created_at = Some(crate::clock::utc_now());
	task.details.task_data = Some(data);
	let submit_job = |job: Job, event: Option<&Event>, calendar: &str, id: &str| {
		if wait {
			submit_and_wait(job, event, calendar, id)
		} else {
			submit(job, event, calendar, id)
		}
	};
	if let Some(day) = due {
		let change = schedule.map_or(task_edit::Change::Day(day), |(start, end)| {
			task_edit::Change::Time(start, end)
		});
		task = super::calendar_tasks::apply(task, settings, &change, 0)?;
		submit_job(
			Job::CreateCalendarTask {
				task: Box::new(task.clone()),
			},
			Some(&task),
			&task.calendar_id,
			&task.id,
		)?;
		return Ok(task);
	}
	submit_job(
		Job::CreateTask {
			task: Box::new(task.clone()),
			notes: notes.into(),
			due,
			metadata,
		},
		Some(&task),
		&task.calendar_id,
		&task.id,
	)?;
	Ok(task)
}

/// What Google now holds for the item a `google_entities` row is about:
/// the event with the row's ID or, when Google has renamed it, the same item
/// under its new ID (see [`same_item`](crate::timeblocking::membership::same_item)).
///
/// Recording only that the old ID is gone would make the row delete the item
/// from any fetch that began before the rename (which has the old ID and not
/// the new one). The row carries the renamed item instead.
fn observed<'a>(
	calendar: &str,
	id: &str,
	old: Option<&Event>,
	events: &'a [Event],
	day_start_hour: u32,
) -> Option<&'a Event> {
	let calendar = old.map_or(calendar, |e| e.calendar_id.as_str());
	if let Some(current) = events
		.iter()
		.find(|e| e.id == id && e.calendar_id == calendar)
	{
		return Some(current);
	}
	let old = old?;
	events
		.iter()
		.find(|e| crate::timeblocking::membership::same_item(old, e, day_start_hour))
		.or_else(|| {
			events
				.iter()
				.find(|e| first_occurrence(old, e, day_start_hour))
		})
}

/// Whether `event` is the occurrence a series' master `master` is shown as:
/// a write that made something a series is seen again as occurrences, none
/// of which has the master's ID.
fn first_occurrence(master: &Event, event: &Event, day_start_hour: u32) -> bool {
	use crate::timeblocking::membership::{original_start, planning_day};
	master.details.recurring_event_id.is_none()
		&& !master.details.recurrence.is_empty()
		&& event.calendar_id == master.calendar_id
		&& event.details.recurring_event_id.as_deref() == Some(master.id.as_str())
		&& planning_day(original_start(event), day_start_hour)
			== planning_day(master.start, day_start_hour)
}

/// Advance acknowledged projections only from a fetch that began after the
/// acknowledgement. Older concurrent fetches continue to see the newer row.
pub(super) fn observe_range(
	path: &std::path::Path,
	events: &[Event],
	first: NaiveDate,
	last: NaiveDate,
	fetched: DateTime<Local>,
	day_start_hour: u32,
	tasks_loaded: bool,
) -> Result<(), String> {
	let mut db = task_db::Database::open(path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|e| e.to_string())?;
	let aliases = read_overlay(&tx)?;
	let mut observations = events.to_vec();
	for event in &mut observations {
		if let Some(local) = aliases.local_id(&event.calendar_id, &event.id) {
			event.id = local;
		}
	}
	let events = observations.as_slice();
	let records = {
		let mut q = tx
			.prepare(
				"SELECT calendar_id,event_id,event,acknowledged_at FROM google_entities WHERE acknowledged_at IS NOT NULL",
			)
			.map_err(|e| e.to_string())?;
		q.query_map([], |r| {
			Ok((
				r.get::<_, String>(0)?,
				r.get::<_, String>(1)?,
				r.get::<_, Option<String>>(2)?,
				r.get::<_, String>(3)?,
			))
		})
		.map_err(|e| e.to_string())?
		.collect::<Result<Vec<_>, _>>()
		.map_err(|e| e.to_string())?
	};
	for (calendar, id, json, ack) in records {
		if !DateTime::parse_from_rfc3339(&ack).is_ok_and(|a| fetched > a) {
			continue;
		}
		let (calendar, id) = (calendar.as_str(), id.as_str());
		let old = json
			.as_ref()
			.map(|j| serde_json::from_str::<Event>(j))
			.transpose()
			.map_err(|e| e.to_string())?;
		if !tasks_loaded
			&& old
				.as_ref()
				.is_some_and(|e| e.is_task() && !e.is_calendar_task())
		{
			continue;
		}
		let current = observed(calendar, id, old.as_ref(), events, day_start_hour);
		let covered = current.is_some()
			|| old.as_ref().is_some_and(|e| {
				e.is_task()
					|| (e.start.date_naive() <= last && e.end.date_naive() >= first)
					|| super::api::incremental::covers(
						&tx,
						super::at_clock(super::day_at(e.start, day_start_hour), day_start_hour, 0)
							.to_utc(),
						super::at_clock(
							super::day_at(e.start, day_start_hour).succ_opt().unwrap(),
							day_start_hour,
							0,
						)
						.to_utc(),
					)
					.unwrap_or(false)
			});
		if covered {
			let json = current
				.map(serde_json::to_string)
				.transpose()
				.map_err(|e| e.to_string())?;
			tx.execute("UPDATE google_entities SET event=?3,acknowledged_at=?4,observed_at=COALESCE(observed_at,?4) WHERE calendar_id=?1 AND event_id=?2 AND acknowledged_at=?5",params![calendar,id,json,fetched.to_utc().to_rfc3339(),ack]).map_err(|e|e.to_string())?;
		}
	}
	prune_observed(&tx, fetched).map_err(|e| e.to_string())?;
	release_stale(&tx).map_err(|e| e.to_string())?;
	tx.commit().map_err(|e| e.to_string())
}

/// [`observe_range`] for a fetch of some series' occurrences between `first`
/// and `last`: the item `entity` and every item on those series (`on_series`).
/// Items elsewhere may simply not have been asked for, so they are left alone.
///
/// Every row on the series is brought up to date, not only the write's own.
/// A write to the whole series changes occurrences other edits were made to
/// before, and their rows would otherwise go on showing them as they were.
#[allow(clippy::too_many_arguments)]
pub(super) fn observe_series(
	path: &std::path::Path,
	entity: &str,
	on_series: impl Fn(&Event) -> bool,
	events: &[Event],
	first: NaiveDate,
	last: NaiveDate,
	fetched: DateTime<Local>,
	day_start_hour: u32,
) -> Result<(), String> {
	let mut db = task_db::Database::open(path)?;
	let tx = db
		.connection()
		.transaction_with_behavior(TransactionBehavior::Immediate)
		.map_err(|e| e.to_string())?;
	let rows = {
		let mut q = tx
            .prepare("SELECT calendar_id,event_id,event,acknowledged_at FROM google_entities WHERE acknowledged_at IS NOT NULL AND sending_since IS NULL")
            .map_err(|e| e.to_string())?;
		q.query_map([], |r| {
			Ok((
				r.get::<_, String>(0)?,
				r.get::<_, String>(1)?,
				r.get::<_, Option<String>>(2)?,
				r.get::<_, String>(3)?,
			))
		})
		.map_err(|e| e.to_string())?
		.collect::<Result<Vec<_>, _>>()
		.map_err(|e| e.to_string())?
	};
	for (calendar, id, json, ack) in rows {
		if !DateTime::parse_from_rfc3339(&ack).is_ok_and(|a| fetched > a) {
			continue;
		}
		let key = key(&calendar, &id);
		let (calendar, id) = (calendar.as_str(), id.as_str());
		let old = json
			.as_ref()
			.map(|j| serde_json::from_str::<Event>(j))
			.transpose()
			.map_err(|e| e.to_string())?;
		if key != entity && !old.as_ref().is_some_and(&on_series) {
			continue;
		}
		let current = observed(calendar, id, old.as_ref(), events, day_start_hour);
		let covered = current.is_some()
			|| old
				.as_ref()
				.is_some_and(|e| e.start.date_naive() <= last && e.end.date_naive() >= first);
		if covered {
			let json = current
				.map(serde_json::to_string)
				.transpose()
				.map_err(|e| e.to_string())?;
			tx.execute("UPDATE google_entities SET event=?3,acknowledged_at=?4,observed_at=COALESCE(observed_at,?4) WHERE calendar_id=?1 AND event_id=?2 AND acknowledged_at=?5",params![calendar,id,json,fetched.to_utc().to_rfc3339(),ack]).map_err(|e|e.to_string())?;
		}
	}
	tx.commit().map_err(|e| e.to_string())
}

/// How long a local snapshot is kept after a Google fetch showed the item as
/// Google has it. It only guards against a fetch that started before the edit
/// was confirmed finishing after it, and no request takes anywhere near this.
const OBSERVED_RETENTION: chrono::Duration = chrono::Duration::hours(1);

/// Forgets local snapshots that a fetch has since shown Google agrees with.
/// Without this every item ever edited kept a row that every poll re-read.
fn prune_observed(tx: &rusqlite::Connection, now: DateTime<Local>) -> rusqlite::Result<usize> {
	let cutoff = (now - OBSERVED_RETENTION).with_timezone(&Utc).to_rfc3339();
	tx.execute(
        "DELETE FROM google_entities WHERE observed_at IS NOT NULL AND observed_at < ?1 AND sending_since IS NULL",
        [cutoff],
    )
}

#[cfg(test)]
mod tests {
	use super::*;
	fn db() -> (tempfile::TempDir, std::path::PathBuf) {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("timeparagon.sqlite3");
		task_db::Database::open(&path).unwrap();
		(dir, path)
	}
	fn edit_job(event: &Event) -> Job {
		Job::Edit {
			original: Box::new(event.clone()),
			draft: EditDraft::from_event(event),
			scope: SaveScope::Current,
			description: String::new(),
			color: None,
		}
	}
	/// Records an edit of the sample event, returning it and its write.
	fn edit(path: &Path, title: &str) -> (Event, Write) {
		edit_other(path, &super::super::sample_snapshot().events[0].id, title)
	}
	fn edit_other(path: &Path, id: &str, title: &str) -> (Event, Write) {
		let mut event = super::super::sample_snapshot().events.remove(0);
		event.id = id.into();
		event.title = title.into();
		let mut writes = record_in(
			path,
			edit_job(&event),
			Some(&event),
			&event.calendar_id,
			&event.id,
		)
		.unwrap();
		(event, writes.remove(0))
	}
	fn entities(path: &Path) -> i64 {
		task_db::Database::open(path)
			.unwrap()
			.connection()
			.query_row("SELECT count(*) FROM google_entities", [], |r| r.get(0))
			.unwrap()
	}
	/// The events as they would be without the sending marks, for comparing
	/// with the events they were made from.
	fn settled(mut events: Vec<Event>) -> Vec<Event> {
		for event in &mut events {
			event.details.sending = false;
		}
		events
	}
	#[test]
	fn an_edit_is_shown_locked_at_once_and_unlocked_when_google_accepts_it() {
		let (_dir, path) = db();
		let (event, write) = edit(&path, "locked");
		let mut shown = Vec::new();
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown[0].title, "locked");
		assert!(shown[0].details.sending);
		send_in(&path, write, |_| Ok(None)).unwrap();
		let mut shown = vec![event.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown, [event]);
		assert!(!shown[0].details.sending);
	}
	#[test]
	fn a_refused_write_drops_the_local_copy_so_google_shows_through() {
		let (_dir, path) = db();
		let (_, write) = edit(&path, "refused");
		send_in(&path, write, |_| {
			Err(google::GoogleError::from_status(
				"Google Calendar",
				404,
				"Not Found",
			))
		})
		.unwrap();
		assert_eq!(entities(&path), 0);
		let mut fetched = Vec::new();
		overlay(&path, &mut fetched, None).unwrap();
		assert!(fetched.is_empty());
	}
	#[test]
	fn a_refused_task_write_restores_the_cached_task() {
		let (_dir, path) = db();
		let mut task = super::super::sample_snapshot().events.remove(0);
		task.id = "task:cached".into();
		task.calendar_id = "tasks:list".into();
		super::super::repository::save_tasks(&path, std::slice::from_ref(&task), true).unwrap();
		let mut edited = task.clone();
		edited.title = "never reached Google".into();
		let mut writes = record_in(
			&path,
			Job::Status {
				task: task.clone(),
				status: crate::timeblocking::TaskStatus::Active,
			},
			Some(&edited),
			&task.calendar_id,
			&task.id,
		)
		.unwrap();
		send_in(&path, writes.remove(0), |_| Err("offline".into())).unwrap();
		let restored = super::super::repository::read(&path, &[task.start.date_naive()], 0)
			.unwrap()
			.snapshot
			.events;
		let restored = restored.iter().find(|e| e.id == task.id).unwrap();
		assert_eq!(restored.title, task.title);
		assert!(!restored.details.sending);
	}
	#[test]
	fn an_item_stays_locked_until_its_last_write_is_answered() {
		let (_dir, path) = db();
		let (_, first) = edit(&path, "first");
		let (_, second) = edit(&path, "second");
		// The first is refused, but the second still carries what is wanted.
		send_in(&path, first, |_| Err("refused".into())).unwrap();
		let mut shown = Vec::new();
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown[0].title, "second");
		assert!(shown[0].details.sending);
		send_in(&path, second, |_| Ok(None)).unwrap();
		let mut shown = Vec::new();
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown[0].title, "second");
		assert!(!shown[0].details.sending);
	}
	#[test]
	fn edit_while_sending_survives_the_older_acknowledgement() {
		let (_dir, path) = db();
		let (first, write) = edit(&path, "first");
		let mut later = None;
		send_in(&path, write, |_| {
			later = Some(edit(&path, "edited during network request").1);
			Ok(None)
		})
		.unwrap();
		let mut fetched = vec![first];
		overlay(&path, &mut fetched, Some(crate::clock::now())).unwrap();
		assert_eq!(fetched[0].title, "edited during network request");
		assert!(fetched[0].details.sending);
		send_in(&path, later.unwrap(), |_| Ok(None)).unwrap();
		let mut fetched = Vec::new();
		overlay(&path, &mut fetched, None).unwrap();
		assert!(!fetched[0].details.sending);
	}
	#[test]
	fn a_write_cut_off_long_ago_unlocks_its_item() {
		let (_dir, path) = db();
		let (event, _write) = edit(&path, "the app quit before Google answered");
		task_db::Database::open(&path)
			.unwrap()
			.connection()
			.execute(
				"UPDATE google_entities SET sending_since='2000-01-01T00:00:00+00:00'",
				[],
			)
			.unwrap();
		let mut fetched = Vec::new();
		overlay(&path, &mut fetched, None).unwrap();
		assert!(fetched.is_empty());
		let day = event.start.date_naive();
		observe_range(&path, &[], day, day, crate::clock::now(), 0, true).unwrap();
		assert_eq!(entities(&path), 0);
	}
	#[test]
	fn writes_are_labelled_with_what_they_do() {
		let (_dir, path) = db();
		let (_, write) = edit_other(&path, "a", "Standup");
		assert_eq!(write.label, "Edit event Current “Standup”");
		let task = super::super::sample_snapshot().events.remove(0);
		assert_eq!(
			describe(
				&Job::DeleteTask {
					task: task.clone(),
					calendar: None
				},
				None
			),
			format!("Delete task “{}”", task.title)
		);
	}
	#[test]
	fn ids_follow_chains_of_moves_only_from_the_matching_calendar() {
		let overlay = Overlay {
			aliases: [("b", "a"), ("c", "b"), ("x", "x")]
				.into_iter()
				.map(|(remote, local)| {
					(("calendar".to_owned(), remote.to_owned()), local.to_owned())
				})
				.collect(),
			entities: Vec::new(),
			day_start_hour: 0,
		};
		assert_eq!(overlay.local_id("calendar", "c").as_deref(), Some("a"));
		assert_eq!(
			overlay.local_id("calendar", "task:c").as_deref(),
			Some("task:a")
		);
		assert_eq!(overlay.local_id("calendar", "b").as_deref(), Some("a"));
		assert_eq!(overlay.local_id("calendar", "unknown"), None);
		assert_eq!(overlay.local_id("other", "c"), None);
		// A self-mapping cannot loop.
		assert_eq!(overlay.local_id("calendar", "x").as_deref(), Some("x"));
	}
	#[test]
	fn edits_and_deletions_preserve_matching_ids_on_other_calendars() {
		let (_dir, path) = db();
		let (a, a_edit) = edit(&path, "calendar A edit");
		let mut b = a.clone();
		b.calendar_id = "other-calendar".into();
		b.title = "calendar B edit".into();
		record_in(&path, edit_job(&b), Some(&b), &b.calendar_id, &b.id).unwrap();
		let mut events = vec![a.clone(), b.clone()];
		overlay(&path, &mut events, None).unwrap();
		let events = settled(events);
		assert_eq!(events.len(), 2);
		assert!(events.contains(&a));
		assert!(events.contains(&b));
		let mut writes = record_in(
			&path,
			Job::Delete {
				calendar: a.calendar_id.clone(),
				id: a.id.clone(),
				scope: SaveScope::Current,
				notify: false,
				with_tasks: None,
			},
			None,
			&a.calendar_id,
			&a.id,
		)
		.unwrap();
		let mut events = events;
		overlay(&path, &mut events, None).unwrap();
		assert_eq!(settled(events.clone()).len(), 2);
		send_in(&path, a_edit, |_| Ok(None)).unwrap();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		overlay(&path, &mut events, None).unwrap();
		assert_eq!(settled(events), [b]);
	}

	#[test]
	fn moved_ids_on_other_calendars_are_not_remapped_or_removed() {
		let (_dir, path) = db();
		let (local, write) = edit(&path, "local");
		send_in(&path, write, |_| {
			Ok(Some((
				local.id.clone(),
				"remote".into(),
				"destination".into(),
			)))
		})
		.unwrap();
		let mut moved = local.clone();
		moved.id = "remote".into();
		moved.calendar_id = "destination".into();
		let mut other = moved.clone();
		other.calendar_id = "unrelated".into();
		let mut events = vec![moved, other.clone()];
		overlay(&path, &mut events, None).unwrap();
		assert_eq!(events.len(), 2);
		assert!(events.contains(&local));
		assert!(events.contains(&other));
	}
	#[test]
	fn a_moved_overlay_does_not_consume_another_calendars_local_id() {
		let (_dir, path) = db();
		let (original, _) = edit(&path, "original");
		let mut moved = original.clone();
		moved.calendar_id = "destination".into();
		record_in(
			&path,
			Job::Edit {
				original: Box::new(original.clone()),
				draft: EditDraft::from_event(&moved),
				scope: SaveScope::Current,
				description: String::new(),
				color: None,
			},
			Some(&moved),
			&original.calendar_id,
			&original.id,
		)
		.unwrap();
		let mut other = original.clone();
		other.calendar_id = "unrelated".into();
		record_in(
			&path,
			edit_job(&other),
			Some(&other),
			&other.calendar_id,
			&other.id,
		)
		.unwrap();
		task_db::Database::open(&path)
			.unwrap()
			.connection()
			.execute(
				"INSERT INTO google_id_map(local,remote,calendar) VALUES(?1,'remote','destination')",
				[&original.id],
			)
			.unwrap();
		let mut remote = moved.clone();
		remote.id = "remote".into();
		let mut events = vec![remote, other.clone()];
		overlay(&path, &mut events, None).unwrap();
		let events = settled(events);
		assert_eq!(events.len(), 2);
		assert!(events.contains(&moved));
		assert!(events.contains(&other));
	}

	/// An occurrence of `series` first scheduled at `hour:minute` on 12 Nov,
	/// named the way Google names it.
	fn occurrence_at(series: &str, hour: u32, minute: u32) -> Event {
		let mut event = super::super::sample_snapshot().events.remove(0);
		let day = NaiveDate::from_ymd_opt(2026, 11, 12).unwrap();
		event.start = at_clock(day, hour, minute);
		event.end = event.start + chrono::Duration::minutes(45);
		event.all_day = false;
		event.details.recurring_event_id = Some(series.into());
		event.details.original_start = Some(event.start);
		event.id = format!(
			"{series}_{}",
			event.start.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")
		);
		event
	}

	/// Moving every occurrence of a series renames them all on Google. The
	/// moved occurrence must stay on screen throughout: it used to vanish
	/// once Google confirmed, until the renamed occurrence arrived by
	/// another route, which left a time block's tasks drawn on their own.
	#[test]
	fn an_occurrence_renamed_by_retiming_its_series_never_disappears() {
		let (_dir, path) = db();
		let before = occurrence_at("block", 20, 45);
		let mut moved = before.clone();
		moved.start += chrono::Duration::minutes(30);
		moved.end += chrono::Duration::minutes(30);
		let mut writes = record_in(
			&path,
			Job::Edit {
				original: Box::new(before.clone()),
				draft: EditDraft::from_event(&moved),
				scope: SaveScope::All,
				description: String::new(),
				color: None,
			},
			Some(&moved),
			&before.calendar_id,
			&before.id,
		)
		.unwrap();
		let entity = writes[0].entity.clone();
		// A sync asked for when the move was saved starts before Google has it.
		let stale_fetch = crate::clock::now() - chrono::Duration::seconds(1);
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		let renamed = occurrence_at("block", 21, 15);
		assert_ne!(renamed.id, before.id);
		let refreshed = crate::clock::now() + chrono::Duration::seconds(1);
		let day = renamed.start.date_naive();
		observe_series(
			&path,
			&entity,
			|_| false,
			std::slice::from_ref(&renamed),
			day,
			day,
			refreshed,
			0,
		)
		.unwrap();

		settle_series(&path, &entity).unwrap();
		// The confirmed series worker has installed and settled the occurrences.
		// The interface still holds the moved occurrence under its old ID.
		let mut shown = vec![moved.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), std::slice::from_ref(&renamed));
		// The renamed occurrence already arrived: it is not doubled.
		let mut shown = vec![moved.clone(), renamed.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), std::slice::from_ref(&renamed));
		// The stale fetch lands: Google still had the old ID at the old time.
		let mut shown = vec![before.clone()];
		overlay(&path, &mut shown, Some(stale_fetch)).unwrap();
		assert_eq!(settled(shown), std::slice::from_ref(&renamed));
		// A fetch from after the rename shows it as it is.
		let mut shown = vec![renamed.clone()];
		overlay(
			&path,
			&mut shown,
			Some(refreshed + chrono::Duration::seconds(1)),
		)
		.unwrap();
		assert_eq!(shown, std::slice::from_ref(&renamed));

		// A full sync from after the rename observes the row too, and keeps
		// carrying the renamed occurrence for fetches still on their way.
		observe_range(
			&path,
			std::slice::from_ref(&renamed),
			day,
			day,
			refreshed + chrono::Duration::seconds(2),
			0,
			true,
		)
		.unwrap();
		let mut shown = vec![before.clone()];
		overlay(&path, &mut shown, Some(stale_fetch)).unwrap();
		assert_eq!(settled(shown), std::slice::from_ref(&renamed));

		// Editing the renamed occurrence records a newer row for it, which
		// the carried copy defers to rather than putting the old time back.
		let mut edited = renamed.clone();
		edited.title = "edited".into();
		record_in(
			&path,
			edit_job(&edited),
			Some(&edited),
			&edited.calendar_id,
			&edited.id,
		)
		.unwrap();
		let mut shown = vec![before.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), [edited]);
	}

	/// Deleting an occurrence is not a rename: the next one of its series is
	/// on another day and is never put in its place.
	#[test]
	fn a_deleted_occurrence_is_not_replaced_by_another_day() {
		let (_dir, path) = db();
		let gone = occurrence_at("block", 20, 45);
		let mut next = gone.clone();
		next.start += chrono::Duration::days(1);
		next.end += chrono::Duration::days(1);
		next.details.original_start = Some(next.start);
		next.id = format!(
			"block_{}",
			next.start.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")
		);
		let mut writes = record_in(
			&path,
			edit_job(&gone),
			Some(&gone),
			&gone.calendar_id,
			&gone.id,
		)
		.unwrap();
		let entity = writes[0].entity.clone();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		let fetched = crate::clock::now() + chrono::Duration::seconds(1);
		let first = gone.start.date_naive();
		observe_series(
			&path,
			&entity,
			|_| false,
			std::slice::from_ref(&next),
			first,
			next.start.date_naive(),
			fetched,
			0,
		)
		.unwrap();
		let mut shown = vec![gone.clone(), next.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), [next]);
	}

	fn moved_by(event: &Event, minutes: i64) -> Event {
		let mut moved = event.clone();
		moved.start += chrono::Duration::minutes(minutes);
		moved.end += chrono::Duration::minutes(minutes);
		moved
	}

	fn rows(path: &Path) -> Vec<String> {
		let mut db = task_db::Database::open(path).unwrap();
		let mut q = db
			.connection()
			.prepare("SELECT calendar_id||char(10)||event_id FROM google_entities")
			.unwrap();
		q.query_map([], |r| r.get(0))
			.unwrap()
			.collect::<Result<_, _>>()
			.unwrap()
	}

	/// Moved again before any fetch has shown the first move, the block is
	/// already shown under the ID Google renamed it to. The second move takes
	/// over the first one's row: two rows would each put their own copy of
	/// the block on screen, at two different times.
	#[test]
	fn a_renamed_occurrence_moved_again_keeps_one_row() {
		let (_dir, path) = db();
		let before = occurrence_at("block", 20, 45);
		let first = moved_by(&before, 30);
		let mut writes = record_in(
			&path,
			edit_job(&first),
			Some(&first),
			&before.calendar_id,
			&before.id,
		)
		.unwrap();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		let renamed = occurrence_at("block", 21, 15);
		let second = moved_by(&renamed, -15);
		record_in(
			&path,
			edit_job(&second),
			Some(&second),
			&renamed.calendar_id,
			&renamed.id,
		)
		.unwrap();
		assert_eq!(rows(&path).len(), 1);
		let mut shown = vec![renamed.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), [second]);
	}

	/// A series-wide write made from one occurrence renames the occurrences
	/// other edits were made to before. Their rows follow, or they would put
	/// those occurrences back as they were beside the renamed ones.
	#[test]
	fn a_write_to_the_whole_series_brings_its_other_rows_up_to_date() {
		let (_dir, path) = db();
		let earlier = occurrence_at("block", 20, 45);
		let mut retitled = earlier.clone();
		retitled.title = "retitled".into();
		let mut writes = record_in(
			&path,
			edit_job(&retitled),
			Some(&retitled),
			&earlier.calendar_id,
			&earlier.id,
		)
		.unwrap();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		let day = earlier.start.date_naive();
		observe_range(
			&path,
			std::slice::from_ref(&retitled),
			day,
			day,
			crate::clock::now() + chrono::Duration::seconds(1),
			0,
			true,
		)
		.unwrap();
		// Another occurrence moves the whole series half an hour later.
		let mut renamed = occurrence_at("block", 21, 15);
		renamed.title = "retitled".into();
		let series = super::super::series::SeriesRef {
			calendar: renamed.calendar_id.clone(),
			id: "block".into(),
			calendars: vec![renamed.calendar_id.clone()],
		};
		observe_series(
			&path,
			"another occurrence's row",
			|event| {
				event.calendar_id == series.calendar
					&& event.details.recurring_event_id.as_deref() == Some(series.id.as_str())
			},
			std::slice::from_ref(&renamed),
			day,
			day,
			crate::clock::now() + chrono::Duration::seconds(2),
			0,
		)
		.unwrap();
		let mut shown = vec![renamed.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), [renamed]);
	}

	/// Rows for one item written before there was one row per item: an item
	/// is still shown once, as the write on its way to Google has it.
	#[test]
	fn overlapping_rows_show_their_item_once_as_the_newest_write_has_it() {
		let (_dir, path) = db();
		let before = occurrence_at("block", 20, 45);
		let confirmed = moved_by(&before, 30);
		let renamed = occurrence_at("block", 21, 15);
		let sending = moved_by(&renamed, -15);
		let mut db = task_db::Database::open(&path).unwrap();
		for (event, ack, since) in [
			(&confirmed, Some(crate::clock::now().to_rfc3339()), None),
			(&sending, None, Some(crate::clock::utc_now().to_rfc3339())),
		] {
			db.connection()
				.execute(
					"INSERT INTO google_entities(calendar_id,event_id,event,acknowledged_at,sending_since) VALUES(?1,?2,?3,?4,?5)",
					params![
						event.calendar_id,
						event.id,
						serde_json::to_string(event).unwrap(),
						ack,
						since
					],
				)
				.unwrap();
		}
		drop(db);
		let mut shown = vec![before.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), [sending]);
	}

	// A write that made something a series (a task joining a block's series,
	// say) is seen again only as occurrences, none with the item's own ID.
	// The row takes the first of them rather than hiding the item until the
	// next sync.
	#[test]
	fn a_write_that_made_a_series_is_observed_as_its_first_occurrence() {
		let (_dir, path) = db();
		let mut one_off = super::super::sample_snapshot().events.remove(0);
		one_off.id = "series".into();
		let mut master = one_off.clone();
		master.details.recurrence = vec!["RRULE:FREQ=DAILY".into()];
		let mut writes = record_in(
			&path,
			edit_job(&master),
			Some(&master),
			&master.calendar_id,
			&master.id,
		)
		.unwrap();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		let occurrence = |id: &str, days: i64| {
			let mut event = one_off.clone();
			event.id = id.into();
			event.start += chrono::Duration::days(days);
			event.end += chrono::Duration::days(days);
			event.details.recurring_event_id = Some("series".into());
			event.details.original_start = Some(event.start);
			event
		};
		let first = occurrence("series_1", 0);
		let next = occurrence("series_2", 1);
		let day = master.start.date_naive();
		let fetched = crate::clock::now() + chrono::Duration::seconds(1);
		observe_range(
			&path,
			&[first.clone(), next],
			day,
			day + chrono::Duration::days(1),
			fetched,
			0,
			true,
		)
		.unwrap();
		// What was shown before, the one-off, gives way to the occurrence.
		let mut shown = vec![one_off];
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(settled(shown), [first]);
	}

	#[test]
	fn snapshots_google_has_since_confirmed_are_pruned_after_an_hour() {
		let (_dir, path) = db();
		let (event, write) = edit(&path, "confirmed");
		send_in(&path, write, |_| Ok(None)).unwrap();
		assert_eq!(entities(&path), 1);
		let day = event.start.date_naive();
		let fetched = crate::clock::now() + chrono::Duration::seconds(1);
		observe_range(
			&path,
			std::slice::from_ref(&event),
			day,
			day,
			fetched,
			0,
			true,
		)
		.unwrap();
		assert_eq!(
			entities(&path),
			1,
			"kept while an older fetch may still land"
		);
		// Fetches keep confirming it; the first confirmation starts the clock.
		observe_range(
			&path,
			std::slice::from_ref(&event),
			day,
			day,
			fetched + chrono::Duration::minutes(30),
			0,
			true,
		)
		.unwrap();
		assert_eq!(entities(&path), 1);
		observe_range(
			&path,
			std::slice::from_ref(&event),
			day,
			day,
			fetched + chrono::Duration::hours(2),
			0,
			true,
		)
		.unwrap();
		assert_eq!(entities(&path), 0);
	}
	#[test]
	fn creation_requires_an_explicit_all_day_flag() {
		let event = super::super::sample_snapshot().events.remove(0);
		let job = Job::Create {
			id: event.id,
			calendar: event.calendar_id,
			title: event.title,
			description: String::new(),
			color: None,
			start: event.start,
			end: event.end,
			recurrence: vec![],
			projects: vec![],
			labels: vec![],
			all_day: true,
			pair: None,
			options: None,
			meeting: None,
		};
		let mut value = serde_json::to_value(job).unwrap();
		let restored: Job = serde_json::from_value(value.clone()).unwrap();
		assert!(matches!(restored, Job::Create { all_day: true, .. }));

		value["Create"].as_object_mut().unwrap().remove("all_day");
		assert!(serde_json::from_value::<Job>(value).is_err());
	}
	#[test]
	fn stale_google_data_does_not_hide_the_latest_local_edit() {
		let (_dir, path) = db();
		let (old, _) = edit(&path, "first");
		let (latest, _) = edit(&path, "second");
		let mut fetched = vec![old];
		overlay(&path, &mut fetched, Some(crate::clock::now())).unwrap();
		assert_eq!(fetched.len(), 1);
		assert_eq!(fetched[0].title, latest.title);
	}
	#[test]
	fn deleting_a_block_releases_children_atomically() {
		let (_dir, path) = db();
		let block = super::super::sample_snapshot().events.remove(0);
		let mut child = block.clone();
		child.id = "task:child".into();
		child.calendar_id = "tasks:list".into();
		let mut database = task_db::Database::open(&path).unwrap();
		let mut data = database.import(&child).unwrap();
		data.metadata.block = Some(crate::timeblocking::block_key(&block));
		child.details.task_data = Some(data);
		super::super::repository::save_tasks(&path, &[child.clone()], true).unwrap();
		let delete = Job::Delete {
			calendar: block.calendar_id.clone(),
			id: block.id.clone(),
			scope: SaveScope::Current,
			notify: false,
			with_tasks: None,
		};
		database.connection().execute_batch("CREATE TRIGGER reject_child BEFORE INSERT ON google_entities WHEN instr(NEW.event_id,'task:child')>0 BEGIN SELECT RAISE(ABORT,'disk failure'); END;").unwrap();
		assert!(record_in(&path, delete.clone(), None, &block.calendar_id, &block.id).is_err());
		assert_eq!(entities(&path), 0);
		database
			.connection()
			.execute_batch("DROP TRIGGER reject_child")
			.unwrap();
		let writes = record_in(&path, delete, None, &block.calendar_id, &block.id).unwrap();
		assert_eq!(writes.len(), 2);
		assert!(writes[1].label.starts_with("Edit task Unassign"));
		let mut restored = vec![block.clone(), child];
		overlay(&path, &mut restored, None).unwrap();
		assert_eq!(restored.len(), 2);
		assert!(restored.iter().all(|e| e.details.sending));
		let released = restored.iter().find(|e| e.id == "task:child").unwrap();
		assert!(released.all_day);
		assert!(crate::timeblocking::metadata(released).block.is_none());
		assert_eq!(released.start.date_naive(), block.start.date_naive());
	}

	#[test]
	fn deleting_a_block_with_its_tasks_deletes_the_one_offs_in_what_it_deletes() {
		let day = |d| NaiveDate::from_ymd_opt(2030, 11, d).unwrap();
		let stamp = |d| {
			at_clock(day(d), 9, 0)
				.with_timezone(&Utc)
				.format("%Y%m%dT%H%M%SZ")
				.to_string()
		};
		let template = super::super::sample_snapshot().events.remove(0);
		let mut block = template.clone();
		block.id = format!("blockseries_{}", stamp(5));
		block.calendar_id = "app".into();
		block.start = at_clock(day(5), 9, 0);
		block.end = block.start + chrono::Duration::hours(1);
		block.details.recurring_event_id = Some("blockseries".into());
		block.details.original_start = Some(block.start);
		// Deletes the occurrence on the 5th with `scope`, with one-offs
		// planned on the 4th, the 5th and the 6th, and returns the one-offs
		// deleted and those still shown.
		let run = |scope| {
			let (_dir, path) = db();
			let mut database = task_db::Database::open(&path).unwrap();
			let children: Vec<Event> = [4, 5, 6]
				.into_iter()
				.map(|d| {
					let mut child = template.clone();
					child.id = format!("task:child{d}");
					child.calendar_id = "tasks:list".into();
					let mut data = database.import(&child).unwrap();
					data.metadata.block = Some(format!("app/blockseries_{}", stamp(d)));
					child.details.task_data = Some(data);
					child
				})
				.collect();
			super::super::repository::save_tasks(&path, &children, true).unwrap();
			let delete = Job::Delete {
				calendar: "app".into(),
				id: block.id.clone(),
				scope,
				notify: false,
				with_tasks: Some(Box::new(block.clone())),
			};
			let writes = record_in(&path, delete, None, "app", &block.id).unwrap();
			assert!(
				writes
					.iter()
					.all(|write| !write.label.starts_with("Edit task Unassign")),
				"nothing is taken out of the block instead"
			);
			let deleted: Vec<String> = writes
				.iter()
				.filter_map(|write| match &write.job {
					Job::DeleteTask { task, .. } => Some(task.id.clone()),
					_ => None,
				})
				.collect();
			let mut shown = children;
			overlay(&path, &mut shown, None).unwrap();
			let (all, locked) = shown_and_locked(&shown);
			assert_eq!(all.len(), 3, "nothing leaves before Google confirms");
			assert_eq!(locked, deleted, "what goes is locked until then");
			// Once Google has the block's delete, its tasks go with it, even
			// before their own deletes are answered.
			let mut writes = writes.into_iter();
			send_in(&path, writes.next().unwrap(), |_| Ok(None)).unwrap();
			let mut early = shown.clone();
			overlay(&path, &mut early, None).unwrap();
			for write in writes {
				send_in(&path, write, |_| Ok(None)).unwrap();
			}
			overlay(&path, &mut shown, None).unwrap();
			assert_eq!(early, shown);
			let shown: Vec<String> = shown.into_iter().map(|e| e.id).collect();
			(deleted, shown)
		};
		let (deleted, shown) = run(SaveScope::CurrentAndFuture);
		assert_eq!(deleted, ["task:child5", "task:child6"]);
		assert_eq!(shown, ["task:child4"]);
		let (deleted, shown) = run(SaveScope::All);
		assert_eq!(deleted, ["task:child4", "task:child5", "task:child6"]);
		assert!(shown.is_empty());
		let (deleted, _) = run(SaveScope::Current);
		assert_eq!(deleted, ["task:child5"]);
	}

	#[test]
	fn deleting_a_block_with_its_tasks_locks_the_tasks_repeating_with_it() {
		let day = |d| NaiveDate::from_ymd_opt(2030, 11, d).unwrap();
		let occurrence = |series: &str, d| {
			let mut event = super::super::sample_snapshot().events.remove(0);
			event.calendar_id = "app".into();
			event.all_day = false;
			event.start = at_clock(day(d), 9, 0);
			event.end = event.start + chrono::Duration::hours(1);
			event.details.recurring_event_id = Some(series.into());
			event.details.original_start = Some(event.start);
			event.id = format!(
				"{series}_{}",
				event.start.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")
			);
			event
		};
		let block = occurrence("blockseries", 5);
		let followers: Vec<Event> = [4, 5, 6]
			.into_iter()
			.map(|d| {
				let mut task = occurrence("followseries", d);
				task.details.task_data = Some(task_db::TaskData {
					id: 7,
					metadata: crate::timeblocking::Metadata {
						block_series: Some("app/blockseries".into()),
						..Default::default()
					},
				});
				task
			})
			.collect();
		assert!(followers.iter().all(crate::timeblocking::is_follower));
		let locked = |scope| {
			let (_dir, path) = db();
			let delete = Job::Delete {
				calendar: "app".into(),
				id: block.id.clone(),
				scope,
				notify: false,
				with_tasks: Some(Box::new(block.clone())),
			};
			record_in(&path, delete, None, "app", &block.id).unwrap();
			let mut shown = followers.clone();
			overlay(&path, &mut shown, None).unwrap();
			assert_eq!(shown.len(), 3);
			shown
				.iter()
				.filter(|e| e.details.sending)
				.map(|e| e.start.date_naive())
				.collect::<Vec<_>>()
		};
		assert_eq!(locked(SaveScope::Current), [day(5)]);
		assert_eq!(locked(SaveScope::CurrentAndFuture), [day(5), day(6)]);
		assert_eq!(locked(SaveScope::All), [day(4), day(5), day(6)]);
	}

	#[test]
	fn deleting_a_retimed_occurrence_releases_the_one_offs_placed_before() {
		let (_dir, path) = db();
		let day = NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		let stamp = |hour| {
			at_clock(day, hour, 0)
				.with_timezone(&Utc)
				.format("%Y%m%dT%H%M%SZ")
				.to_string()
		};
		let mut child = super::super::sample_snapshot().events.remove(0);
		child.id = "task:placed".into();
		child.calendar_id = "tasks:list".into();
		let mut database = task_db::Database::open(&path).unwrap();
		let mut data = database.import(&child).unwrap();
		// Placed when the series ran at 9; it runs at 10 now.
		data.metadata.block = Some(format!("app/blockseries_{}", stamp(9)));
		child.details.task_data = Some(data);
		super::super::repository::save_tasks(&path, &[child.clone()], true).unwrap();
		let retimed = format!("blockseries_{}", stamp(10));
		let delete = Job::Delete {
			calendar: "app".into(),
			id: retimed.clone(),
			scope: SaveScope::Current,
			notify: false,
			with_tasks: None,
		};
		let writes = record_in(&path, delete, None, "app", &retimed).unwrap();
		assert_eq!(writes.len(), 2, "the one-off is released");
	}

	#[test]
	fn complete_task_cache_keeps_times_and_cannot_overwrite_edits_or_deletions() {
		let (_dir, path) = db();
		let mut task = super::super::sample_snapshot().events.remove(0);
		task.id = "task:cached".into();
		task.calendar_id = "tasks:list".into();
		task.all_day = false;
		super::super::repository::save_tasks(&path, &[task.clone()], true).unwrap();
		// A stale fetch finishes after an edit has already committed.
		let mut edited = task.clone();
		edited.title = "new local title".into();
		let status = record_in(
			&path,
			Job::Status {
				task: task.clone(),
				status: crate::timeblocking::TaskStatus::Active,
			},
			Some(&edited),
			&task.calendar_id,
			&task.id,
		)
		.unwrap();
		super::super::repository::save_tasks(&path, &[task.clone()], true).unwrap();
		let restored = super::super::repository::read(&path, &[task.start.date_naive()], 0)
			.unwrap()
			.snapshot
			.events;
		let restored = restored.iter().find(|e| e.id == task.id).unwrap();
		assert_eq!(restored.title, edited.title);
		assert!(!restored.all_day);
		let writes = record_in(
			&path,
			Job::DeleteTask {
				task: task.clone(),
				calendar: None,
			},
			None,
			&task.calendar_id,
			&task.id,
		)
		.unwrap();
		// Until Google confirms the delete, the task shows, locked.
		super::super::repository::save_tasks(&path, &[task.clone()], true).unwrap();
		let restored = super::super::repository::read(&path, &[task.start.date_naive()], 0)
			.unwrap()
			.snapshot
			.events;
		assert!(
			restored
				.iter()
				.any(|e| e.id == task.id && e.details.sending)
		);
		for write in status.into_iter().chain(writes) {
			send_in(&path, write, |_| Ok(None)).unwrap();
		}
		let restored = super::super::repository::read(&path, &[task.start.date_naive()], 0)
			.unwrap()
			.snapshot
			.events;
		assert!(!restored.iter().any(|e| e.id == task.id));
		super::super::repository::save_tasks(&path, &[task.clone()], true).unwrap();
		let restored = super::super::repository::read(&path, &[task.start.date_naive()], 0)
			.unwrap()
			.snapshot
			.events;
		assert!(!restored.iter().any(|e| e.id == task.id));
	}

	#[test]
	fn complete_task_snapshot_supersedes_task_copies_in_old_months() {
		let (_dir, path) = db();
		let mut task = super::super::sample_snapshot().events.remove(0);
		task.id = "task:deleted-remotely".into();
		task.calendar_id = "tasks:list".into();
		let day = task.start.date_naive();
		let mut snapshot = super::super::sample_snapshot();
		snapshot.events = vec![task.clone()];
		super::super::repository::seed(&path, &snapshot, &[day], 0);
		super::super::repository::save_tasks(&path, &[], true).unwrap();
		assert!(
			!super::super::repository::read(&path, &[day], 0)
				.unwrap()
				.snapshot
				.events
				.iter()
				.any(Event::is_task)
		);
	}

	/// A task made here is known by the ID it was created under long after
	/// Google has given it its own. Scheduled, it must become the event shown:
	/// otherwise the next edit of what is shown (laying out its block, say)
	/// creates that event too, a second copy of the task.
	#[test]
	fn a_task_leaving_google_tasks_becomes_the_event_shown() {
		use std::{cell::RefCell, rc::Rc};
		let settings = CalendarSettings {
			app_calendar: Some("app".into()),
			..Default::default()
		};
		let path = task_db::path().unwrap();
		let name = |local: &str, remote: &str| {
			task_db::open()
				.unwrap()
				.connection()
				.execute(
					"INSERT INTO google_id_map(local,remote,calendar) VALUES(?1,?2,'tasks:inbox')",
					params![local, remote],
				)
				.unwrap();
		};
		let undated = at_clock(crate::timeblocking::UNDATED, 0, 0);
		let day = NaiveDate::from_ymd_opt(2030, 11, 20).unwrap();
		// Google named the task long ago, or only once the edit was
		// recorded, before it is sent.
		for (n, named_before) in [(1, true), (2, false)] {
			let local = format!("created-here-{n}");
			let remote = format!("named-by-google-{n}");
			let task = Event {
				id: ids::event_id(&local),
				calendar_id: "tasks:inbox".into(),
				title: "Fix phone alarms".into(),
				start: undated,
				end: undated + chrono::Duration::days(1),
				all_day: true,
				color: colors::TASK,
				completed: false,
				details: Details {
					task_data: Some(task_db::TaskData {
						id: 917_000 + n,
						metadata: Default::default(),
					}),
					..Default::default()
				},
			};
			if named_before {
				name(&local, &remote);
			}
			let (shown, job) =
				task_edit_job(task, &settings, task_edit::Change::Day(day), 0).unwrap();
			if !named_before {
				name(&local, &remote);
			}
			// Named after the ID Google knows it by when there is one, so
			// each move from the task lists makes an event of its own.
			let named_after = if named_before { &remote } else { &local };
			assert_eq!(
				shown.id,
				super::super::calendar_tasks::scheduled_id(
					917_000 + n,
					&ids::event_id(named_after)
				)
			);

			let Job::TaskEdit {
				task,
				change,
				order,
				scheduled_as,
			} = remapped(&path, job).unwrap()
			else {
				unreachable!()
			};
			assert_eq!(task.id, ids::event_id(&remote), "sent as Google knows it");
			let created = Rc::new(RefCell::new(Vec::new()));
			let (seen, expected) = (created.clone(), shown.id.clone());
			let sent = api::with_transport(
				Box::new(move |method, url, body| match method {
					"PATCH" => {
						assert!(url.ends_with(&format!("/app/events/{expected}")), "{url}");
						Err((404, "Not Found".into()))
					}
					"POST" => {
						let body: serde_json::Value = serde_json::from_str(body.unwrap()).unwrap();
						seen.borrow_mut()
							.push(body["id"].as_str().unwrap().to_owned());
						Ok("{}".into())
					}
					"DELETE" => {
						assert!(
							url.ends_with(&format!("/tasks/named-by-google-{n}")),
							"{url}"
						);
						Ok(String::new())
					}
					_ => panic!("unexpected {method} {url}"),
				}),
				|| {
					task_edit::send_from(
						task,
						&settings,
						change,
						order,
						"token",
						&ids::event_id(&local),
						scheduled_as.as_deref(),
					)
				},
			)
			.unwrap();
			assert_eq!(sent.id, shown.id);
			assert_eq!(*created.borrow(), std::slice::from_ref(&shown.id));
		}
	}

	#[test]
	fn a_repeating_occurrence_leaving_its_block_becomes_a_task_of_its_own() {
		let settings = CalendarSettings {
			app_calendar: Some("app".into()),
			..Default::default()
		};
		let start = at_clock(NaiveDate::from_ymd_opt(2030, 11, 4).unwrap(), 9, 0);
		let occurrence = |n: u32, block_series: Option<&str>| Event {
			id: format!("ttrepeat{n}_20301104T170000Z"),
			calendar_id: "app".into(),
			title: "Inbox zero".into(),
			start,
			end: start + chrono::Duration::minutes(30),
			all_day: false,
			color: colors::TASK,
			completed: false,
			details: Details {
				recurring_event_id: Some(format!("ttrepeat{n}")),
				task_data: Some(task_db::TaskData {
					id: 424_200 + i64::from(n),
					metadata: crate::timeblocking::Metadata {
						block_series: block_series.map(str::to_owned),
						block: Some("app/block_x".into()),
						minutes: 30,
						order: 7,
						..Default::default()
					},
				}),
				..Default::default()
			},
		};
		let path = task_db::path().unwrap();
		let gone = |event: &Event| {
			let mut fetched = vec![event.clone()];
			overlay(&path, &mut fetched, None).unwrap();
			!fetched.iter().any(|shown| shown.id == event.id)
		};

		// Out of its block: a task of its own that day.
		let first = occurrence(1, Some("app/block"));
		let alone = edit_task(first.clone(), &settings, task_edit::Change::Unassign, 0).unwrap();
		assert_ne!(alone.id, first.id);
		assert!(alone.details.recurring_event_id.is_none());
		assert!(alone.all_day && alone.start.date_naive() == start.date_naive());
		let meta = crate::timeblocking::metadata(&alone);
		assert!(meta.block.is_none() && meta.block_series.is_none());
		assert_eq!((meta.minutes, alone.title.as_str()), (30, "Inbox zero"));
		assert!(gone(&first), "the occurrence is deleted");

		// Into another block: a one-off there.
		let second = occurrence(2, Some("app/block"));
		let later = start + chrono::Duration::hours(3);
		let change = task_edit::Change::Block("app/other".into(), later, later);
		let placed = edit_task(second.clone(), &settings, change, 0).unwrap();
		assert!(placed.details.recurring_event_id.is_none());
		assert_eq!(
			crate::timeblocking::metadata(&placed).block.as_deref(),
			Some("app/other")
		);
		assert!(gone(&second));

		// A task with a repeat of its own goes into a block as a one-off.
		let own = occurrence(3, None);
		let change = task_edit::Change::Block("app/other".into(), later, later);
		let placed = edit_task(own.clone(), &settings, change, 0).unwrap();
		assert!(placed.details.recurring_event_id.is_none());
		assert!(gone(&own));

		// Laid out again inside its block, it keeps repeating with it.
		let fourth = occurrence(4, Some("app/block"));
		let change = task_edit::Change::Reflow(later, later + chrono::Duration::minutes(30));
		let kept = edit_task(fourth.clone(), &settings, change, 0).unwrap();
		assert_eq!(kept.id, fourth.id);
		assert!(crate::timeblocking::is_follower(&kept));

		// Something that repeats already cannot also repeat with a block.
		let join = task_edit::Change::JoinBlockSeries {
			calendar: "app".into(),
			series: "block".into(),
			from: start,
		};
		assert!(edit_task(occurrence(5, None), &settings, join, 0).is_err());
	}

	fn delete_job(event: &Event, scope: SaveScope) -> Job {
		Job::Delete {
			calendar: event.calendar_id.clone(),
			id: event.id.clone(),
			scope,
			notify: false,
			with_tasks: None,
		}
	}
	/// The IDs shown, and of those the ones shown locked.
	fn shown_and_locked(events: &[Event]) -> (Vec<&str>, Vec<&str>) {
		let ids = |locked: bool| {
			events
				.iter()
				.filter(|e| !locked || e.details.sending)
				.map(|e| e.id.as_str())
				.collect()
		};
		(ids(false), ids(true))
	}
	#[test]
	fn a_deletion_shows_the_item_locked_until_google_confirms_it() {
		let (_dir, path) = db();
		let event = super::super::sample_snapshot().events.remove(0);
		let delete = delete_job(&event, SaveScope::Current);
		let mut writes = record_in(&path, delete, None, &event.calendar_id, &event.id).unwrap();
		let mut fetched = vec![event.clone()];
		overlay(&path, &mut fetched, None).unwrap();
		assert_eq!(fetched.len(), 1);
		assert!(fetched[0].details.sending);
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		overlay(&path, &mut fetched, None).unwrap();
		assert!(fetched.is_empty());
		let mut fetched = vec![event];
		overlay(&path, &mut fetched, None).unwrap();
		assert!(fetched.is_empty());
	}
	#[test]
	fn google_confirmations_are_stored_in_utc() {
		let (_dir, path) = db();
		let event = super::super::sample_snapshot().events.remove(0);
		let delete = delete_job(&event, SaveScope::Current);
		let mut writes = record_in(&path, delete, None, &event.calendar_id, &event.id).unwrap();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		let acknowledged: String = task_db::Database::open(&path)
			.unwrap()
			.connection()
			.query_row("SELECT acknowledged_at FROM google_entities", [], |r| {
				r.get(0)
			})
			.unwrap();
		let offset = DateTime::parse_from_rfc3339(&acknowledged)
			.unwrap()
			.offset()
			.local_minus_utc();
		assert_eq!(offset, 0, "{acknowledged}");
	}
	#[test]
	fn delete_and_series_records_settle_by_instant_whatever_the_offset() {
		let (_dir, path) = db();
		let mut db = task_db::Database::open(&path).unwrap();
		let tx = db.connection().transaction().unwrap();
		let event = super::super::sample_snapshot().events.remove(0);
		let series_edit = || SeriesEdit {
			scope: SaveScope::All,
			original: Box::new(event.clone()),
		};
		let now = crate::clock::utc_now();
		let west = chrono::FixedOffset::west_opt(5 * 3600).unwrap();
		let east = chrono::FixedOffset::east_opt(10 * 3600).unwrap();
		// Confirmed moments ago, written west of UTC, so still settling; and
		// confirmed long ago, written east of it, so settled.
		let recent = key("primary", "recent");
		let old = key("primary", "old");
		for (entity, at) in [
			(
				&recent,
				(now - chrono::Duration::seconds(30)).with_timezone(&west),
			),
			(
				&old,
				(now - chrono::Duration::minutes(10)).with_timezone(&east),
			),
		] {
			tx.execute(
				"INSERT INTO google_entities(calendar_id,event_id,event,acknowledged_at) VALUES(?1,?2,NULL,?3)",
				params![columns(entity).0, columns(entity).1, at.to_rfc3339()],
			)
			.unwrap();
			write_delete(&tx, entity, Some(Deleting::Task)).unwrap();
			write_series_edit(&tx, entity, series_edit()).unwrap();
		}
		// The next write forgets the records of rows that have settled.
		let next = key("primary", "next");
		write_delete(&tx, &next, Some(Deleting::Task)).unwrap();
		write_series_edit(&tx, &next, series_edit()).unwrap();
		let sorted = |mut keys: Vec<String>| {
			keys.sort();
			keys
		};
		let expected = sorted(vec![recent, next]);
		let deletes = sorted(read_deletes(&tx).unwrap().into_keys().collect());
		assert_eq!(deletes, expected);
		let edits = read_records::<SeriesEdit>(&tx, SERIES_EDITS).unwrap();
		assert_eq!(sorted(edits.into_keys().collect()), expected);
	}
	#[test]
	fn a_refused_deletion_unlocks_the_item() {
		let (_dir, path) = db();
		let event = super::super::sample_snapshot().events.remove(0);
		let delete = delete_job(&event, SaveScope::Current);
		let mut writes = record_in(&path, delete, None, &event.calendar_id, &event.id).unwrap();
		let mut shown = vec![event.clone()];
		overlay(&path, &mut shown, None).unwrap();
		assert!(shown[0].details.sending);
		send_in(&path, writes.remove(0), |_| {
			Err(google::GoogleError::from_status(
				"Google Calendar",
				500,
				"Server Error",
			))
		})
		.unwrap();
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown, [event]);
	}
	#[test]
	fn deleting_part_of_a_series_locks_every_occurrence_it_deletes() {
		let occurrences = |series: &str| -> Vec<Event> {
			(0..3)
				.map(|day| {
					let mut event = occurrence_at(series, 9, 0);
					event.start += chrono::Duration::days(day);
					event.end += chrono::Duration::days(day);
					event.details.original_start = Some(event.start);
					event.id = format!(
						"{series}_{}",
						event.start.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")
					);
					event
				})
				.collect()
		};
		// Deletes the middle occurrence with `scope`, alongside an unrelated
		// series, and returns what is shown and locked while it is sent,
		// then what is shown once Google confirms it.
		let run = |scope| {
			let (_dir, path) = db();
			let series = occurrences("series");
			let mut shown: Vec<Event> =
				series.iter().cloned().chain(occurrences("other")).collect();
			let middle = &series[1];
			let mut writes = record_in(
				&path,
				delete_job(middle, scope),
				None,
				&middle.calendar_id,
				&middle.id,
			)
			.unwrap();
			overlay(&path, &mut shown, None).unwrap();
			let (all, locked) = shown_and_locked(&shown);
			assert_eq!(all.len(), 6, "nothing leaves before Google confirms");
			let locked: Vec<String> = locked.into_iter().map(str::to_owned).collect();
			send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
			overlay(&path, &mut shown, None).unwrap();
			let (left, still_locked) = shown_and_locked(&shown);
			assert!(still_locked.is_empty());
			let left: Vec<String> = left.into_iter().map(str::to_owned).collect();
			(series, locked, left)
		};
		let ids = |events: &[Event]| events.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
		let (series, locked, left) = run(SaveScope::Current);
		assert_eq!(locked, [series[1].id.clone()]);
		assert_eq!(left.len(), 5);
		let (series, locked, left) = run(SaveScope::CurrentAndFuture);
		assert_eq!(locked, ids(&series[1..]));
		assert_eq!(left.len(), 4);
		assert!(left.contains(&series[0].id));
		let (series, locked, left) = run(SaveScope::All);
		assert_eq!(locked, ids(&series));
		assert!(left.iter().all(|id| id.starts_with("other_")));
	}
	/// Three daily occurrences of `series`, from 2026-11-12 at 9:00.
	fn daily_occurrences(series: &str) -> Vec<Event> {
		(0..3)
			.map(|day| {
				let mut event = occurrence_at(series, 9, 0);
				event.start += chrono::Duration::days(day);
				event.end += chrono::Duration::days(day);
				event.details.original_start = Some(event.start);
				event.id = format!(
					"{series}_{}",
					event.start.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")
				);
				event
			})
			.collect()
	}
	fn retime_job(original: &Event, moved: &Event, scope: SaveScope) -> Job {
		Job::Edit {
			original: Box::new(original.clone()),
			draft: EditDraft::from_event(moved),
			scope,
			description: String::new(),
			color: None,
		}
	}
	#[test]
	fn editing_part_of_a_series_locks_every_occurrence_it_changes_until_settled() {
		// Retimes the middle occurrence with `scope`, alongside an unrelated
		// series, and returns the IDs locked while it is sent, once Google
		// has answered but the series is not yet back, and once it is.
		let run = |scope| {
			let (_dir, path) = db();
			let series = daily_occurrences("series");
			let mut shown: Vec<Event> = series
				.iter()
				.cloned()
				.chain(daily_occurrences("other"))
				.collect();
			let middle = &series[1];
			let mut moved = middle.clone();
			moved.start += chrono::Duration::hours(1);
			moved.end += chrono::Duration::hours(1);
			let mut writes = record_in(
				&path,
				retime_job(middle, &moved, scope),
				Some(&moved),
				&middle.calendar_id,
				&middle.id,
			)
			.unwrap();
			let locked = |shown: &mut Vec<Event>| {
				overlay(&path, shown, None).unwrap();
				assert_eq!(shown.len(), 6);
				let mut ids: Vec<String> = shown_and_locked(shown)
					.1
					.into_iter()
					.map(str::to_owned)
					.collect();
				ids.sort();
				ids
			};
			let sending = locked(&mut shown);
			let entity = writes[0].entity.clone();
			send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
			let answered = locked(&mut shown);
			settle_series(&path, &entity).unwrap();
			let settled = locked(&mut shown);
			(series, sending, answered, settled)
		};
		let ids = |events: &[Event]| events.iter().map(|e| e.id.clone()).collect::<Vec<_>>();

		let (series, sending, answered, settled) = run(SaveScope::Current);
		assert_eq!(sending, [series[1].id.clone()]);
		assert!(answered.is_empty());
		assert!(settled.is_empty());

		let (series, sending, answered, settled) = run(SaveScope::CurrentAndFuture);
		assert_eq!(sending, ids(&series[1..]));
		// Google has the edit, but the occurrences shown are still the old
		// ones (or, for the one edited, under its old ID) until the series
		// is fetched again.
		assert_eq!(answered, sending);
		assert!(settled.is_empty());

		let (series, sending, answered, settled) = run(SaveScope::All);
		assert_eq!(sending, ids(&series));
		assert_eq!(answered, sending);
		assert!(settled.is_empty());
	}
	#[test]
	fn answering_a_whole_series_locks_every_occurrence_until_it_is_back() {
		// Answers the first occurrence, for its series or on its own, and
		// returns the IDs locked while it is sent, once Google has answered
		// but the series is not yet back, and once it is.
		let run = |series_id: Option<&str>| {
			let (_dir, path) = db();
			let series = daily_occurrences("series");
			let mut shown: Vec<Event> = series
				.iter()
				.cloned()
				.chain(daily_occurrences("other"))
				.collect();
			let mut answered = series[0].clone();
			answered.details.attendance.own_email = Some("me@example.com".into());
			let job = Job::Reply {
				event: answered.clone(),
				email: "me@example.com".into(),
				response: meeting::Response::Accepted,
				series: series_id.map(str::to_owned),
			};
			let mut writes = record_in(
				&path,
				job,
				Some(&answered),
				&answered.calendar_id,
				&answered.id,
			)
			.unwrap();
			let locked = |shown: &mut Vec<Event>| {
				overlay(&path, shown, None).unwrap();
				let mut ids: Vec<String> = shown_and_locked(shown)
					.1
					.into_iter()
					.map(str::to_owned)
					.collect();
				ids.sort();
				ids
			};
			let sending = locked(&mut shown);
			let entity = writes[0].entity.clone();
			send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
			let confirmed = locked(&mut shown);
			settle_series(&path, &entity).unwrap();
			let settled = locked(&mut shown);
			(series, sending, confirmed, settled)
		};
		let ids = |events: &[Event]| events.iter().map(|e| e.id.clone()).collect::<Vec<_>>();

		let (series, sending, confirmed, settled) = run(None);
		assert_eq!(sending, [series[0].id.clone()]);
		assert!(confirmed.is_empty());
		assert!(settled.is_empty());

		// Google's answer is the master alone: every occurrence stays locked
		// until the series is fetched back, not only until Google answers.
		let (series, sending, confirmed, settled) = run(Some("series"));
		assert_eq!(sending, ids(&series));
		assert_eq!(confirmed, sending);
		assert!(settled.is_empty());
	}
	#[test]
	fn only_a_series_answer_is_told_after_the_series_is_back() {
		let reply = |series: Option<&str>| Write {
			entity: "calendar/event".into(),
			label: String::new(),
			job: Job::Reply {
				event: super::super::sample_snapshot().events.remove(0),
				email: "me@example.com".into(),
				response: meeting::Response::Accepted,
				series: series.map(str::to_owned),
			},
			done: Some(mpsc::channel().0),
		};
		let mut one = reply(None);
		assert!(deferred_answer(&mut one).is_none());
		let mut whole = reply(Some("series"));
		let (_caller, answer) = deferred_answer(&mut whole).expect("deferred");
		// The write now answers the worker, which tells the caller later.
		whole.done.unwrap().send(Ok(())).unwrap();
		assert_eq!(answer.try_recv(), Ok(Ok(())));
	}
	#[test]
	fn a_series_unlocks_when_its_confirmed_occurrences_are_installed() {
		let (_dir, path) = db();
		let series = daily_occurrences("series");
		let mut moved = series[0].clone();
		moved.start += chrono::Duration::hours(1);
		moved.end += chrono::Duration::hours(1);
		let mut writes = record_in(
			&path,
			retime_job(&series[0], &moved, SaveScope::All),
			Some(&moved),
			&moved.calendar_id,
			&moved.id,
		)
		.unwrap();
		let entity = writes[0].entity.clone();
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		// A fetch begun since shows the series as Google has it now.
		let mut fetched = series[1..].to_vec();
		let after = crate::clock::now() + chrono::Duration::seconds(1);
		overlay(&path, &mut fetched, Some(after)).unwrap();
		assert!(fetched.iter().any(|event| event.details.sending));
		settle_series(&path, &entity).unwrap();
		overlay(&path, &mut fetched, None).unwrap();
		assert!(fetched.iter().all(|e| !e.details.sending));
	}
	#[test]
	fn a_refused_series_edit_unlocks_its_occurrences() {
		let (_dir, path) = db();
		let series = daily_occurrences("series");
		let mut moved = series[0].clone();
		moved.title = "renamed".into();
		let mut writes = record_in(
			&path,
			retime_job(&series[0], &moved, SaveScope::All),
			Some(&moved),
			&moved.calendar_id,
			&moved.id,
		)
		.unwrap();
		let mut shown = series.clone();
		overlay(&path, &mut shown, None).unwrap();
		assert!(shown.iter().all(|e| e.details.sending));
		send_in(&path, writes.remove(0), |_| {
			Err(google::GoogleError::from_status(
				"Google Calendar",
				500,
				"Server Error",
			))
		})
		.unwrap();
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown.len(), 3);
		assert!(shown.iter().all(|e| !e.details.sending));
	}
	#[test]
	fn editing_a_block_series_locks_the_tasks_repeating_with_it() {
		let day = |d| NaiveDate::from_ymd_opt(2030, 11, d).unwrap();
		let occurrence = |series: &str, d| {
			let mut event = super::super::sample_snapshot().events.remove(0);
			event.calendar_id = "app".into();
			event.all_day = false;
			event.start = at_clock(day(d), 9, 0);
			event.end = event.start + chrono::Duration::hours(1);
			event.details.recurring_event_id = Some(series.into());
			event.details.original_start = Some(event.start);
			event.id = format!(
				"{series}_{}",
				event.start.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")
			);
			event
		};
		let block = occurrence("blockseries", 5);
		let followers: Vec<Event> = [4, 5, 6]
			.into_iter()
			.map(|d| {
				let mut task = occurrence("followseries", d);
				task.details.task_data = Some(task_db::TaskData {
					id: 7,
					metadata: crate::timeblocking::Metadata {
						block_series: Some("app/blockseries".into()),
						..Default::default()
					},
				});
				task
			})
			.collect();
		let locked = |scope| {
			let (_dir, path) = db();
			let mut moved = block.clone();
			moved.start += chrono::Duration::hours(1);
			moved.end += chrono::Duration::hours(1);
			record_in(
				&path,
				retime_job(&block, &moved, scope),
				Some(&moved),
				"app",
				&block.id,
			)
			.unwrap();
			let mut shown = followers.clone();
			overlay(&path, &mut shown, None).unwrap();
			let mut days: Vec<NaiveDate> = shown
				.iter()
				.filter(|e| e.details.task_data.is_some() && e.details.sending)
				.map(|e| e.start.date_naive())
				.collect();
			days.sort();
			days
		};
		assert!(locked(SaveScope::Current).is_empty());
		assert_eq!(locked(SaveScope::CurrentAndFuture), [day(5), day(6)]);
		assert_eq!(locked(SaveScope::All), [day(4), day(5), day(6)]);
	}
	#[test]
	fn deleting_a_series_by_its_master_locks_its_occurrences() {
		let (_dir, path) = db();
		let occurrence = occurrence_at("habit", 9, 0);
		let mut master = occurrence.clone();
		master.id = "habit".into();
		master.details.recurring_event_id = None;
		let other = occurrence_at("other", 9, 0);
		let mut shown = vec![occurrence.clone(), other.clone()];
		record_in(
			&path,
			delete_job(&master, SaveScope::All),
			None,
			&master.calendar_id,
			&master.id,
		)
		.unwrap();
		overlay(&path, &mut shown, None).unwrap();
		assert_eq!(shown_and_locked(&shown).1, [occurrence.id.as_str()]);
	}
	#[test]
	fn a_deleted_task_is_locked_wherever_it_shows() {
		let (_dir, path) = db();
		let mut task = super::super::sample_snapshot().events.remove(0);
		task.id = "task:gone".into();
		task.calendar_id = "tasks:list".into();
		let mut stale = task.clone();
		stale.calendar_id = "tasks:old-list".into();
		let job = Job::DeleteTask {
			task: task.clone(),
			calendar: None,
		};
		let mut writes = record_in(&path, job, None, &task.calendar_id, &task.id).unwrap();
		let mut shown = vec![task, stale];
		overlay(&path, &mut shown, None).unwrap();
		assert!(shown.iter().all(|e| e.details.sending));
		send_in(&path, writes.remove(0), |_| Ok(None)).unwrap();
		overlay(&path, &mut shown, None).unwrap();
		assert!(shown.is_empty());
	}
	#[test]
	fn task_id_changes_are_resolved_through_multiple_moves() {
		let (_dir, path) = db();
		let (local, write) = edit(&path, "first");
		let local_id = local.id.clone();
		send_in(&path, write, |_| {
			Ok(Some((
				local_id.clone(),
				"remote-one".into(),
				"first-list".into(),
			)))
		})
		.unwrap();
		let (_, write) = edit(&path, "second");
		send_in(&path, write, |job| {
			let Job::Edit { original, .. } = job else {
				panic!("expected edit")
			};
			assert_eq!(original.id, "remote-one");
			assert_eq!(original.calendar_id, "first-list");
			Ok(Some((
				"remote-one".into(),
				"remote-two".into(),
				"second-list".into(),
			)))
		})
		.unwrap();
		let (_, write) = edit(&path, "third");
		send_in(&path, write, |job| {
			let Job::Edit { original, .. } = job else {
				panic!("expected edit")
			};
			assert_eq!(original.id, "remote-two");
			assert_eq!(original.calendar_id, "second-list");
			Ok(None)
		})
		.unwrap();
		let mut remote = local.clone();
		remote.id = "remote-two".into();
		remote.calendar_id = "second-list".into();
		let mut fetched = vec![remote];
		overlay(&path, &mut fetched, None).unwrap();
		assert_eq!(fetched.len(), 1);
		assert_eq!(fetched[0].id, local_id);
		assert_eq!(fetched[0].title, "third");
	}
	#[test]
	fn confirmed_remote_changes_update_the_disk_projection_and_reject_older_fetches() {
		let (_dir, path) = db();
		let (mut remote, write) = edit(&path, "local edit");
		send_in(&path, write, |_| Ok(None)).unwrap();
		let fetched = crate::clock::now() + chrono::Duration::seconds(1);
		remote.title = "later Google edit".into();
		let mut events = vec![remote.clone()];
		overlay(&path, &mut events, Some(fetched)).unwrap();
		observe_range(
			&path,
			&events,
			remote.start.date_naive(),
			remote.end.date_naive(),
			fetched,
			0,
			true,
		)
		.unwrap();
		let mut old = vec![remote.clone()];
		old[0].title = "stale response".into();
		overlay(
			&path,
			&mut old,
			Some(fetched - chrono::Duration::seconds(2)),
		)
		.unwrap();
		assert_eq!(old[0].title, "later Google edit");
		let mut offline = Vec::new();
		overlay(&path, &mut offline, None).unwrap();
		assert_eq!(offline[0].title, "later Google edit");
	}
	#[test]
	fn committed_edits_are_visible_without_a_google_refresh() {
		let (_dir, path) = db();
		let snapshot = super::super::sample_snapshot();
		let mut store = Store::with_snapshot(snapshot);
		store.restore(Some(path.clone()));
		let (latest, _) = edit(&path, "immediate edit");
		store.select_range(&[store.day]);
		let shown = store.event(&latest.id).unwrap();
		assert_eq!(shown.title, "immediate edit");
		assert!(shown.details.sending);
	}
}
