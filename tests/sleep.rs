use chrono::{Duration, Local, NaiveDate, TimeZone};
use iced::Size;
use iced_test::{Simulator, core::Settings};
use timeparagon::app::{
	CalendarMessage, EventDraftMessage, EventEditMessage, EventMessage, SettingsMessage,
};
use timeparagon::{
	app::{self, Message, State},
	calendar::{self, sleep},
	config::Config,
	ui,
};

fn state() -> State {
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	snapshot.day = NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
	let mut event = snapshot.events[1].clone();
	event.id = "sleep".into();
	event.calendar_id = "app".into();
	event.title = "Sleep".into();
	event.start = Local
		.from_local_datetime(&snapshot.day.and_hms_opt(1, 0, 0).unwrap())
		.earliest()
		.unwrap();
	event.end = event.start + Duration::hours(8);
	event.details.sleep = Some(sleep::Record::planned(snapshot.day));
	state.config.calendar.app_calendar = Some("app".into());
	snapshot.events = vec![event];
	state.calendar = calendar::Store::with_snapshot(snapshot);
	state.week_anchor = state.calendar.day;
	state
}

#[test]
fn sleep_opens_its_editor_with_its_times() {
	let mut state = state();
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::EventOpened("sleep".into())),
	);
	assert!(state.timeblocking.block.is_none());
	let metrics = ui::layout::Metrics::of(Size::new(420.0, 800.0));
	let mut view = Simulator::with_size(
		Settings::default(),
		metrics.size,
		ui::calendar::details_pane(&state, &metrics),
	);
	for label in [
		"Bedtime",
		"8h",
		"Nov. 4, 2030",
		"Wake-up",
		"Occurrence",
		"Actual sleep",
		"Wake up at",
		"Save sleep",
	] {
		assert!(view.find(label).is_ok(), "missing {label}");
	}
	assert!(view.find("Estimated Sleep Start").is_err());
	assert!(view.find("Estimated Sleep End").is_err());
	drop(view);
	let _ = app::update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditStartChanged("00:30".into())),
	);
	let _ = app::update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditEndChanged("09:15".into())),
	);
	let draft = state.calendar.edit_draft.as_ref().unwrap();
	assert_eq!(draft.start_text, "00:30");
	assert_eq!(draft.end_text, "09:15");
	let _ = app::update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditStartChanged("bad".into())),
	);
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepSaveRequested),
	);
	assert!(state.calendar.error.is_some());
	assert!(!state.calendar.edit_draft.as_ref().unwrap().saving);
}

#[test]
fn bedtime_date_follows_the_clock_relative_to_wakeup() {
	let mut state = state();
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::EventOpened("sleep".into())),
	);
	for (bedtime, wakeup, expected_date) in [
		("23:00", "09:00", "2030-11-03"),
		("01:00", "09:00", "2030-11-04"),
		("00:00", "09:00", "2030-11-04"),
		("08:00", "07:00", "2030-11-03"),
		("08:00", "09:00", "2030-11-04"),
	] {
		let _ = app::update(
			&mut state,
			Message::EventEdit(EventEditMessage::EventEditStartChanged(bedtime.into())),
		);
		let _ = app::update(
			&mut state,
			Message::EventEdit(EventEditMessage::EventEditEndChanged(wakeup.into())),
		);
		let draft = state.calendar.edit_draft.as_ref().unwrap();
		assert_eq!(draft.date_text, expected_date);
		assert_eq!(draft.start.date_naive().to_string(), expected_date);
		assert_eq!(draft.end_date_text, "2030-11-04");
		assert_eq!(draft.end.date_naive().to_string(), "2030-11-04");
		assert!(draft.start < draft.end);
	}
}

#[test]
fn sleep_has_a_fixed_gray_source_and_an_independent_persisted_toggle() {
	let mut state = state();
	let sleep = state.calendar.event("sleep").unwrap();
	assert_eq!(sleep.source_id(), sleep::SOURCE_ID);
	assert_eq!(
		sleep.display_color(&state.config.calendar, &state.calendar.calendars),
		sleep::COLOR
	);
	assert!(!timeparagon::timeblocking::is_block(
		sleep,
		&state.config.calendar
	));
	assert!(
		state
			.calendar
			.display_sources(&state.config.calendar)
			.iter()
			.any(|source| source.id == sleep::SOURCE_ID && source.name == "Sleep")
	);
	let _ = app::update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarToggled("app".into(), false)),
	);
	assert_eq!(
		state.calendar.timed_events(&state.config.calendar).count(),
		1
	);
	let _ = app::update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarToggled(
			sleep::SOURCE_ID.into(),
			false,
		)),
	);
	assert_eq!(
		state.calendar.timed_events(&state.config.calendar).count(),
		0
	);
	let saved: Config = toml::from_str(&toml::to_string(&state.config).unwrap()).unwrap();
	assert!(saved.calendar.disabled.contains(&sleep::SOURCE_ID.into()));
}

#[test]
fn weekly_sleep_times_persist_and_invalid_input_is_ignored() {
	let mut state = state();
	let original = state.config.calendar.sleep_schedule;
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepTimeChanged(
			chrono::Weekday::Tue,
			true,
			"22:45".into(),
		)),
	);
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepTimeChanged(
			chrono::Weekday::Tue,
			false,
			"07:15".into(),
		)),
	);
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepTimeChanged(
			chrono::Weekday::Tue,
			false,
			"invalid".into(),
		)),
	);
	let saved: Config = toml::from_str(&toml::to_string(&state.config).unwrap()).unwrap();
	assert_eq!(
		saved.calendar.sleep_schedule[1].bedtime.to_string(),
		"22:45:00"
	);
	assert_eq!(
		saved.calendar.sleep_schedule[1].wakeup.to_string(),
		"07:15:00"
	);
	for index in [0, 2, 3, 4, 5, 6] {
		assert_eq!(saved.calendar.sleep_schedule[index], original[index]);
	}
}

#[test]
fn a_new_sleep_type_opens_the_sleep_editor() {
	let mut state = state();
	let event = state.calendar.events[0].clone();
	let _ = app::update(
		&mut state,
		Message::EventDraft(EventDraftMessage::EventDraftStarted {
			start: event.start,
			end: event.end,
		}),
	);
	let _ = app::update(
		&mut state,
		Message::EventDraft(EventDraftMessage::EventDraftKindSelected(
			calendar::DraftKind::Sleep,
		)),
	);
	assert!(state.calendar.draft.is_none());
	assert_eq!(state.calendar.open_event.as_deref(), Some(sleep::NEW_ID));
	let draft = state.calendar.edit_draft.as_ref().unwrap();
	assert_eq!(draft.end - draft.start, Duration::hours(8));
	assert!(draft.sleep.is_some());
}

#[test]
fn switching_to_a_cached_day_without_sleep_does_not_request_detection() {
	let mut state = state();
	state.calendar.events.clear();
	let snapshot = calendar::sample_snapshot();
	let mut event = snapshot.events[1].clone();
	event.start = Local
		.from_local_datetime(&state.calendar.day.and_hms_opt(9, 0, 0).unwrap())
		.earliest()
		.unwrap();
	event.end = event.start + Duration::hours(1);
	state.calendar.events.push(event);
	assert!(state.calendar.is_covered(state.calendar.day));
	state.calendar.connection = calendar::Connection::SignedIn;
	state.calendar.last_sync = Some(Local::now());
	let day = state.calendar.day;
	let _ = app::update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarDaySelected(day)),
	);
	assert_eq!(state.calendar.sync, calendar::SyncState::Idle);
}

#[test]
fn sleep_moves_and_both_resize_edges_preview_then_cancel_without_changing_settings() {
	for edge in ["move", "start", "end"] {
		let mut state = state();
		let original = state.calendar.event("sleep").unwrap().clone();
		let config = state.config.calendar.clone();
		let step = Duration::minutes(15);
		let start = original.start
			+ if edge == "end" {
				Duration::zero()
			} else {
				step
			};
		let end = original.end
			+ if edge == "start" {
				Duration::zero()
			} else {
				step
			};
		let _ = app::update(
			&mut state,
			Message::Event(EventMessage::EventTimeChanged {
				id: original.id.clone(),
				start,
				end,
			}),
		);
		let pending = state.calendar.pending_move.as_ref().unwrap();
		assert_eq!(pending.scope, None);
		assert_eq!(pending.original, original);
		assert_eq!(state.calendar.event("sleep").unwrap().start, start);
		let _ = app::update(
			&mut state,
			Message::Event(EventMessage::EventMoveConfirmed(false)),
		);
		assert!(state.calendar.pending_move.is_some());
		let _ = app::update(&mut state, Message::Event(EventMessage::EventMoveCancelled));
		assert_eq!(state.calendar.event("sleep").unwrap(), &original);
		assert_eq!(state.config.calendar, config);
	}
}

#[test]
fn sleep_scope_success_updates_the_selected_night_weekday_or_all_days() {
	for scope in [
		calendar::SaveScope::Current,
		calendar::SaveScope::CurrentAndFuture,
		calendar::SaveScope::All,
	] {
		let mut state = state();
		let mut event = state.calendar.event("sleep").unwrap().clone();
		let day = event.details.sleep.as_ref().unwrap().wake_date;
		let before = sleep::times_for(&state.config.calendar, day);
		event.start += Duration::minutes(30);
		event.end += Duration::minutes(15);
		event.details.sleep.as_mut().unwrap().automatic = scope != calendar::SaveScope::Current;
		let _ = app::update(
			&mut state,
			Message::Event(EventMessage::SleepTimeSaved(
				event.id.clone(),
				scope,
				Ok(event.clone()),
			)),
		);
		assert_eq!(
			sleep::times_for(&state.config.calendar, day - Duration::days(7)),
			before
		);
		let expected = if scope != calendar::SaveScope::Current {
			sleep::Times {
				bedtime: event.start.time(),
				wakeup: event.end.time(),
			}
		} else {
			before
		};
		assert_eq!(sleep::times_for(&state.config.calendar, day), expected);
		assert_eq!(
			sleep::times_for(&state.config.calendar, day + Duration::days(7)),
			expected
		);
		assert_eq!(state.config.calendar.sleep_schedule[0], expected);
		for offset in 1..7 {
			assert_eq!(
				sleep::times_for(&state.config.calendar, day + Duration::days(offset)),
				if scope == calendar::SaveScope::All {
					expected
				} else {
					sleep::Times::default()
				}
			);
			assert_eq!(
				sleep::times_for(&state.config.calendar, day - Duration::days(offset)),
				sleep::Times::default()
			);
		}
		assert_eq!(
			state
				.calendar
				.event("sleep")
				.unwrap()
				.details
				.sleep
				.as_ref()
				.unwrap()
				.automatic,
			scope != calendar::SaveScope::Current
		);
		let saved: Config = toml::from_str(&toml::to_string(&state.config).unwrap()).unwrap();
		for offset in 0..7 {
			let date = day + Duration::days(offset);
			assert_eq!(
				sleep::times_for(&saved.calendar, date),
				sleep::times_for(&state.config.calendar, date)
			);
		}
	}
}

#[test]
fn all_days_sleep_changes_from_a_past_night_start_today() {
	let mut state = state();
	let mut event = state.calendar.event("sleep").unwrap().clone();
	let day = event.details.sleep.as_ref().unwrap().wake_date;
	let today = day + Duration::days(2);
	let _clock = timeparagon::clock::freeze(calendar::at_clock(today, 12, 0).to_utc());
	event.start += Duration::hours(1);
	event.end += Duration::hours(1);
	event.details.sleep.as_mut().unwrap().automatic = true;
	let expected = sleep::Times {
		bedtime: event.start.time(),
		wakeup: event.end.time(),
	};
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::SleepTimeSaved(
			event.id.clone(),
			calendar::SaveScope::All,
			Ok(event),
		)),
	);
	for offset in -7..0 {
		assert_eq!(
			sleep::times_for(&state.config.calendar, today + Duration::days(offset)),
			sleep::Times::default()
		);
	}
	for offset in 0..14 {
		assert_eq!(
			sleep::times_for(&state.config.calendar, today + Duration::days(offset)),
			expected
		);
	}
}

#[test]
fn failed_sleep_drag_restores_times_and_leaves_the_schedule_unchanged() {
	let mut state = state();
	let original = state.calendar.event("sleep").unwrap().clone();
	let settings = state.config.calendar.clone();
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::EventTimeChanged {
			id: original.id.clone(),
			start: original.start + Duration::hours(1),
			end: original.end + Duration::hours(1),
		}),
	);
	let _ = app::update(&mut state, Message::Event(EventMessage::EventMoveCancelled));
	state.calendar.begin_time_change(
		"sleep",
		original.start + Duration::hours(1),
		original.end + Duration::hours(1),
	);
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::SleepTimeSaved(
			"sleep".into(),
			calendar::SaveScope::All,
			Err("offline".into()),
		)),
	);
	assert_eq!(state.calendar.event("sleep").unwrap(), &original);
	assert_eq!(state.config.calendar, settings);
}

#[test]
fn sleep_editor_time_changes_use_the_same_scope_prompt() {
	let mut state = state();
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::EventOpened("sleep".into())),
	);
	let _ = app::update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditEndChanged("09:30".into())),
	);
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepSaveRequested),
	);
	assert!(
		state
			.calendar
			.pending_move
			.as_ref()
			.unwrap()
			.scope
			.is_none()
	);
	assert_eq!(
		state.calendar.pending_move.as_ref().unwrap().end,
		calendar::at_clock(state.calendar.day, 9, 30)
	);
	assert!(!state.calendar.edit_draft.as_ref().unwrap().saving);
	let config = state.config.calendar.clone();
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::EventMoveScoped(calendar::SaveScope::All)),
	);
	assert!(state.calendar.pending_move.is_none());
	assert_eq!(
		state.config.calendar, config,
		"wait for the save to succeed"
	);
}

#[test]
fn actual_sleep_is_timed_shown_and_editable_beside_the_plan() {
	let mut state = state();
	let night = state.calendar.event("sleep").unwrap().clone();
	// Half an hour before the planned 01:00 bedtime.
	let _clock = timeparagon::clock::freeze(
		(night.start - Duration::minutes(30)).with_timezone(&chrono::Utc),
	);
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::EventOpened("sleep".into())),
	);
	let metrics = ui::layout::Metrics::of(Size::new(420.0, 1400.0));
	let mut view = Simulator::with_size(
		Settings::default(),
		metrics.size,
		ui::calendar::details_pane(&state, &metrics),
	);
	for label in [
		"Actual sleep",
		"Actual sleep start",
		"Actual wake-up",
		"Wake up at",
		"6h",
		"9h",
		"Target 8h",
		"Go to bed",
	] {
		assert!(view.find(label).is_ok(), "missing {label}");
	}
	view.click("Go to bed").unwrap();
	assert!(view.into_messages().any(|m| matches!(
		m,
		Message::Settings(SettingsMessage::SleepTimerPressed(ref id)) if id == "sleep"
	)));

	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepTimerPressed("sleep".into())),
	);
	assert!(state.calendar.edit_draft.as_ref().unwrap().saving);

	// What the write hands back: the night with its timer running.
	let mut started = night.clone();
	sleep::apply_timer(&mut started, sleep::Timer::Start, timeparagon::clock::now()).unwrap();
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepTimerSaved(
			"sleep".into(),
			Ok(started),
		)),
	);
	let active = state.calendar.active_sleep().expect("timer running");
	assert_eq!(
		sleep::timer(active, timeparagon::clock::now()),
		Some(sleep::Timer::Finish)
	);
	let draft = state.calendar.edit_draft.as_ref().unwrap();
	assert!(!draft.saving);
	assert_eq!(draft.actual_start_text, "00:30");
	{
		let mut view = Simulator::with_size(
			Settings::default(),
			metrics.size,
			ui::calendar::details_pane(&state, &metrics),
		);
		assert!(view.find("Wake up").is_ok());
	}

	// Typed times land on the night: 23:40 is the evening before.
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepActualStartChanged("23:40".into())),
	);
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepActualEndChanged("08:20".into())),
	);
	let record = state
		.calendar
		.edit_draft
		.as_ref()
		.unwrap()
		.sleep
		.clone()
		.unwrap();
	assert_eq!(
		record.actual_start.unwrap(),
		night.start - Duration::minutes(80)
	);
	assert_eq!(record.actual_minutes(), Some(8 * 60 + 40));
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepActualEndChanged(String::new())),
	);
	assert!(
		state
			.calendar
			.edit_draft
			.as_ref()
			.unwrap()
			.sleep
			.as_ref()
			.unwrap()
			.actual_end
			.is_none()
	);
}

#[test]
fn a_running_night_shows_under_the_navigation_with_its_details_a_click_away() {
	let mut state = state();
	let mut night = state.calendar.event("sleep").unwrap().clone();
	// Planned 01:00–09:00, started at 00:40, and now 07:10: 6h 30m in.
	let started = night.start - Duration::minutes(20);
	sleep::apply_timer(&mut night, sleep::Timer::Start, started).unwrap();
	let _clock = timeparagon::clock::freeze(
		(night.start + Duration::minutes(6 * 60 + 10)).with_timezone(&chrono::Utc),
	);
	state.calendar.add_event(night.clone());
	let format = state.config.appearance.time_format;
	let day = state.calendar.day;
	let clock = |hour: u32| calendar::time_format::clock(calendar::at_clock(day, hour, 40), format);
	let metrics = ui::layout::Metrics::of(Size::new(420.0, 900.0));

	let mut view = Simulator::with_size(Settings::default(), metrics.size, ui::view(&state));
	let until = format!(
		"Sleeping until {}",
		calendar::time_format::clock(night.end, format)
	);
	assert!(view.find(until.as_str()).is_ok(), "missing {until}");
	assert!(
		view.find("Wake up").is_err(),
		"Wake up waits in the details"
	);
	view.click("More info").unwrap();
	let open = view
		.into_messages()
		.find(
			|m| matches!(m, Message::Settings(SettingsMessage::SleepDetailsOpened(id)) if id == "sleep"),
		)
		.expect("More info opens the details");
	let _ = app::update(&mut state, open);

	let details = ui::sleep::details(&state, &metrics).expect("details open");
	let mut view = Simulator::with_size(Settings::default(), metrics.size, details);
	let since = sleep::since_line(started, format);
	for label in [
		"Sleeping",
		since.as_str(),
		"Asleep for",
		"6h 30m",
		"1h 30m to go of your 8h target",
		"Wake-up times",
		clock(6).as_str(),
		"Passed",
		clock(7).as_str(),
		"in 30m",
		clock(8).as_str(),
		"Target",
		clock(9).as_str(),
	] {
		assert!(view.find(label).is_ok(), "missing {label}");
	}
	view.click("Wake up").unwrap();
	let press = view
		.into_messages()
		.find(
			|m| matches!(m, Message::Settings(SettingsMessage::SleepTimerPressed(id)) if id == "sleep"),
		)
		.expect("Wake up finishes the night");
	let _ = app::update(&mut state, press);
	assert!(state.sleep_details.as_ref().unwrap().saving);
	{
		let details = ui::sleep::details(&state, &metrics).unwrap();
		let mut view = Simulator::with_size(Settings::default(), metrics.size, details);
		assert!(view.find("Saving…").is_ok());
	}

	let mut finished = night.clone();
	sleep::apply_timer(
		&mut finished,
		sleep::Timer::Finish,
		timeparagon::clock::now(),
	)
	.unwrap();
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepTimerSaved(
			"sleep".into(),
			Ok(finished),
		)),
	);
	assert!(state.sleep_details.is_none());
	assert!(ui::sleep::details(&state, &metrics).is_none());
	let mut view = Simulator::with_size(Settings::default(), metrics.size, ui::view(&state));
	assert!(view.find("More info").is_err());
}

#[test]
fn the_details_close_and_do_not_outlive_their_night() {
	let mut state = state();
	let mut night = state.calendar.event("sleep").unwrap().clone();
	let start = night.start;
	sleep::apply_timer(&mut night, sleep::Timer::Start, start).unwrap();
	let _clock =
		timeparagon::clock::freeze((night.start + Duration::hours(2)).with_timezone(&chrono::Utc));
	state.calendar.add_event(night);
	let metrics = ui::layout::Metrics::of(Size::new(420.0, 900.0));
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepDetailsOpened("sleep".into())),
	);
	assert!(state.open_sleep_details().is_some());
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepDetailsClosed),
	);
	assert!(ui::sleep::details(&state, &metrics).is_none());
	// Another night's id opens nothing.
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::SleepDetailsOpened("other".into())),
	);
	assert!(state.open_sleep_details().is_none());
}
