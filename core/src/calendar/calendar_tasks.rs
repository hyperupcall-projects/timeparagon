//! Scheduled tasks are Calendar events. Google Tasks holds only undated work.
use super::{Event, api, ids, scheduled};
use crate::{
	config::CalendarSettings,
	task_edit::{Change, reset_repeat_source},
	timeblocking as tb,
};
use chrono::{Duration, Local, TimeZone};
use serde_json::{Value, json};

/// A calendar task that is a series' master, so a write to it changes every
/// occurrence.
fn is_series(task: &Event) -> bool {
	task.details.recurring_event_id.is_none() && !task.details.recurrence.is_empty()
}

pub fn event_url(event: &Event) -> String {
	format!(
		"{}/{}/events/{}",
		api::EVENTS,
		urlencoding::encode(&event.calendar_id),
		urlencoding::encode(&event.id)
	)
}

pub fn body(task: &Event) -> Result<Value, String> {
	let data = task
		.details
		.task_data
		.as_ref()
		.ok_or("Missing task metadata")?;
	let mut body = json!({
		"summary": task.title, "description": task.details.description,
		"extendedProperties": {"private": {
			"ttKind":"task",
			"ttCompleted":task.completed.to_string(),
			"ttLabels":serde_json::to_string(&task.details.labels).map_err(|e|e.to_string())?
		}}
	});
	super::colors::write(
		&mut body,
		data.metadata
			.color
			.as_deref()
			.or(task.details.color_id.as_deref()),
	);
	write_data(&mut body, data)?;
	super::projects::write(&mut body, &task.details.projects)?;
	task.details.options.write(&mut body)?;
	// Writes are PATCHes, which merge into Google's `start`/`end` objects, so
	// the other form is cleared explicitly: an all-day task moved into a time
	// block would otherwise keep its `date` beside the new `dateTime`, which
	// Google rejects as "Invalid start time".
	if task.all_day {
		body["start"] =
			json!({"date":task.start.date_naive().to_string(),"dateTime":null,"timeZone":null});
		body["end"] =
			json!({"date":task.end.date_naive().to_string(),"dateTime":null,"timeZone":null});
	} else {
		let zone = iana_time_zone::get_timezone().map_err(|e| e.to_string())?;
		body["start"] = json!({"dateTime":task.start.to_rfc3339(),"timeZone":zone,"date":null});
		body["end"] = json!({"dateTime":task.end.to_rfc3339(),"timeZone":zone,"date":null});
	}
	// A task joining a block series has no rule here until Google's is read
	// while sending, so an earlier queued edit must not clear it.
	let awaiting_rule = task.details.recurrence.is_empty() && data.metadata.block_series.is_some();
	if task.details.recurring_event_id.is_none() && !awaiting_rule {
		body["recurrence"] = json!(task.details.recurrence);
	}
	Ok(body)
}

pub fn apply(
	mut task: Event,
	settings: &CalendarSettings,
	change: &Change,
	order: i64,
) -> Result<Event, String> {
	let planned = tb::is_assigned(&task) || tb::repeats_with_block(&task);
	let mut data = task
		.details
		.task_data
		.take()
		.ok_or("Missing task metadata")?;
	// An occurrence repeating with a block only ever leaves it as a task of
	// its own (see `operations::edit_task`), so it keeps its series here.
	let follower =
		task.details.recurring_event_id.is_some() && data.metadata.block_series.is_some();
	if !follower {
		reset_repeat_source(&mut data.metadata, change);
	}
	// A timed change that sets "All-day combined" is otherwise a time change.
	let time;
	let change = match change {
		Change::Timed {
			start,
			end,
			all_day_combined,
		} => {
			data.metadata.all_day_combined = *all_day_combined;
			time = Change::Time(*start, *end);
			&time
		}
		change => change,
	};
	match change {
		Change::Timed { .. } => {}
		Change::Color(v) => {
			data.metadata.color = Some(v.clone().unwrap_or_default());
			task.details.color_id = data.metadata.color.clone();
		}
		Change::Title(v) => task.title = v.clone(),
		Change::Description(v) => task.details.description = v.clone(),
		Change::Estimate(v) => {
			data.metadata.minutes = *v;
			if !task.all_day && *v > 0 {
				task.end = task.start + Duration::minutes(i64::from(*v));
			}
		}
		Change::Projects(v) => data.metadata.projects = v.clone(),
		Change::Labels(v) => data.metadata.labels = v.clone(),
		Change::Priority(v) => data.metadata.priority = *v,
		Change::Location(v) => data.metadata.location = *v,
		Change::Deadline(v) => data.metadata.deadline = *v,
		Change::BacklogSection(v) => data.metadata.backlog_section = *v,
		Change::JoinBlockSeries {
			calendar,
			series,
			from,
		} => {
			data.metadata.block_series = Some(format!("{calendar}/{series}"));
			if task.details.recurring_event_id.is_none() {
				// Anchor the rule to the block, even when reflow has put this
				// task after midnight. Each occurrence is laid out separately.
				let duration = task.end - task.start;
				task.start =
					tb::membership::repeat_start(*from, task.start, settings.day_start_hour());
				task.end = task.start + duration;
			}
		}
		Change::Time(start, end) | Change::Reflow(start, end) | Change::Block(_, start, end) => {
			if let Change::Block(key, _, _) = change {
				data.metadata.block = Some(key.clone());
				data.metadata.order = order;
				task.end = *start
					+ Duration::minutes(i64::from(if data.metadata.minutes == 0 {
						30
					} else {
						data.metadata.minutes
					}));
			} else {
				if matches!(change, Change::Time(..)) {
					data.metadata.block = None;
					data.metadata.minutes = (*end - *start).num_minutes().clamp(0, 10080) as u32;
				}
				task.end = *end;
			}
			task.start = *start;
			task.all_day = false;
		}
		Change::Repeat(rule) => {
			if task.details.recurring_event_id.is_some() {
				return Err(
					"This is one occurrence of a repeating task. Change how the whole series repeats instead".into(),
				);
			}
			if planned {
				return Err("A task in a time block repeats with its block. Take it out of the block to give it a repeat of its own".into());
			}
			// A repeat needs a first day: a task with none starts today.
			if task.start.date_naive() == tb::UNDATED {
				let day = super::day_at(crate::clock::now(), settings.day_start_hour());
				task.start = Local
					.from_local_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
					.earliest()
					.ok_or("Invalid local date")?;
				task.end = task.start + Duration::days(1);
				task.all_day = true;
				data.metadata.all_day_combined = false;
			}
			let anchor = task.start.date_naive();
			task.details.recurrence = if task.all_day {
				rule.all_day_lines_at(anchor)?
			} else {
				rule.lines_at(anchor, task.start.time())?
			};
		}
		Change::Reorder(block, order, day) => {
			data.metadata.block = block.clone();
			data.metadata.order = *order;
			if task.start.date_naive() == tb::UNDATED {
				task.start = Local
					.from_local_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
					.earliest()
					.ok_or("Invalid date")?;
				task.end = task.start + Duration::days(1);
			}
		}
		Change::Day(_)
		| Change::Unassign
		| Change::ClearSchedule
		| Change::Inbox
		| Change::Triaged
		| Change::Backlog(_) => {
			let day = match change {
				Change::Day(day) => *day,
				Change::Unassign => task.start.date_naive(),
				_ => tb::UNDATED,
			};
			task.start = Local
				.from_local_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
				.earliest()
				.ok_or("Invalid local date")?;
			task.end = task.start + Duration::days(1);
			task.all_day = true;
			data.metadata.block = None;
			data.metadata.all_day_combined = false;
			if let Change::Backlog(Some(section)) = change {
				data.metadata.backlog_section = *section;
			}
			if day == tb::UNDATED {
				let list = match change {
					Change::Triaged => settings.triaged_list.as_deref(),
					Change::Backlog(_) => settings.backlog_list.as_deref(),
					_ => settings.inbox_list.as_deref(),
				};
				if task.task_ref().is_none() {
					task.id = ids::event_id(&format!("tt{:032x}", data.id));
				}
				task.calendar_id = ids::calendar_id(list.unwrap_or(match change {
					Change::Triaged => "local-triaged",
					Change::Backlog(_) => "local-backlog",
					_ => "local-inbox",
				}));
			}
		}
	}
	if task.start.date_naive() != tb::UNDATED && task.task_ref().is_some() {
		task.id = scheduled_id(data.id, &task.id);
		task.calendar_id = settings
			.app_calendar
			.clone()
			.unwrap_or_else(|| "local-calendar".into());
		task.details.link.clear();
	}
	task.details.projects = data.metadata.projects.clone();
	task.details.labels = data.metadata.labels.clone();
	task.details.task_data = Some(data);
	Ok(task)
}

/// The Calendar event task `task` becomes when it leaves Google Tasks, named
/// after the Google Task it leaves (`google_task`, as an event ID): each move
/// makes an event of its own, and every device making the same move names it
/// alike.
pub fn scheduled_id(task: i64, google_task: &str) -> String {
	use sha2::{Digest, Sha256};
	let digest = Sha256::digest(format!("{task}/{google_task}").as_bytes());
	let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
	format!("tt{}", &hex[..32])
}

pub fn remove(token: &str, url: &str) -> Result<(), String> {
	match scheduled::request("DELETE", url, token, None) {
		Ok(_) => Ok(()),
		Err(e) if matches!(e.status, Some(404 | 410)) => Ok(()),
		Err(e) => Err(e.message),
	}
}

/// Writes a dated task's event. Only `create` makes one Google does not have.
fn write_event(
	token: &str,
	saved: &mut Event,
	settings: &CalendarSettings,
	create: bool,
) -> Result<(), String> {
	if saved.calendar_id == "local-calendar" {
		saved.calendar_id = settings
			.app_calendar
			.clone()
			.map(Ok)
			.unwrap_or_else(|| scheduled::app_calendar(token))?;
	}
	let url = event_url(saved);
	if create {
		return scheduled::upsert_at(
			token,
			&url,
			&format!(
				"{}/{}/events",
				api::EVENTS,
				urlencoding::encode(&saved.calendar_id)
			),
			&saved.id,
			body(saved)?,
		);
	}
	match scheduled::request("PATCH", &url, token, Some(&body(saved)?)) {
		Ok(_) => Ok(()),
		Err(e) if matches!(e.status, Some(404 | 410)) => {
			Err(format!("“{}” is no longer on Google Calendar", saved.title))
		}
		Err(e) => Err(e.message),
	}
}

/// Creates a new dated task's event.
pub fn create(token: &str, task: &mut Event, settings: &CalendarSettings) -> Result<(), String> {
	write_event(token, task, settings, true)?;
	if is_series(task) {
		super::series::note(&task.calendar_id, &task.id, vec![task.calendar_id.clone()]);
	}
	Ok(())
}

pub fn persist(
	token: &str,
	original: &Event,
	saved: &mut Event,
	settings: &CalendarSettings,
) -> Result<(), String> {
	if saved.task_ref().is_none() {
		// Only a task arriving from Google Tasks becomes a new event. Any
		// other write is to an event Google has: making one it does not
		// have (deleted elsewhere, or a copy shown here that was never
		// made) would put a second copy of the task on the calendar.
		write_event(token, saved, settings, original.task_ref().is_some())?;
		if original.task_ref().is_some() {
			remove(token, &crate::task_edit::task_url(original)?)?;
		}
		// A task that is, or has just stopped being, a series of its own
		// (joining a block's series, say) changed on other days too.
		if is_series(saved) || (original.id == saved.id && is_series(original)) {
			super::series::note(
				&saved.calendar_id,
				&saved.id,
				vec![saved.calendar_id.clone()],
			);
		}
	} else {
		let list = match saved.calendar_id.as_str() {
			"tasks:local-triaged" => scheduled::find_or_create(
				token,
				api::TASK_LISTS,
				api::TASK_LISTS,
				"title",
				CalendarSettings::DEFAULT_TRIAGED_LIST,
			)?,
			"tasks:local-backlog" => scheduled::find_or_create(
				token,
				api::TASK_LISTS,
				api::TASK_LISTS,
				"title",
				CalendarSettings::DEFAULT_BACKLOG_LIST,
			)?,
			"tasks:local-inbox" => {
				scheduled::inbox_destination(token, settings.inbox_list.as_deref())?
			}
			_ => ids::bare_list(&saved.calendar_id).to_owned(),
		};
		let data = saved
			.details
			.task_data
			.as_ref()
			.ok_or("Missing task metadata")?;
		let notes = super::task_metadata::write(&saved.details.description, data)?;
		if original.task_ref().is_none() || original.calendar_id != ids::calendar_id(&list) {
			let existing = api::fetch_task_list(token, &list)?.into_iter().find(|t| {
				super::task_metadata::read(&t.notes)
					.ok()
					.flatten()
					.is_some_and(|d| d.id == data.id)
			});
			let id = if let Some(t) = existing {
				t.id
			} else {
				scheduled::request("POST",&format!("{}/{}/tasks",api::TASKS,urlencoding::encode(&list)),token,Some(&json!({"title":saved.title,"notes":notes,"status":if saved.completed {"completed"} else {"needsAction"}}))).map_err(|e|e.message)?["id"].as_str().ok_or("Missing created task ID")?.to_owned()
			};
			saved.id = ids::event_id(&id);
			saved.calendar_id = ids::calendar_id(&list);
			if original.task_ref().is_none() {
				remove(token, &event_url(original))?;
				if is_series(original) {
					super::series::note(
						&original.calendar_id,
						&original.id,
						vec![original.calendar_id.clone()],
					);
				}
			} else {
				remove(token, &crate::task_edit::task_url(original)?)?;
			}
		} else {
			api::patch(&crate::task_edit::task_url(saved)?,token,&json!({"title":saved.title,"notes":notes,"due":null,"status":if saved.completed {"completed"} else {"needsAction"}}).to_string(),"Save task").map_err(String::from)?;
		}
	}
	Ok(())
}

/// Chunk metadata below Google's per-property size limit, including UTF-8 text.
pub fn write_data(body: &mut Value, data: &crate::task_db::TaskData) -> Result<(), String> {
	let raw = serde_json::to_string(data).map_err(|e| e.to_string())?;
	if raw.len() > 28000 {
		return Err("Task metadata exceeds Calendar’s extended property limit".into());
	}
	let mut chunks = Vec::new();
	let mut chunk = String::new();
	for c in raw.chars() {
		if chunk.len() + c.len_utf8() > 900 {
			chunks.push(std::mem::take(&mut chunk));
		}
		chunk.push(c);
	}
	if !chunk.is_empty() {
		chunks.push(chunk);
	}
	if chunks.len() > 200 {
		return Err("Task metadata exceeds Calendar's extended property limit".into());
	}
	body["extendedProperties"]["private"]["ttDataCount"] = chunks.len().to_string().into();
	for (i, chunk) in chunks.into_iter().enumerate() {
		body["extendedProperties"]["private"][format!("ttData{i}")] = chunk.into();
	}
	Ok(())
}
pub fn read_data(properties: &Value) -> Result<crate::task_db::TaskData, String> {
	let p = &properties["private"];
	let count = p["ttDataCount"]
		.as_str()
		.and_then(|s| s.parse::<usize>().ok())
		.filter(|n| *n > 0 && *n <= 200)
		.ok_or("Invalid calendar task metadata count")?;
	let raw = (0..count)
		.map(|i| {
			p[format!("ttData{i}")]
				.as_str()
				.ok_or("Missing calendar task metadata chunk")
		})
		.collect::<Result<String, _>>()?;
	serde_json::from_str(&raw).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn scheduled_event_ids_keep_their_existing_hash() {
		assert_eq!(
			scheduled_id(42, "google-task"),
			"tt9766e69eebd29333b0988250eed80bb0"
		);
	}

	fn task() -> Event {
		let mut task = super::super::sample_snapshot().events.remove(0);
		task.id = "task:original".into();
		task.calendar_id = "tasks:inbox".into();
		task.all_day = true;
		task.start = super::super::at_clock(tb::UNDATED, 0, 0);
		task.end = task.start + Duration::days(1);
		task.details = Default::default();
		task.details.description = "Human notes".into();
		task.details
			.task_data
			.get_or_insert_with(|| crate::task_db::TaskData {
				id: 100,
				metadata: Default::default(),
			})
			.metadata
			.deadline = Some(crate::calendar::deadline::parse_input("2030-11-04 17:00").unwrap());
		task.details.task_data = Some(crate::task_db::TaskData {
			id: 123,
			metadata: tb::Metadata {
				deadline: Some(super::super::deadline::parse_input("2030-11-04 17:00").unwrap()),
				minutes: 45,
				projects: vec![7],
				labels: vec!["work".into()],
				..Default::default()
			},
		});
		task
	}
	#[test]
	fn task_colors_survive_scheduling_and_clear_explicitly() {
		let settings = CalendarSettings::default();
		let colored = apply(task(), &settings, &Change::Color(Some("#123456".into())), 0).unwrap();
		// The same metadata is used in Google Tasks notes and Calendar events.
		let scheduled = apply(
			colored,
			&settings,
			&Change::Day(chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap()),
			0,
		)
		.unwrap();
		let written = body(&scheduled).unwrap();
		assert_eq!(written["colorId"], "#123456");
		assert_eq!(
			read_data(&written["extendedProperties"])
				.unwrap()
				.metadata
				.color
				.as_deref(),
			Some("#123456")
		);
		let cleared = apply(scheduled, &settings, &Change::Color(None), 0).unwrap();
		assert_eq!(body(&cleared).unwrap()["colorId"], "");
		assert_eq!(
			cleared.display_color(&settings, &[]),
			settings.task_event_color()
		);
	}

	#[test]
	fn a_patch_body_clears_the_other_time_form() {
		// An all-day task put into a time block is PATCHed to a timed event;
		// Google merges `start`, so a leftover `date` must be cleared.
		let mut timed = task();
		timed.start = super::super::at_clock(tb::UNDATED + Duration::days(1), 9, 0);
		timed.end = timed.start + Duration::minutes(30);
		timed.all_day = false;
		let timed = body(&timed).unwrap();
		for side in ["start", "end"] {
			assert!(timed[side]["dateTime"].is_string());
			assert!(timed[side].get("date").is_some_and(Value::is_null));
		}
		let all_day = body(&task()).unwrap();
		for side in ["start", "end"] {
			assert!(all_day[side]["date"].is_string());
			assert!(all_day[side].get("dateTime").is_some_and(Value::is_null));
			assert!(all_day[side].get("timeZone").is_some_and(Value::is_null));
		}
	}

	fn settings() -> CalendarSettings {
		CalendarSettings {
			app_calendar: Some("app".into()),
			inbox_list: Some("tasks:inbox".into()),
			..Default::default()
		}
	}
	#[test]
	fn deadline_and_description_are_independent_and_round_trip_in_event_metadata() {
		let original = task();
		let expected = original
			.details
			.task_data
			.as_ref()
			.unwrap()
			.metadata
			.deadline;
		let prose = "DEADLINE: this is user text\nDUE: also user text\nPRIORITY: my notes";
		let edited = apply(original, &settings(), &Change::Description(prose.into()), 0).unwrap();
		assert_eq!(edited.details.description, prose);
		assert_eq!(super::super::deadline::get(&edited), expected);
		let body = body(&edited).unwrap();
		assert_eq!(body["description"], prose);
		let data = read_data(&body["extendedProperties"]).unwrap();
		assert_eq!(data.metadata.deadline, expected);
		let changed = apply(edited, &settings(), &Change::Deadline(None), 0).unwrap();
		assert_eq!(changed.details.description, prose);
		assert_eq!(super::super::deadline::get(&changed), None);
	}

	#[test]
	fn assigning_any_day_creates_a_calendar_task_with_all_metadata() {
		let task = task();
		let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		let saved = apply(task.clone(), &settings(), &Change::Day(day), 0).unwrap();
		assert!(saved.is_calendar_task());
		assert!(saved.task_ref().is_none());
		assert!(saved.all_day);
		assert_eq!(saved.calendar_id, "app");
		assert_eq!(saved.start.date_naive(), day);
		assert_eq!(saved.details.description, task.details.description);
		assert_eq!(saved.details.projects, [7]);
		assert_eq!(saved.details.labels, ["work"]);
		assert_eq!(saved.details.task_data.as_ref().unwrap().id, 123);
		assert_eq!(
			apply(task, &settings(), &Change::Day(day), 0).unwrap().id,
			saved.id
		);
	}
	#[test]
	fn a_task_on_all_day_combined_stays_timed_and_shows_all_day_too() {
		let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		let start = super::super::at_clock(day, 9, 0);
		let end = start + Duration::minutes(45);
		let combined = apply(
			task(),
			&settings(),
			&Change::Timed {
				start,
				end,
				all_day_combined: true,
			},
			0,
		)
		.unwrap();
		assert!(!combined.all_day);
		assert_eq!((combined.start, combined.end), (start, end));
		assert!(combined.all_day_combined() && combined.in_all_day_row());

		// A drag to another time keeps it combined.
		let later = start + Duration::hours(2);
		let dragged = apply(
			combined.clone(),
			&settings(),
			&Change::Time(later, later + Duration::minutes(45)),
			0,
		)
		.unwrap();
		assert!(dragged.all_day_combined());

		// Intraday turns it off; All-day only leaves nothing to combine.
		let intraday = apply(
			combined.clone(),
			&settings(),
			&Change::Timed {
				start,
				end,
				all_day_combined: false,
			},
			0,
		)
		.unwrap();
		assert!(!intraday.all_day_combined() && !intraday.in_all_day_row());
		let only = apply(combined, &settings(), &Change::Day(day), 0).unwrap();
		assert!(only.all_day && !only.all_day_combined());
		assert!(!crate::timeblocking::metadata(&only).all_day_combined);
	}

	// Joining a block's series (or leaving a repeat behind) changes the task
	// on other days, which the sync asked for when saving may not show yet.
	#[test]
	fn a_task_that_becomes_or_stops_being_a_series_is_noted_for_refresh() {
		let start =
			super::super::at_clock(chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap(), 9, 0);
		let one_off = apply(
			task(),
			&settings(),
			&Change::Time(start, start + Duration::minutes(45)),
			0,
		)
		.unwrap();
		let mut series = one_off.clone();
		series.details.recurrence = vec!["RRULE:FREQ=DAILY".into()];
		let noted = |original: &Event, saved: &Event| {
			super::super::series::take_noted();
			let mut saved = saved.clone();
			api::with_transport(Box::new(|_, _, _| Ok("{}".into())), || {
				persist("token", original, &mut saved, &settings()).unwrap()
			});
			super::super::series::take_noted()
				.into_iter()
				.map(|series| series.id)
				.collect::<Vec<_>>()
		};
		assert_eq!(noted(&one_off, &series), [series.id.clone()]);
		assert_eq!(noted(&series, &one_off), [series.id.clone()]);
		assert!(noted(&one_off, &one_off).is_empty());
	}

	#[test]
	fn timed_tasks_write_native_recurrence_and_plain_notes() {
		let start =
			super::super::at_clock(chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap(), 9, 0);
		let mut saved = apply(
			task(),
			&settings(),
			&Change::Time(start, start + Duration::minutes(45)),
			0,
		)
		.unwrap();
		saved.details.recurrence = vec!["RRULE:FREQ=WEEKLY;BYDAY=MO".into()];
		let body = body(&saved).unwrap();
		assert_eq!(body["recurrence"][0], "RRULE:FREQ=WEEKLY;BYDAY=MO");
		assert!(body["start"]["timeZone"].is_string());
		assert_eq!(body["summary"], saved.title);
		assert_eq!(body["description"], saved.details.description);
		assert_eq!(body["extendedProperties"]["private"]["ttProjects"], "[7]");
		assert!(
			body["extendedProperties"]["private"]
				.get("ttTask")
				.is_none()
		);
		assert_eq!(
			read_data(&body["extendedProperties"]).unwrap(),
			saved.details.task_data.unwrap()
		);
	}
	#[test]
	fn a_task_repeats_from_its_own_day_or_from_today_when_it_has_none() {
		use crate::recurrence::{RepeatMode, Rule};
		let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		let start = super::super::at_clock(day, 9, 0);
		let timed = apply(
			task(),
			&settings(),
			&Change::Time(start, start + Duration::minutes(45)),
			0,
		)
		.unwrap();
		let repeating = apply(timed, &settings(), &Change::Repeat(Rule::weekly(day)), 0).unwrap();
		assert_eq!(repeating.start, start);
		assert_eq!(
			repeating.details.recurrence,
			["RRULE:FREQ=WEEKLY;INTERVAL=1;BYDAY=MO"]
		);
		assert_eq!(
			body(&repeating).unwrap()["recurrence"][0],
			"RRULE:FREQ=WEEKLY;INTERVAL=1;BYDAY=MO"
		);
		let stopped = apply(repeating, &settings(), &Change::Repeat(Rule::never(day)), 0).unwrap();
		assert!(stopped.details.recurrence.is_empty());
		assert!(!stopped.is_recurring());

		let _now = crate::clock::freeze(super::super::at_clock(day, 12, 0).to_utc());
		let mut daily = Rule::never(day);
		daily.apply_action(crate::recurrence::Action::Repeat(RepeatMode::Daily), day);
		let undated = apply(task(), &settings(), &Change::Repeat(daily), 0).unwrap();
		assert!(undated.is_calendar_task() && undated.all_day);
		assert_eq!(undated.start.date_naive(), day);
		assert_eq!(undated.details.recurrence, ["RRULE:FREQ=DAILY;INTERVAL=1"]);
	}

	#[test]
	fn an_occurrence_or_a_task_in_a_block_takes_no_repeat_of_its_own() {
		let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		let rule = crate::recurrence::Rule::weekly(day);
		let mut occurrence = apply(task(), &settings(), &Change::Day(day), 0).unwrap();
		occurrence.details.recurring_event_id = Some("series".into());
		assert!(apply(occurrence, &settings(), &Change::Repeat(rule.clone()), 0).is_err());
		let start = super::super::at_clock(day, 9, 0);
		let planned = apply(
			task(),
			&settings(),
			&Change::Block("app/block".into(), start, start + Duration::hours(1)),
			0,
		)
		.unwrap();
		assert!(apply(planned, &settings(), &Change::Repeat(rule), 0).is_err());
	}

	#[test]
	fn joining_after_midnight_anchors_the_repeat_rule_to_the_blocks_start() {
		let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		let from = super::super::at_clock(day, 23, 0);
		let start = from + Duration::minutes(90);
		let placed = apply(
			task(),
			&settings(),
			&Change::Time(start, start + Duration::minutes(45)),
			0,
		)
		.unwrap();
		let joined = apply(
			placed,
			&settings(),
			&Change::JoinBlockSeries {
				calendar: "app".into(),
				series: "block".into(),
				from,
			},
			0,
		)
		.unwrap();
		assert_eq!(joined.start, from);
		assert_eq!(joined.end, from + Duration::minutes(45));
		assert_eq!(tb::metadata(&joined).minutes, 45);
	}

	#[test]
	fn joining_a_block_series_links_the_task_until_it_leaves_the_block() {
		let start =
			super::super::at_clock(chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap(), 9, 0);
		let end = start + Duration::minutes(45);
		let placed = apply(
			task(),
			&settings(),
			&Change::Block("app/b_1".into(), start, end),
			0,
		)
		.unwrap();
		let join = Change::JoinBlockSeries {
			calendar: "app".into(),
			series: "b".into(),
			from: start,
		};
		let joined = apply(placed, &settings(), &join, 0).unwrap();
		let meta = tb::metadata(&joined);
		assert_eq!(meta.block_series.as_deref(), Some("app/b"));
		assert_eq!(meta.block.as_deref(), Some("app/b_1"));
		// Google's rule is read while sending, so a queued edit sent before
		// then must not clear it with the empty local copy.
		assert!(body(&joined).unwrap().get("recurrence").is_none());
		let reflowed = apply(joined.clone(), &settings(), &Change::Reflow(start, end), 0).unwrap();
		assert_eq!(
			tb::metadata(&reflowed).block_series.as_deref(),
			Some("app/b")
		);
		let mut repeating = joined.clone();
		repeating.details.recurrence = vec!["RRULE:FREQ=DAILY".into()];
		assert_eq!(
			body(&repeating).unwrap()["recurrence"][0],
			"RRULE:FREQ=DAILY"
		);
		for change in [
			Change::Unassign,
			Change::Time(start, end),
			Change::Block("app/other".into(), start, end),
		] {
			let moved = apply(joined.clone(), &settings(), &change, 0).unwrap();
			assert_eq!(tb::metadata(&moved).block_series, None, "{change:?}");
		}
	}
	#[test]
	fn occurrence_updates_do_not_rewrite_series_rules() {
		let mut saved = task();
		saved.details.recurring_event_id = Some("series".into());
		saved.details.recurrence = vec!["RRULE:FREQ=DAILY".into()];
		assert!(body(&saved).unwrap().get("recurrence").is_none());
	}
	#[test]
	fn metadata_chunks_preserve_large_unicode_and_reject_missing_chunks() {
		let mut saved = task();
		saved.details.task_data.as_mut().unwrap().metadata.labels = vec!["🌈".repeat(1500)];
		let body = body(&saved).unwrap();
		let mut p = body["extendedProperties"].clone();
		assert_eq!(read_data(&p).unwrap(), saved.details.task_data.unwrap());
		for (key, value) in p["private"].as_object().unwrap() {
			if key.starts_with("ttData") {
				assert!(value.as_str().unwrap().len() <= 900);
			}
		}
		p["private"].as_object_mut().unwrap().remove("ttData1");
		assert!(read_data(&p).is_err());
	}
	#[test]
	fn unslotting_retains_calendar_ownership_and_only_clearing_the_day_returns_to_tasks() {
		let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		let start = super::super::at_clock(day, 9, 0);
		let scheduled = apply(
			task(),
			&settings(),
			&Change::Time(start, start + Duration::minutes(45)),
			0,
		)
		.unwrap();
		let day_only = apply(scheduled.clone(), &settings(), &Change::Unassign, 0).unwrap();
		assert!(day_only.is_calendar_task());
		assert!(day_only.all_day);
		assert_eq!(day_only.id, scheduled.id);
		let inbox = apply(scheduled, &settings(), &Change::Inbox, 0).unwrap();
		assert!(inbox.task_ref().is_some());
		assert_eq!(inbox.start.date_naive(), tb::UNDATED);
		assert_eq!(inbox.details.task_data.unwrap().id, 123);
	}
	#[test]
	fn calendar_task_labels_projects_and_notes_share_one_calendar_body() {
		let day = chrono::NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		let mut task = apply(task(), &settings(), &Change::Day(day), 0).unwrap();
		for change in [
			Change::Projects(vec![42]),
			Change::Labels(vec!["new".into()]),
			Change::Description("Updated notes".into()),
		] {
			task = apply(task, &settings(), &change, 0).unwrap();
		}
		let body = body(&task).unwrap();
		assert_eq!(body["extendedProperties"]["private"]["ttProjects"], "[42]");
		assert_eq!(
			body["extendedProperties"]["private"]["ttLabels"],
			"[\"new\"]"
		);
		assert!(
			body["description"]
				.as_str()
				.unwrap()
				.contains("Updated notes")
		);
		assert!(super::super::deadline::get(&task).is_some());
	}
}
