use super::*;
use chrono::Timelike;

#[test]
fn calendar_toolbar_buttons_share_a_height() {
	let state = State::blank();
	let day_label = format!(
		"{} ▾",
		calendar::weekday_month_day_label(state.calendar.day)
	);
	let range_label = "Oct 26 – Nov 8, 2026 ▾";
	for (width, height) in [(240.0, 20.0), (900.0, 24.0)] {
		let size = Size::new(width, 120.0);
		let metrics = Metrics::of(size);
		for (toolbar, date_label) in [
			(header(&state, &metrics, false), day_label.as_str()),
			(
				range_heading(&state, range_label.into(), &metrics),
				range_label,
			),
		] {
			let mut ui = iced_test::Simulator::with_size(Default::default(), size, toolbar);
			let date = ui.find(date_label).unwrap().bounds();
			assert_eq!(date.height, height);
			for label in ["View", "Actions"] {
				assert_eq!(ui.find(label).unwrap().bounds().height, height);
			}
			for step in [
				crate::ui::step_icon::Step::Back,
				crate::ui::step_icon::Step::Today,
				crate::ui::step_icon::Step::Forward,
			] {
				let bounds = ui.find(iced::widget::Id::new(step.id())).unwrap().bounds();
				assert_eq!(bounds.height, date.height);
				assert_eq!(bounds.y, date.y);
			}
		}
	}
}

#[test]
fn the_day_view_shows_a_column_for_each_chosen_day() {
	let mut state = State::blank();
	let day = state.calendar.day;
	let heading = |offset: i64| {
		(day + chrono::Duration::days(offset))
			.format("%a %b %-d")
			.to_string()
	};
	let size = Size::new(600.0, 700.0);
	let metrics = Metrics::of(size);
	{
		let mut ui =
			iced_test::Simulator::with_size(Default::default(), size, view(&state, &metrics));
		assert!(ui.find(heading(1).as_str()).is_err());
	}

	state.config.calendar.day_columns = 3;
	let mut ui = iced_test::Simulator::with_size(Default::default(), size, view(&state, &metrics));
	for offset in 0..3 {
		let heading = heading(offset);
		assert!(ui.find(heading.as_str()).is_ok(), "{heading}");
	}
}

#[test]
fn creation_chooser_prefers_above_then_weekly_left_then_below() {
	let viewport = Size::new(900.0, 600.0);
	let card = Size::new(340.0, 90.0);
	let anchor = Rectangle {
		x: 500.0,
		y: 250.0,
		width: 180.0,
		height: 60.0,
	};
	for weekly in [false, true] {
		assert_eq!(
			draft_position(anchor, viewport, card, weekly),
			Point::new(500.0, 152.0)
		);
	}
	let top = Rectangle { y: 20.0, ..anchor };
	assert_eq!(
		draft_position(top, viewport, card, true),
		Point::new(152.0, 20.0)
	);
	assert_eq!(
		draft_position(top, viewport, card, false),
		Point::new(500.0, 88.0)
	);
	let left = Rectangle { x: 40.0, ..top };
	assert_eq!(
		draft_position(left, viewport, card, true),
		Point::new(40.0, 88.0)
	);
	let narrow = Size::new(220.0, 300.0);
	let position = draft_position(anchor, narrow, Size::new(204.0, 90.0), true);
	assert!(position.x >= 0.0 && position.x + 204.0 <= narrow.width);
	assert!(position.y >= 0.0 && position.y + 90.0 <= narrow.height);
}

#[test]
fn event_options_show_fields_and_emit_notification_changes() {
	let mut options = calendar::event_options::EventOptions::default();
	options.update(calendar::event_options::Action::Add);
	options.update(calendar::event_options::Action::Add);
	let metrics = Metrics::of(Size::new(360.0, 700.0));
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(360.0, 700.0),
		event_other(
			&options,
			Some((
				false,
				Message::EventEdit(EventEditMessage::EventEditHiddenToggled(true)),
			)),
			&metrics,
			|v0| Message::EventEdit(EventEditMessage::EventEditOptions(v0)),
		),
	);
	let availability = ui.find("Availability").unwrap().bounds();
	let visibility = ui.find("Visibility").unwrap().bounds();
	assert_eq!(availability.y, visibility.y);
	assert!(availability.x + availability.width <= visibility.x);
	let notifications = ui.find("Notifications").unwrap().bounds();
	let calendar = ui
		.find("Enable default calendar reminder")
		.unwrap()
		.bounds();
	let category = ui
		.find("Enable default category reminder")
		.unwrap()
		.bounds();
	let add = ui.find("Add notification").unwrap().bounds();
	assert!(visibility.y < notifications.y && notifications.y < calendar.y);
	assert!(calendar.y < category.y && category.y < add.y);
	assert!(add.y < ui.find("Hidden").unwrap().bounds().y);
	ui.click("Hide from day view").unwrap();
	ui.click("Enable default calendar reminder").unwrap();
	ui.click("Enable default category reminder").unwrap();
	ui.click("Add notification").unwrap();
	let messages: Vec<_> = ui.into_messages().collect();
	assert!(messages.iter().any(|message| matches!(
		message,
		Message::EventEdit(EventEditMessage::EventEditHiddenToggled(true))
	)));
	let actions: Vec<_> = messages
		.into_iter()
		.filter_map(|message| match message {
			Message::EventEdit(EventEditMessage::EventEditOptions(action)) => Some(action),
			_ => None,
		})
		.collect();
	assert!(matches!(
		actions.as_slice(),
		[
			calendar::event_options::Action::Defaults(false),
			calendar::event_options::Action::CategoryDefault(false),
			calendar::event_options::Action::Add,
		]
	));
}

#[test]
fn the_new_event_popup_confirms_or_cancels_the_chosen_time() {
	let mut state = State::blank();
	let start = calendar::at_clock(chrono::NaiveDate::from_ymd_opt(2026, 10, 28).unwrap(), 9, 0);
	state.calendar.draft = Some(calendar::Draft::new(
		"primary".into(),
		start,
		start + chrono::Duration::minutes(45),
	));
	let metrics = Metrics::of(Size::new(800.0, 600.0));
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(800.0, 600.0),
		draft_overlay(&state, &metrics, true),
	);
	assert!(ui.find("Add title").is_err());
	for removed in ["Event", "Time block", "Time Block", "Task", "Habit"] {
		assert!(ui.find(removed).is_err(), "unexpected {removed}");
	}
	assert!(ui.find("Cancel").is_ok());
	ui.click("Confirm time").unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::EventDraft(EventDraftMessage::EventDraftConfirmed)
	)));

	// While the draft block is being dragged, the tooltip stays out of the way.
	state.draft_dragging = true;
	let mut hidden = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(800.0, 600.0),
		draft_overlay(&state, &metrics, true),
	);
	assert!(hidden.find("Confirm time").is_err());
	assert!(hidden.find("Cancel").is_err());
}

#[test]
fn the_new_event_popup_cancels_from_its_button() {
	let mut state = State::blank();
	let start = calendar::at_clock(chrono::NaiveDate::from_ymd_opt(2026, 10, 28).unwrap(), 9, 0);
	state.calendar.draft = Some(calendar::Draft::new(
		"primary".into(),
		start,
		start + chrono::Duration::minutes(45),
	));
	let metrics = Metrics::of(Size::new(800.0, 600.0));
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(800.0, 600.0),
		draft_overlay(&state, &metrics, true),
	);
	ui.click("Cancel").unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::EventDraft(EventDraftMessage::EventDraftCancelled)
	)));
}

#[test]
fn event_project_picker_searches_and_emits_assignment_actions() {
	let mut state = State::blank();
	let area = state.config.projects.add_area("The Boring Stuff".into());
	let project = state
		.config
		.projects
		.items
		.iter_mut()
		.find(|p| p.name == "Work")
		.unwrap();
	project.area = area;
	let id = project.id;
	let metrics = Metrics::of(Size::new(300.0, 800.0));
	let selection = calendar::projects::Selection {
		open: true,
		query: "BORING".into(),
		..Default::default()
	};
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(300.0, 800.0),
		event_projects(&state, &selection, &metrics, |v0| {
			Message::EventEdit(EventEditMessage::EventEditProjects(v0))
		}),
	);
	assert!(ui.find("Personal/Personal").is_err());
	ui.click("The Boring Stuff/Work").unwrap();
	assert!(ui.into_messages().any(|m| matches!(m,
        Message::EventEdit(EventEditMessage::EventEditProjects(calendar::projects::Action::Add(value))) if value == id)));
}

#[test]
fn event_footer_and_delete_menu_keep_their_layout() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let event = state
		.calendar
		.events
		.iter_mut()
		.find(|e| e.id == "standup")
		.unwrap();
	event.details.description = "Meeting notes".into();
	event.details.meeting = "https://zoom.us/j/123456789".into();
	event.details.link = "https://calendar.google.com/event?eid=1".into();
	event.details.recurring_event_id = Some("series".into());
	state.calendar.open_event = Some("standup".into());
	state.calendar.edit_draft = Some(calendar::EditDraft::from_event(
		state.calendar.event("standup").unwrap(),
	));
	for width in [200.0, 360.0] {
		let metrics = Metrics::of(Size::new(width, 600.0));
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			details_pane(&state, &metrics),
		);
		let description = ui.find("Description").unwrap().bounds();
		let zoom = ui.find("Open in Zoom").unwrap().bounds();
		let projects = ui.find("Projects").unwrap().bounds();
		assert!(description.y < projects.y && projects.y < zoom.y);
		let sections: Vec<_> = ["Occurrence", "Details", "Organization", "Meeting", "Other"]
			.into_iter()
			.map(|label| ui.find(label).unwrap().bounds())
			.collect();
		assert!(sections.windows(2).all(|pair| pair[0].y < pair[1].y));
		// Open in Google Calendar moved to the top heading left of the colored chip.
		assert!(ui.find("Open in Google Calendar").is_err());
		let open_icon = ui
			.find(iced::widget::Id::new("open-in-google-calendar"))
			.unwrap()
			.bounds();
		assert!(open_icon.y < sections[0].y);
		// Bottom footer row: Trash (left), Close (middle), Save (right).
		let trash_bounds = ui
			.find(iced::widget::Id::new("event-delete"))
			.unwrap()
			.bounds();
		let close_bounds = ui.find("Close").unwrap().bounds();
		let save_bounds = ui
			.find(iced::widget::Id::new("event-save"))
			.unwrap()
			.bounds();
		assert!(trash_bounds.x < close_bounds.x && close_bounds.x < save_bounds.x);
		assert!((trash_bounds.y - save_bounds.y).abs() < 2.0);
		assert!(save_bounds.y + save_bounds.height <= metrics.size.height);
		assert!(ui.find("Delete all events").is_err());
		drop(ui);
		let _ = crate::app::update(
			&mut state,
			Message::EventEdit(EventEditMessage::EventEditDeleteMenuToggled),
		);
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			details_pane(&state, &metrics),
		);
		assert_eq!(
			ui.find(iced::widget::Id::new("event-delete"))
				.unwrap()
				.bounds(),
			trash_bounds
		);
		assert_eq!(ui.find("Close").unwrap().bounds(), close_bounds);
		assert_eq!(
			ui.find(iced::widget::Id::new("event-save"))
				.unwrap()
				.bounds(),
			save_bounds
		);
		// Delete menu opens ABOVE the trash button.
		let delete_all = ui.find("Delete all events").unwrap().bounds();
		assert!(delete_all.y + delete_all.height <= trash_bounds.y);
		ui.click("Delete all events").unwrap();
		let message = ui.into_messages().next().unwrap();
		assert!(matches!(
			message,
			Message::Event(EventMessage::EventDeleteScoped(_, calendar::SaveScope::All))
		));
		let _ = crate::app::update(&mut state, message);
		assert_eq!(state.calendar.pending_delete.as_deref(), Some("standup"));
		assert_eq!(
			state.calendar.pending_delete_scope,
			calendar::SaveScope::All
		);
		assert!(!state.calendar.edit_draft.as_ref().unwrap().delete_menu_open);
		let mut confirmation = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			delete_confirmation(&state, &metrics),
		);
		assert!(
			confirmation
				.find("Delete all events in this series?")
				.is_ok()
		);
		drop(confirmation);
		let _ = crate::app::update(
			&mut state,
			Message::Event(EventMessage::EventDeleteCancelled),
		);
	}
	for scope in [
		calendar::SaveScope::CurrentAndFuture,
		calendar::SaveScope::Current,
	] {
		let _ = crate::app::update(
			&mut state,
			Message::Event(EventMessage::EventDeleteScoped("standup".into(), scope)),
		);
		assert_eq!(state.calendar.pending_delete_scope, scope);
		assert!(state.calendar.event("standup").is_some());
		let _ = crate::app::update(
			&mut state,
			Message::Event(EventMessage::EventDeleteCancelled),
		);
	}
}

#[test]
fn a_repeating_time_block_can_be_deleted_with_its_planned_tasks() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let event = state
		.calendar
		.events
		.iter_mut()
		.find(|e| e.id == "standup")
		.unwrap();
	event.details.recurring_event_id = Some("series".into());
	let calendar_id = event.calendar_id.clone();
	state.calendar.open_event = Some("standup".into());
	state.calendar.edit_draft = Some(calendar::EditDraft::from_event(
		state.calendar.event("standup").unwrap(),
	));
	let _ = crate::app::update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditDeleteMenuToggled),
	);
	let metrics = Metrics::of(Size::new(360.0, 800.0));
	let labels = [
		"Delete current and future events including planned tasks",
		"Delete all events including planned tasks",
	];
	// Only a time block, an event on the app's calendar, has planned tasks.
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		details_pane(&state, &metrics),
	);
	assert!(ui.find("Delete all events").is_ok());
	for label in labels {
		assert!(ui.find(label).is_err());
	}
	drop(ui);
	state.config.calendar.app_calendar = Some(calendar_id);
	for (label, scope) in labels.into_iter().zip([
		calendar::SaveScope::CurrentAndFuture,
		calendar::SaveScope::All,
	]) {
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			details_pane(&state, &metrics),
		);
		let plain = ui
			.find(label.trim_end_matches(" including planned tasks"))
			.unwrap()
			.bounds();
		assert!(ui.find(label).unwrap().bounds().y > plain.y);
		ui.click(label).unwrap();
		let message = ui.into_messages().next().unwrap();
		assert!(matches!(
			&message,
			Message::Event(EventMessage::EventDeleteWithTasks(id, s)) if id == "standup" && *s == scope
		));
		let _ = crate::app::update(&mut state, message);
		assert!(state.calendar.pending_delete_with_tasks);
		assert_eq!(state.calendar.pending_delete_scope, scope);
		let mut confirmation = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			delete_confirmation(&state, &metrics),
		);
		assert!(
			confirmation
				.find("The tasks and habits planned in them are deleted too.")
				.is_ok()
		);
		drop(confirmation);
		let _ = crate::app::update(
			&mut state,
			Message::Event(EventMessage::EventDeleteCancelled),
		);
		let _ = crate::app::update(
			&mut state,
			Message::EventEdit(EventEditMessage::EventEditDeleteMenuToggled),
		);
	}
	// A plain delete does not carry the choice over.
	let _ = crate::app::update(
		&mut state,
		Message::Event(EventMessage::EventDeleteScoped(
			"standup".into(),
			calendar::SaveScope::All,
		)),
	);
	assert!(!state.calendar.pending_delete_with_tasks);
}

#[test]
fn a_single_time_block_with_planned_tasks_offers_deleting_them_too() {
	use crate::timeblocking::{self as tb, Metadata};
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	let block = snapshot
		.events
		.iter()
		.find(|event| event.id == "standup")
		.unwrap()
		.clone();
	assert!(!block.is_recurring());
	state.config.calendar.app_calendar = Some(block.calendar_id.clone());
	let mut task = block.clone();
	task.id = "task:planned".into();
	task.calendar_id = "tasks:list".into();
	task.title = "Assigned task".into();
	task.all_day = true;
	task.details.task_data = Some(crate::task_db::TaskData {
		id: 100,
		metadata: Metadata {
			block: Some(tb::block_key(&block)),
			minutes: 30,
			..Metadata::default()
		},
	});
	snapshot.events = vec![block.clone()];
	state.calendar = calendar::Store::with_snapshot(snapshot);
	state.calendar.open_event = Some("standup".into());
	state.calendar.edit_draft = Some(calendar::EditDraft::from_event(&block));
	let metrics = Metrics::of(Size::new(360.0, 800.0));
	let label = "Delete including planned tasks";
	let _ = crate::app::update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditDeleteMenuToggled),
	);
	// With nothing planned in it, Delete stays a plain trash icon button.
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		details_pane(&state, &metrics),
	);
	assert!(ui.find(iced::widget::Id::new("event-delete")).is_ok());
	assert!(ui.find(iced::widget::Id::new("event-delete-menu")).is_err());
	assert!(ui.find(label).is_err());
	drop(ui);
	state.calendar.add_event(task);
	assert!(!tb::assigned(&state, &block).is_empty());
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		details_pane(&state, &metrics),
	);
	assert!(ui.find("Delete all events").is_err());
	// The upward delete menu appears above the trash button.
	assert!(
		ui.find(label).unwrap().bounds().y
			< ui.find(iced::widget::Id::new("event-delete"))
				.unwrap()
				.bounds()
				.y
	);
	ui.click(label).unwrap();
	let message = ui.into_messages().next().unwrap();
	assert!(matches!(
		&message,
		Message::Event(EventMessage::EventDeleteWithTasks(id, calendar::SaveScope::Current))
			if id == "standup"
	));
	let _ = crate::app::update(&mut state, message);
	assert!(state.calendar.pending_delete_with_tasks);
	let mut confirmation = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		delete_confirmation(&state, &metrics),
	);
	assert!(
		confirmation
			.find("Delete this event and its planned tasks?")
			.is_ok()
	);
	drop(confirmation);
	// The block and its planned tasks stay in view, locked by the local
	// edits, until Google confirms the delete; then they leave together.
	let _ = crate::app::update(
		&mut state,
		Message::Event(EventMessage::EventDeleted("standup".into(), Ok(()))),
	);
	assert!(state.calendar.event("standup").is_some());
	assert!(state.calendar.event("task:planned").is_some());
	assert!(state.calendar.open_event.is_none());
}

#[test]
fn a_plain_block_delete_leaves_its_planned_tasks_in_view() {
	use crate::timeblocking::{self as tb, Metadata};
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	let block = snapshot
		.events
		.iter()
		.find(|event| event.id == "standup")
		.unwrap()
		.clone();
	state.config.calendar.app_calendar = Some(block.calendar_id.clone());
	let mut task = block.clone();
	task.id = "task:planned".into();
	task.calendar_id = "tasks:list".into();
	task.details.task_data = Some(crate::task_db::TaskData {
		id: 100,
		metadata: Metadata {
			block: Some(tb::block_key(&block)),
			..Metadata::default()
		},
	});
	snapshot.events = vec![block, task];
	state.calendar = calendar::Store::with_snapshot(snapshot);
	for message in [
		EventMessage::EventDeleteRequested("standup".into()),
		EventMessage::EventDeleted("standup".into(), Ok(())),
	] {
		let _ = crate::app::update(&mut state, Message::Event(message));
	}
	// The block stays until Google confirms the delete.
	assert!(state.calendar.event("standup").is_some());
	assert!(state.calendar.event("task:planned").is_some());
}

#[test]
fn save_split_button_keeps_the_arrow_target_separate_and_opens_scoped_actions() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	for habit in [false, true] {
		let mut event = state.calendar.event("standup").unwrap().clone();
		event.details.habit = habit;
		event.details.recurring_event_id = Some("series".into());
		state.calendar.edit_draft = Some(calendar::EditDraft::from_event(&event));
		for width in [200.0, 300.0] {
			let metrics = Metrics::of(Size::new(width, 160.0));
			// Check both edges and the middle of the 36px upward arrow target.
			for x in [width - 34.0, width - 18.0, width - 2.0] {
				let mut ui = iced_test::Simulator::with_size(
					Default::default(),
					metrics.size,
					event_save_control(&state, &event, &metrics),
				);
				assert!(ui.find("Save current and future events").is_err());
				ui.point_at(Point::new(x, 20.0));
				ui.simulate(iced_test::simulator::click());
				let messages: Vec<_> = ui.into_messages().collect();
				assert_eq!(messages.len(), 1);
				assert!(matches!(
					messages[0],
					Message::EventEdit(EventEditMessage::EventEditSaveMenuToggled)
				));
			}
			let mut ui = iced_test::Simulator::with_size(
				Default::default(),
				metrics.size,
				event_save_control(&state, &event, &metrics),
			);
			ui.click("Save").unwrap();
			assert!(ui.into_messages().any(|message| matches!(
				message,
				Message::EventEdit(EventEditMessage::EventEditSaveRequested)
			)));
		}
		let _ = crate::app::update(
			&mut state,
			Message::EventEdit(EventEditMessage::EventEditSaveMenuToggled),
		);
		for (label, expected) in [
			(
				"Save current and future events",
				calendar::SaveScope::CurrentAndFuture,
			),
			("Save all events", calendar::SaveScope::All),
		] {
			let metrics = Metrics::of(Size::new(300.0, 200.0));
			let mut ui = iced_test::Simulator::with_size(
				Default::default(),
				metrics.size,
				event_save_control(&state, &event, &metrics),
			);
			ui.click(label).unwrap();
			assert!(ui.into_messages().any(|message| matches!(message, Message::EventEdit(EventEditMessage::EventEditSaveScoped(scope)) if scope == expected)));
		}
	}
}

#[test]
fn habit_creation_has_one_save_button_and_existing_habits_disable_scopes_while_busy() {
	let mut state = State::blank();
	let mut event = calendar::sample_snapshot().events[1].clone();
	event.id = crate::habits::NEW_HABIT_ID.into();
	event.details.habit = true;
	state.calendar.edit_draft = Some(calendar::EditDraft::from_event(&event));
	let metrics = Metrics::of(Size::new(300.0, 200.0));
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		event_save_control(&state, &event, &metrics),
	);
	assert!(ui.find(iced::widget::Id::new("event-save-menu")).is_err());
	ui.click("Save").unwrap();
	assert!(matches!(
		ui.into_messages().next(),
		Some(Message::EventEdit(EventEditMessage::EventEditSaveRequested))
	));

	event.id = "habit-instance".into();
	for loading in [false, true] {
		let mut draft = calendar::EditDraft::from_event(&event);
		draft.loading = loading;
		draft.saving = !loading;
		state.calendar.edit_draft = Some(draft);
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			event_save_control(&state, &event, &metrics),
		);
		ui.click(if loading { "Save" } else { "Saving…" }).unwrap();
		ui.click(iced::widget::Id::new("event-save-menu")).unwrap();
		assert!(ui.into_messages().next().is_none());
	}
}

#[test]
fn save_menu_overlays_the_scroll_pane_without_changing_layout() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let mut event = state.calendar.event("standup").unwrap().clone();
	event.details.recurring_event_id = Some("series".into());
	state.calendar.edit_draft = Some(calendar::EditDraft::from_event(&event));
	let metrics = Metrics::of(Size::new(400.0, 400.0));
	fn form<'a>(state: &'a State, event: &'a Event, metrics: &Metrics) -> Element<'a, Message> {
		iced::widget::column![
			Space::new().height(200.0),
			row![
				scrollable(iced::widget::column![
					Space::new().height(90.0),
					event_save_control(state, event, metrics)
				])
				.width(280.0)
				.height(140.0),
				text("Beside the pane"),
			],
			button("Below the pane").on_press(Message::Event(EventMessage::EventClosed)),
		]
		.into()
	}
	let mut closed = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		form(&state, &event, &metrics),
	);
	let below = closed.find("Below the pane").unwrap().bounds();
	let beside = closed.find("Beside the pane").unwrap().bounds();
	let save = closed.find("Save").unwrap().bounds();
	let snapshots =
		std::env::temp_dir().join(format!("timeparagon-save-overlay-{}", std::process::id()));
	std::fs::create_dir_all(&snapshots).unwrap();
	let closed_image = snapshots.join("closed.png");
	closed
		.snapshot(&Theme::Light)
		.unwrap()
		.matches_image(&closed_image)
		.unwrap();
	closed
		.click(iced::widget::Id::new("event-save-menu"))
		.unwrap();
	let toggle = closed
		.into_messages()
		.find(|message| {
			matches!(
				message,
				Message::EventEdit(EventEditMessage::EventEditSaveMenuToggled)
			)
		})
		.unwrap();
	let _ = crate::app::update(&mut state, toggle);
	let mut open = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		form(&state, &event, &metrics),
	);
	assert_eq!(open.find("Below the pane").unwrap().bounds(), below);
	assert_eq!(open.find("Beside the pane").unwrap().bounds(), beside);
	assert_eq!(open.find("Save").unwrap().bounds(), save);
	assert!(
		!open
			.snapshot(&Theme::Light)
			.unwrap()
			.matches_image(&closed_image)
			.unwrap(),
		"The open menu must actually paint over the unchanged pane"
	);
	std::fs::remove_dir_all(snapshots).unwrap();
	// The upward menu opens ABOVE the Save button and stays interactive.
	assert!(open.find("Save all events").unwrap().bounds().y < save.y);
	open.click("Save all events").unwrap();
	let messages: Vec<_> = open.into_messages().collect();
	assert_eq!(messages.len(), 1);
	assert!(matches!(
		messages[0],
		Message::EventEdit(EventEditMessage::EventEditSaveScoped(
			calendar::SaveScope::All
		))
	));
	// Clicking outside dismisses the menu without activating the pane beneath it.
	let mut open = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		form(&state, &event, &metrics),
	);
	open.point_at(Point::new(380.0, 350.0));
	open.simulate(iced_test::simulator::click());
	assert!(matches!(
		open.into_messages().next(),
		Some(Message::EventEdit(
			EventEditMessage::EventEditSaveMenuToggled
		))
	));
	let mut open = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		form(&state, &event, &metrics),
	);
	open.tap_key(iced::keyboard::key::Named::Escape);
	assert!(matches!(
		open.into_messages().next(),
		Some(Message::EventEdit(
			EventEditMessage::EventEditSaveMenuToggled
		))
	));
}

#[test]
fn a_habit_uses_the_shared_end_clock_and_duration_controls() {
	for width in [240.0, 360.0] {
		let mut state = State::blank();
		let mut snapshot = calendar::sample_snapshot();
		let habit = snapshot
			.events
			.iter_mut()
			.find(|e| e.id == "standup")
			.unwrap();
		habit.details.habit = true;
		state.calendar = calendar::Store::with_snapshot(snapshot);
		state.calendar.open_event = Some("standup".into());
		let event = state.calendar.event("standup").unwrap();
		state.calendar.edit_draft = Some(calendar::EditDraft::from_event(event));
		let metrics = Metrics::of(Size::new(width, 1000.0));
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			details_pane(&state, &metrics),
		);
		assert!(ui.find("30 min").is_ok());
		ui.click("+").unwrap();
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::EventEdit(EventEditMessage::EventEditLengthChanged(45))
		)));

		let end = state.calendar.edit_draft.as_ref().unwrap().end_text.clone();
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			details_pane(&state, &metrics),
		);
		ui.click(end.as_str()).unwrap();
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::Picker(crate::ui::controls::Action::Clock(Some(key))) if key == "standup:end"
		)));
		state.clock_open = Some("standup:end".into());
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			details_pane(&state, &metrics),
		);
		let evening = format!("{}:{}", end[..2].parse::<u32>().unwrap() + 12, &end[3..]);
		ui.click("Night").unwrap();
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::EventEdit(EventEditMessage::EventEditEndChanged(value)) if value == evening
		)));
	}
}

#[test]
fn the_all_day_control_offers_intraday_combined_and_only() {
	use calendar::all_day::Mode;
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	state.calendar.open_event = Some("standup".into());
	state.calendar.begin_edit("standup");
	state.calendar.open_event = Some("standup".into());
	let metrics = Metrics::of(Size::new(360.0, 1000.0));
	fn render<'a>(state: &'a State, metrics: &Metrics) -> iced_test::Simulator<'a, Message> {
		iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			details_pane(state, metrics),
		)
	}
	let mut ui = render(&state, &metrics);
	assert!(ui.find("Intraday").is_ok());
	for mode in Mode::ALL {
		assert!(ui.find(crate::ui::time_span::mode_id(mode)).is_ok());
	}
	ui.click(crate::ui::time_span::mode_id(Mode::Combined))
		.unwrap();
	let message = ui
		.into_messages()
		.find(|message| {
			matches!(
				message,
				Message::EventEdit(EventEditMessage::EventEditAllDayMode(Mode::Combined))
			)
		})
		.expect("pressing the middle picks All-day combined");
	let _ = crate::app::update(&mut state, message);

	// Combined keeps the timed event's times.
	let draft = state.calendar.edit_draft.as_ref().unwrap();
	assert_eq!(draft.all_day_mode(), Mode::Combined);
	assert!(!draft.all_day);
	let mut ui = render(&state, &metrics);
	assert!(ui.find("All-day combined").is_ok());
	assert!(ui.find("30 min").is_ok());
	drop(ui);

	// All-day only has no clock times.
	let _ = crate::app::update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditAllDayMode(Mode::Only)),
	);
	let mut ui = render(&state, &metrics);
	assert!(ui.find("All-day only").is_ok());
	assert!(ui.find("30 min").is_err());
}

#[test]
fn either_half_of_a_combined_pair_opens_as_the_pair() {
	use calendar::all_day::Mode;
	let mut snapshot = calendar::sample_snapshot();
	let timed = snapshot
		.events
		.iter_mut()
		.find(|e| e.id == "standup")
		.unwrap();
	timed.details.all_day_pair = Some("pair".into());
	let mut whole = timed.clone();
	whole.id = "standup-day".into();
	whole.all_day = true;
	whole.start = calendar::at_clock(timed.start.date_naive(), 0, 0);
	whole.end = whole.start + chrono::Duration::days(1);
	let (start, end) = (timed.start, timed.end);
	snapshot.events.push(whole);
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(snapshot);
	for id in ["standup", "standup-day"] {
		state.calendar.begin_edit(id);
		let draft = state.calendar.edit_draft.as_ref().unwrap();
		assert_eq!(draft.id, id);
		assert_eq!(draft.all_day_mode(), Mode::Combined, "{id}");
		assert_eq!((draft.start, draft.end), (start, end), "{id}");
	}
}

#[test]
fn an_open_event_is_edited_in_the_pane_without_an_edit_popup() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	state.calendar.open_event = Some("standup".into());
	let event = state.calendar.event("standup").unwrap();
	state.calendar.edit_draft = Some(calendar::EditDraft::from_event(event));
	let metrics = Metrics::of(Size::new(300.0, 800.0));
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(300.0, 800.0),
		details_pane(&state, &metrics),
	);
	assert!(ui.find("Start").is_ok());
	assert!(ui.find("End").is_ok());
	assert!(ui.find("30 min").is_ok());
	// The stepper between the ends lengthens by a quarter hour.
	let _ = ui.click("+").unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::EventEdit(EventEditMessage::EventEditLengthChanged(45))
	)));
	// The start's time is one field that opens a popover of its hours and
	// minutes.
	let start = state
		.calendar
		.edit_draft
		.as_ref()
		.unwrap()
		.start_text
		.clone();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(300.0, 800.0),
		details_pane(&state, &metrics),
	);
	assert!(ui.find("Hour").is_err());
	let _ = ui.click(start.as_str()).unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::Picker(crate::ui::controls::Action::Clock(Some(key))) if key == "standup:start"
	)));
	state.clock_open = Some("standup:start".into());
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(300.0, 800.0),
		details_pane(&state, &metrics),
	);
	// Night moves the morning start to the same time in the evening.
	assert!(start.as_str() < "12:00", "{start}");
	let evening = format!(
		"{}:{}",
		start[..2].parse::<u32>().unwrap() + 12,
		&start[3..]
	);
	let _ = ui.click("Night").unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::EventEdit(EventEditMessage::EventEditStartChanged(value)) if value == evening
	)));
	// The minute readout turns the dial over to minutes.
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(300.0, 800.0),
		details_pane(&state, &metrics),
	);
	let _ = ui.click(&start[3..]).unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::Picker(crate::ui::controls::Action::ClockMinutes(true))
	)));
	state.clock_open = None;
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(300.0, 800.0),
		details_pane(&state, &metrics),
	);
	// A one-off event has nothing to scope a save or delete to.
	assert!(ui.find("Save").is_ok());
	assert!(ui.find(iced::widget::Id::new("event-delete")).is_ok());
	assert!(ui.find(iced::widget::Id::new("event-save-menu")).is_err());
	assert!(ui.find(iced::widget::Id::new("event-delete-menu")).is_err());
	assert!(ui.find("Labels").is_ok());
	assert!(ui.find("Description").is_ok());
	assert!(ui.find("Details").is_ok());
	assert!(ui.find("Edit").is_err());
}

#[test]
fn details_organization_meeting_and_labels_follow_reorganized_layout() {
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	snapshot.calendars.push(calendar::Calendar {
		id: "secondary@example.com".into(),
		name: "Secondary".into(),
		color: Color::from_rgb8(0x33, 0x88, 0x44),
		primary: false,
		selected_by_google: true,
	});
	let standup = snapshot
		.events
		.iter_mut()
		.find(|e| e.id == "standup")
		.unwrap();
	standup.details.organizer = "Alice".into();
	standup.details.organizer_email = "alice@example.com".into();
	standup.details.attendance.organizer = true;
	standup.details.link = "https://calendar.google.com/event?eid=123".into();
	state.calendar = calendar::Store::with_snapshot(snapshot);
	let _ = crate::app::update(
		&mut state,
		Message::Event(EventMessage::EventOpened("standup".into())),
	);
	let metrics = Metrics::of(Size::new(420.0, 1400.0));
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		details_pane(&state, &metrics),
	);
	// Details contains Calendar, Description, Location in that order.
	let cal = ui.find("Calendar").unwrap().bounds();
	let desc = ui.find("Description").unwrap().bounds();
	let loc = ui.find("Location").unwrap().bounds();
	assert!(cal.y < desc.y && desc.y < loc.y);
	// Organization has "Add project" (without '+'), "Add label", and Notes below.
	assert!(ui.find("+ Add project").is_err());
	let add_proj = ui.find("Add project").unwrap().bounds();
	let add_label = ui.find("Add label").unwrap().bounds();
	assert!(loc.y < add_proj.y && add_proj.y < add_label.y);
	// Meeting has Organizer at top, Video call below, then Guests & Guest permissions in 2 columns.
	let org = ui.find("Organizer").unwrap().bounds();
	let video = ui.find("Video call").unwrap().bounds();
	let guests = ui.find("Guests").unwrap().bounds();
	let perms = ui.find("Guest permissions").unwrap().bounds();
	assert!(org.y < video.y && video.y < guests.y);
	assert_eq!(guests.y, perms.y);
	assert!(guests.x + guests.width <= perms.x);
	// Clicking "Add label" opens search + "Create label".
	ui.click("Add label").unwrap();
	let toggle = ui.into_messages().next().unwrap();
	let _ = crate::app::update(&mut state, toggle);
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		details_pane(&state, &metrics),
	);
	assert!(ui.find("Create label").is_ok());
	// Clicking Open in Google Calendar icon opens the event's link.
	ui.click(iced::widget::Id::new("open-in-google-calendar"))
		.unwrap();
	assert!(ui.into_messages().any(|m| matches!(
		m,
		Message::OpenEventLink(url) if url == "https://calendar.google.com/event?eid=123"
	)));
}

#[test]
fn event_title_click_enters_rename_and_enter_saves() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let _ = crate::app::update(
		&mut state,
		Message::Event(EventMessage::EventOpened("standup".into())),
	);
	let metrics = Metrics::of(Size::new(400.0, 1000.0));
	let title = state.calendar.event("standup").unwrap().title.clone();
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		details_pane(&state, &metrics),
	);
	ui.click(title.as_str()).unwrap();
	assert!(
		ui.into_messages()
			.any(|m| matches!(m, Message::Event(EventMessage::EventTitleEdit)))
	);
	let _ = crate::app::update(&mut state, Message::Event(EventMessage::EventTitleEdit));
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		details_pane(&state, &metrics),
	);
	ui.click(title.as_str()).unwrap();
	ui.typewrite(" renamed");
	ui.tap_key(iced::keyboard::key::Named::Enter);
	assert!(ui.into_messages().any(|m| matches!(
		m,
		Message::EventEdit(EventEditMessage::EventEditSaveRequested)
	)));
}

#[test]
fn a_habit_planned_in_a_block_opens_with_habit_details() {
	for focus in [false, true] {
		let mut state = State::blank();
		state.config.calendar.app_calendar = Some("work".into());
		state
			.habits
			.library
			.habits
			.push(crate::habits::Habit::new("read", "Read a book"));
		let mut snapshot = calendar::sample_snapshot();
		let mut planned = snapshot
			.events
			.iter()
			.find(|e| e.id == "standup")
			.unwrap()
			.clone();
		planned.id = "planned-read".into();
		planned.title = "Read a book".into();
		planned.details = Default::default();
		planned.details.task_data = Some(crate::task_db::TaskData {
			id: 42,
			metadata: crate::timeblocking::Metadata {
				habit_id: Some("read".into()),
				block: Some("work/standup".into()),
				minutes: 30,
				..Default::default()
			},
		});
		snapshot.events.push(planned);
		state.calendar = calendar::Store::with_snapshot(snapshot);
		if focus {
			state.timeblocking.focus = Some("standup".into());
		}
		let _ = crate::app::update(
			&mut state,
			Message::Event(EventMessage::EventOpened("planned-read".into())),
		);
		let metrics = Metrics::of(Size::new(440.0, 2200.0));
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			details_pane(&state, &metrics),
		);
		for label in [
			"Habit",
			"Start",
			"End",
			"Repeat",
			"Record habit",
			"Mark as done",
		] {
			assert!(ui.find(label).is_ok(), "{label}, focus={focus}");
		}
		assert!(ui.find("Ignore Task").is_err());
		assert!(ui.find("Deadline").is_err());
		ui.click("Record habit").unwrap();
		assert!(ui.into_messages().any(
			|m| matches!(m, Message::Habits(crate::habits::Action::OpenDay(id, _)) if id == "read")
		));
	}
}

#[test]
fn renaming_a_habit_updates_its_occurrences_and_their_readonly_editors() {
	let mut state = State::blank();
	state
		.habits
		.library
		.habits
		.push(crate::habits::Habit::new("read", "Read"));
	let mut snapshot = calendar::sample_snapshot();
	let mut independent = snapshot
		.events
		.iter()
		.find(|e| e.id == "standup")
		.unwrap()
		.clone();
	independent.id = "independent".into();
	independent.title = "Old copied title".into();
	independent.details.habit = true;
	independent.details.habit_id = Some("read".into());
	let mut planned = independent.clone();
	planned.id = "planned".into();
	planned.details = Default::default();
	planned.details.task_data = Some(crate::task_db::TaskData {
		id: 42,
		metadata: crate::timeblocking::Metadata {
			habit_id: Some("read".into()),
			..Default::default()
		},
	});
	snapshot.events.extend([independent, planned]);
	state.calendar = calendar::Store::with_snapshot(snapshot);
	for id in ["independent", "planned"] {
		let _ = crate::app::update(
			&mut state,
			Message::Event(EventMessage::EventOpened(id.into())),
		);
		assert_eq!(state.calendar.event(id).unwrap().title, "Read");
		let mut form = crate::habits::Form::from_habit(state.habits.library.habit("read").unwrap());
		form.name = format!("Read · {id}");
		state.habits.form = Some(form);
		let _ = crate::app::update(&mut state, Message::Habits(crate::habits::Action::SaveForm));
		let name = format!("Read · {id}");
		for occurrence in ["independent", "planned"] {
			assert_eq!(state.calendar.event(occurrence).unwrap().title, name);
		}
		assert_eq!(state.calendar.edit_draft.as_ref().unwrap().title, name);
		let _ = crate::app::update(&mut state, Message::Event(EventMessage::EventTitleEdit));
		let _ = crate::app::update(
			&mut state,
			Message::EventEdit(EventEditMessage::EventEditTitleChanged("Wrong".into())),
		);
		assert!(!state.calendar.edit_draft.as_ref().unwrap().editing_title);
		assert_eq!(state.calendar.edit_draft.as_ref().unwrap().title, name);
		let metrics = Metrics::of(Size::new(440.0, 2200.0));
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			details_pane(&state, &metrics),
		);
		ui.click(name.as_str()).unwrap();
		assert!(
			!ui.into_messages()
				.any(|m| matches!(m, Message::Event(EventMessage::EventTitleEdit)))
		);
		state.habits.library.habit_mut("read").unwrap().name = "Read".into();
	}
}

#[test]
fn the_new_event_pane_shows_the_shared_repeat_controls() {
	let mut state = State::blank();
	let start = calendar::at_clock(chrono::NaiveDate::from_ymd_opt(2026, 10, 28).unwrap(), 9, 0);
	state.calendar.draft = Some(calendar::Draft::new(
		"primary".into(),
		start,
		start + chrono::Duration::minutes(45),
	));
	let _ = crate::app::update(
		&mut state,
		Message::EventDraft(EventDraftMessage::EventDraftKindSelected(
			calendar::DraftKind::Event,
		)),
	);
	let metrics = Metrics::of(Size::new(800.0, 2400.0));
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(800.0, 2400.0),
		details_pane(&state, &metrics),
	);
	// A new event does not repeat until the switch is turned on.
	assert!(ui.find("When").is_err());
	ui.click("Repeat").unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::EventEdit(EventEditMessage::EventEditRecurrence(
			crate::recurrence::Action::Repeat(crate::recurrence::RepeatMode::Weekly)
		))
	)));
}

#[test]
fn task_visibility_keeps_time_block_actions_in_place() {
	use crate::timeblocking::{self as tb, Metadata};
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	let mut block = snapshot
		.events
		.iter()
		.find(|event| event.id == "standup")
		.unwrap()
		.clone();
	block.start = block.start.with_hour(1).unwrap().with_minute(0).unwrap();
	block.end = block.start + chrono::Duration::hours(1);
	state.config.calendar.app_calendar = Some(block.calendar_id.clone());
	let block_id = block.id.clone();
	let mut task = block.clone();
	task.id = "task:planned".into();
	task.calendar_id = "tasks:list".into();
	task.title = "Assigned task".into();
	task.all_day = true;
	task.details.task_data = Some(crate::task_db::TaskData {
		id: 100,
		metadata: Metadata {
			block: Some(tb::block_key(&block)),
			minutes: 30,
			..Metadata::default()
		},
	});
	let mut standalone = task.clone();
	standalone.id = "task:standalone".into();
	standalone.all_day = false;
	standalone.start = block.start.with_hour(3).unwrap().with_minute(0).unwrap();
	standalone.end = standalone.start + chrono::Duration::minutes(30);
	standalone.details.description.clear();
	snapshot.events = vec![block, task, standalone];
	state.calendar = calendar::Store::with_snapshot(snapshot);
	let size = Size::new(600.0, 1440.0);
	let metrics = Metrics::of(size);
	for show in [true, false, true] {
		let _ = crate::app::update(
			&mut state,
			Message::Settings(SettingsMessage::ShowTasksToggled(show)),
		);
		assert_eq!(
			state
				.calendar
				.timed_events(&state.config.calendar)
				.any(|event| event.id == "task:standalone"),
			show
		);
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			size,
			day_grid(&state, &metrics, crate::clock::now()),
		);
		// The block action uses the space previously occupied by task rows.
		ui.point_at(Point::new(400.0, state.calendar.hour_height * 2.0 - 10.0));
		ui.simulate([
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
			iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
		]);
		assert!(
			ui.into_messages().any(|message| matches!(message,
            Message::TimeBlocking(crate::timeblocking::Action::View(id)) if id == block_id)),
			"the block action must remain clickable with show_tasks={show}"
		);
	}
}

#[test]
fn a_planned_time_block_keeps_its_hover_outline_until_closed() {
	use crate::timeblocking::{self as tb, Action};
	fn render(state: &State) -> iced_test::Simulator<'_, Message> {
		let metrics = Metrics::of(Size::new(600.0, 240.0));
		let now = calendar::at_clock(state.calendar.day, 12, 0);
		iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			day_canvas(state, &metrics, now, state.calendar.day, false),
		)
	}
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	snapshot.events.retain(|event| event.id == "standup");
	let block = &mut snapshot.events[0];
	block.start = calendar::at_clock(snapshot.day, 1, 0);
	block.end = block.start + chrono::Duration::hours(1);
	state.config.calendar.app_calendar = Some(block.calendar_id.clone());
	state.calendar = calendar::Store::with_snapshot(snapshot);
	state.calendar.hour_height = 60.0;
	let images = tempfile::tempdir().unwrap();
	let plain_image = images.path().join("plain.png");
	let hover_image = images.path().join("hover.png");
	let mut ui = render(&state);
	ui.snapshot(&Theme::Light)
		.unwrap()
		.matches_image(&plain_image)
		.unwrap();
	ui.point_at(Point::new(120.0, 90.0));
	let hovered = ui.snapshot(&Theme::Light).unwrap();
	assert!(!hovered.matches_image(&plain_image).unwrap());
	hovered.matches_image(&hover_image).unwrap();
	drop(ui);

	let _ = tb::update(&mut state, Action::Plan("standup".into()));
	let mut ui = render(&state);
	assert!(
		ui.snapshot(&Theme::Light)
			.unwrap()
			.matches_image(&hover_image)
			.unwrap()
	);
	// Pointing at the planned block must not paint the same outline twice.
	ui.point_at(Point::new(120.0, 90.0));
	assert!(
		ui.snapshot(&Theme::Light)
			.unwrap()
			.matches_image(&hover_image)
			.unwrap()
	);
	drop(ui);

	let _ = tb::update(&mut state, Action::Close);
	assert!(
		render(&state)
			.snapshot(&Theme::Light)
			.unwrap()
			.matches_image(&plain_image)
			.unwrap()
	);
}

#[test]
fn time_block_regions_dispatch_different_actions() {
	// (x fraction, y fraction, expected: 0 = focus, 1 = plan, 2 = details)
	for (width, columns, x, y, expected) in [
		(600.0, 1, 0.8, 0.2, 1),
		(600.0, 1, 0.8, 0.8, 0),
		(600.0, 1, 0.8, 0.5, 2),
		(600.0, 1, 0.997, 0.25, 2),
		(600.0, 1, 0.2, 0.1, 2),
		(600.0, 1, 0.2, 0.9, 2),
		(240.0, 3, 0.9, 0.2, 1),
		(240.0, 3, 0.9, 0.8, 0),
		(240.0, 3, 0.1, 0.5, 2),
	] {
		let mut canvas = canvas_with_one_block();
		canvas.blocks[0].time_block = true;
		canvas.blocks[0].columns = columns;
		let bounds = canvas.block_rect(&canvas.blocks[0], width);
		assert_eq!(bounds, canvas.rect_for(&canvas.blocks[0], width, 540, 570));
		let (label, focus, plan) = block_actions(bounds);
		assert_eq!(label.x, bounds.x);
		assert_eq!(focus.x, plan.x);
		assert!(focus.x > label.x + label.width);
		assert!(plan.y > bounds.y);
		assert!(plan.height < bounds.height / 2.0);
		assert!(focus.y > plan.y + plan.height);
		assert!(focus.y + focus.height < bounds.y + bounds.height);
		assert!(focus.x + focus.width < bounds.x + bounds.width);
		let element: Element<'_, Message> = canvas_widget(canvas).width(width).height(1440).into();
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(width, 1440.0),
			element,
		);
		ui.point_at(Point::new(
			bounds.x + bounds.width * x,
			bounds.y + bounds.height * y,
		));
		ui.simulate([
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
			iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
		]);
		let messages: Vec<_> = ui.into_messages().collect();
		match expected {
			0 => assert!(messages.iter().any(|m| matches!(
				m,
				Message::TimeBlocking(crate::timeblocking::Action::View(id)) if id == "standup"
			))),
			1 => assert!(messages.iter().any(|m| matches!(
				m,
				Message::TimeBlocking(crate::timeblocking::Action::Plan(id)) if id == "standup"
			))),
			_ => assert!(
				messages.iter().any(
					|m| matches!(m, Message::Event(EventMessage::EventOpened(id)) if id == "standup")
				),
				"expected details at ({x}, {y}) in {width}px/{columns} columns, got {messages:?}"
			),
		}
	}
}

#[test]
fn a_task_released_over_a_time_block_assigns_it_instead_of_creating_an_event() {
	let mut canvas = canvas_with_one_block();
	canvas.blocks[0].time_block = true;
	canvas.external_drag = true;
	let element: Element<'_, Message> = canvas_widget(canvas).width(240).height(1440).into();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(240.0, 1440.0),
		element,
	);
	ui.point_at(Point::new(90.0, 550.0));
	ui.simulate([iced::Event::Mouse(mouse::Event::ButtonReleased(
		mouse::Button::Left,
	))]);
	let messages: Vec<_> = ui.into_messages().collect();
	assert!(messages.iter().any(|m| matches!(m, Message::TimeBlocking(crate::timeblocking::Action::DropBlock(id)) if id == "standup")));
	assert!(!messages.iter().any(|m| matches!(
		m,
		Message::EventDraft(EventDraftMessage::EventDraftStarted { .. })
	)));
}

/// A 9:00–9:30 task in the left half of a 600px grid, beside a 9:00–11:00
/// time block in the right half, for the drag-into-a-block tests. The zoom is
/// 60, so a minute is a pixel.
fn canvas_with_a_task_beside_a_block() -> DayCanvas {
	let mut canvas = canvas_with_one_block();
	let task = &mut canvas.blocks[0];
	task.id = "task".into();
	task.title = "Read".into();
	task.columns = 2;
	task.block_minutes = Some(30);
	let block = Block {
		id: "block".into(),
		title: "Deep work".into(),
		start_min: 9 * 60,
		end_min: 11 * 60,
		column: 1,
		time_block: true,
		block_minutes: None,
		..canvas.blocks[0].clone()
	};
	canvas.blocks.push(block);
	canvas
}

/// The middle of the task, and a point on the block, in the grid above.
fn task_and_block_points(canvas: &DayCanvas) -> (Point, Point) {
	let task = canvas.block_rect(&canvas.blocks[0], 600.0);
	let block = canvas.block_rect(&canvas.blocks[1], 600.0);
	(task.center(), Point::new(block.x + 20.0, 600.0))
}

/// Presses at `from`, moves through `path`, and lets go at its last point.
fn drag_through(canvas: DayCanvas, from: Point, path: &[Point]) -> Vec<Message> {
	let element: Element<'_, Message> = canvas_widget(canvas).width(600).height(1440).into();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(600.0, 1440.0),
		element,
	);
	ui.point_at(from);
	ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
		mouse::Button::Left,
	))]);
	for &position in path {
		ui.point_at(position);
		ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position })]);
	}
	ui.simulate([iced::Event::Mouse(mouse::Event::ButtonReleased(
		mouse::Button::Left,
	))]);
	ui.into_messages().collect()
}

fn moved_in_time(messages: &[Message]) -> bool {
	messages
		.iter()
		.any(|m| matches!(m, Message::Event(EventMessage::EventTimeChanged { .. })))
}

#[test]
fn a_task_let_go_over_a_time_block_goes_into_it_rather_than_moving() {
	let canvas = canvas_with_a_task_beside_a_block();
	let (task, block) = task_and_block_points(&canvas);
	let messages = drag_through(canvas, task, &[block]);
	assert!(
		messages.iter().any(|m| matches!(
			m,
			Message::TimeBlocking(crate::timeblocking::Action::IntoBlock(item, block))
				if item == "task" && block == "block"
		)),
		"{messages:?}"
	);
	assert!(!moved_in_time(&messages), "{messages:?}");
	assert!(
		!messages
			.iter()
			.any(|m| matches!(m, Message::Event(EventMessage::EventOpened(_))))
	);
}

#[test]
fn a_task_dragged_over_a_time_block_and_off_again_only_moves() {
	let canvas = canvas_with_a_task_beside_a_block();
	let (task, block) = task_and_block_points(&canvas);
	// Back in the task's own column, an hour further down.
	let away = Point::new(task.x, task.y + 60.0);
	let messages = drag_through(canvas, task, &[block, away]);
	assert!(
		messages.iter().any(|m| matches!(
			m,
			Message::Event(EventMessage::EventTimeChanged { id, start, .. })
				if id == "task" && start.hour() == 10
		)),
		"{messages:?}"
	);
	assert!(!messages.iter().any(|m| matches!(
		m,
		Message::TimeBlocking(crate::timeblocking::Action::IntoBlock(..))
	)));
}

#[test]
fn only_tasks_and_habits_go_into_a_time_block() {
	// An event, a night or a block of its own moves in time as before.
	let mut canvas = canvas_with_a_task_beside_a_block();
	canvas.blocks[0].block_minutes = None;
	let (task, block) = task_and_block_points(&canvas);
	let messages = drag_through(canvas, task, &[block]);
	assert!(moved_in_time(&messages), "{messages:?}");
	assert!(!messages.iter().any(|m| matches!(
		m,
		Message::TimeBlocking(crate::timeblocking::Action::IntoBlock(..))
	)));

	// A block whose change is still being sent takes nothing in.
	let mut canvas = canvas_with_a_task_beside_a_block();
	canvas.blocks[1].pending = true;
	let messages = drag_through(canvas, task, &[block]);
	assert!(moved_in_time(&messages), "{messages:?}");
}

#[test]
fn resizing_over_a_time_block_only_changes_the_time() {
	let canvas = canvas_with_a_task_beside_a_block();
	let (_, block) = task_and_block_points(&canvas);
	let drag = |mode| Drag {
		id: "task".into(),
		mode,
		origin_y: 0.0,
		start_min: 9 * 60,
		end_min: 9 * 60 + 30,
		preview_start: 9 * 60,
		preview_end: 9 * 60 + 30,
		into: None,
	};
	assert_eq!(
		canvas.block_to_join(&drag(DragMode::Move), block, 600.0),
		Some("block".into())
	);
	for mode in [DragMode::ResizeStart, DragMode::ResizeEnd] {
		assert_eq!(canvas.block_to_join(&drag(mode), block, 600.0), None);
	}
	// Empty time, or the task's own column, is not a block.
	assert_eq!(
		canvas.block_to_join(&drag(DragMode::Move), Point::new(block.x, 800.0), 600.0),
		None
	);
}

#[test]
fn the_card_inside_the_block_follows_its_planned_tasks() {
	let mut canvas = canvas_with_a_task_beside_a_block();
	let bounds = canvas.block_rect(&canvas.blocks[1], 600.0);
	let label = block_actions(bounds).0;
	let inside = |card: Rectangle| {
		card.x >= label.x
			&& card.x + card.width <= label.x + label.width
			&& card.y >= bounds.y
			&& card.y + card.height <= bounds.y + bounds.height
	};

	// An empty block takes it at the top, under the block's own title.
	let card = canvas.card_in_block(&canvas.blocks[0], &canvas.blocks[1], 600.0);
	assert!(inside(card), "{card:?} in {bounds:?}");
	assert!(card.y > bounds.y + 10.0, "{card:?}");
	assert_eq!(card.height, 30.0);

	// With 45 minutes planned, it goes after them, as the block lays it out.
	canvas.blocks[1].tasks = vec![("other".into(), "Other".into(), 45)];
	let card = canvas.card_in_block(&canvas.blocks[0], &canvas.blocks[1], 600.0);
	assert!(inside(card), "{card:?} in {bounds:?}");
	assert_eq!(card.y, canvas.y_of(9 * 60 + 45));

	// A full block still shows it, at its foot.
	canvas.blocks[1].tasks = vec![("other".into(), "Other".into(), 180)];
	let card = canvas.card_in_block(&canvas.blocks[0], &canvas.blocks[1], 600.0);
	assert!(inside(card), "{card:?} in {bounds:?}");
	assert!(card.y + card.height > bounds.y + bounds.height - 5.0);
}

#[test]
fn a_task_held_over_a_time_block_leaves_its_neighbours_unjoined() {
	let mut canvas = canvas_with_one_block();
	canvas.blocks.push(Block {
		id: "before".into(),
		start_min: 480,
		end_min: 540,
		..canvas.blocks[0].clone()
	});
	let drag = Drag {
		id: "standup".into(),
		mode: DragMode::Move,
		origin_y: 0.0,
		start_min: 540,
		end_min: 570,
		preview_start: 540,
		preview_end: 570,
		into: None,
	};
	let corners = canvas.preview_corners(&drag);
	assert!(corners[1].bottom_left && corners[1].bottom_right);
	let lifted = Drag {
		into: Some("block".into()),
		..drag
	};
	assert!(
		canvas
			.preview_corners(&lifted)
			.iter()
			.all(|joined| *joined == layout::Joined::default())
	);
}

/// Draws a task held over a time block, for looking at by eye. The image is
/// written to the temporary directory.
#[test]
fn a_task_held_over_a_time_block_is_drawn_inside_it() {
	let mut canvas = canvas_with_a_task_beside_a_block();
	canvas.blocks[0].color = Color::from_rgb8(0x8e, 0x24, 0xaa);
	canvas.blocks[1].color = Color::from_rgb8(0x03, 0x9b, 0xe5);
	canvas.blocks[0].block_minutes = Some(60);
	canvas.blocks[1].tasks = vec![("other".into(), "Other".into(), 30)];
	let (task, block) = task_and_block_points(&canvas);
	let element: Element<'_, Message> = canvas_widget(canvas).width(600).height(720).into();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(600.0, 720.0),
		element,
	);
	ui.point_at(task);
	ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
		mouse::Button::Left,
	))]);
	ui.point_at(block);
	ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved {
		position: block,
	})]);
	let snapshots =
		std::env::temp_dir().join(format!("timeparagon-into-block-{}", std::process::id()));
	std::fs::create_dir_all(&snapshots).unwrap();
	let image = snapshots.join("into-block.png");
	assert!(
		ui.snapshot(&Theme::Light)
			.unwrap()
			.matches_image(&image)
			.unwrap()
	);
}

#[test]
fn hour_lines_match_google_calendar() {
	assert_eq!(calendar::hour_label(0), "12 AM");
	assert_eq!(calendar::hour_label(9), "9 AM");
	assert_eq!(calendar::hour_label(12), "12 PM");
	assert_eq!(calendar::hour_label(13), "1 PM");
	assert_eq!(calendar::hour_label(23), "11 PM");
}

#[test]
fn a_late_boundary_moves_the_small_hours_to_the_foot_of_the_day() {
	let day = chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
	let at = |hour, minute| {
		day.and_hms_opt(hour, minute, 0)
			.unwrap()
			.and_local_timezone(Local)
			.single()
			.unwrap()
	};

	// A 3am boundary: the day opens at 3am, so 9am is 6 hours in.
	assert_eq!(minutes_into_day(at(3, 0), day, 3 * 60), 0);
	assert_eq!(minutes_into_day(at(9, 0), day, 3 * 60), 6 * 60);

	// 1am on the day itself is before the window, so it belongs to the
	// previous day's view and comes back negative to be clamped away.
	assert_eq!(minutes_into_day(at(1, 0), day, 3 * 60), -120);

	// The next morning's small hours belong to this view, at the foot.
	let next = day.succ_opt().unwrap();
	let next_1am = next
		.and_hms_opt(1, 0, 0)
		.unwrap()
		.and_local_timezone(Local)
		.single()
		.unwrap();
	assert_eq!(minutes_into_day(next_1am, day, 3 * 60), 22 * 60);

	// Midnight keeps the plain mapping.
	assert_eq!(minutes_into_day(at(1, 0), day, 0), 60);
}

#[test]
fn scroll_up_zooms_in_and_scroll_down_zooms_out() {
	let up = zoom_steps(mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 });
	let down = zoom_steps(mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 });

	assert!(up > 0.0);
	assert!(down < 0.0);
	assert!((up + down).abs() < f32::EPSILON);
}

#[test]
fn zooming_keeps_the_row_under_the_pointer_still() {
	// A row 300px down the grid, zoomed in by 1.5x, slides to 450px. The
	// scroll has to move by the 150px difference so it stays under the
	// mouse.
	assert!((zoom_scroll_delta(300.0, 48.0, 72.0) - 150.0).abs() < 0.001);

	// Zooming out pulls the row back up, so the scroll moves the other way.
	assert!((zoom_scroll_delta(300.0, 72.0, 48.0) + 100.0).abs() < 0.001);

	// The row at the very top never moves, whatever the zoom.
	assert_eq!(zoom_scroll_delta(0.0, 48.0, 180.0), 0.0);

	// A no-op zoom, or a degenerate height, asks for no scroll at all.
	assert_eq!(zoom_scroll_delta(300.0, 48.0, 48.0), 0.0);
	assert_eq!(zoom_scroll_delta(300.0, 0.0, 48.0), 0.0);
}

/// A canvas with one 9:00–9:30 block, for the drag tests.
fn canvas_with_one_block() -> DayCanvas {
	DayCanvas {
		time_format: TimeFormat::TwentyFourHour,
		blocks: vec![Block {
			id: "standup".into(),
			title: "Standup".into(),
			when: "09:00 – 09:30".into(),
			start_min: 9 * 60,
			end_min: 9 * 60 + 30,
			column: 0,
			columns: 1,
			column_span: 1,
			color: Color::WHITE,
			editable: true,
			pending: false,
			invitation: false,
			tasks: Vec::new(),
			time_block: false,
			block_minutes: None,
			habit: None,
			completion: None,
			sleep_timer: None,
			note: None,
			location: None,
			joined: layout::Joined::default(),
		}],
		travel: Vec::new(),
		needle: None,
		alarms: Vec::new(),
		alarm_mode: false,
		hour_height: 60.0,
		gutter: GUTTER,
		compact: false,
		day_start_hour: 0,
		day: chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
		can_create: true,
		draft_open: false,
		draft_selection: None,
		selection: None,
		planned_block: None,
		external_drag: false,
		cancel_token: 0,
		drop_preview: None,
		drop_block: None,
	}
}

/// A canvas showing `day`, with its alarm mode on or off, for the alarm
/// tests. The pointer is a pixel row per minute because the zoom is 60.
fn alarm_canvas(day: chrono::NaiveDate, alarm_mode: bool) -> DayCanvas {
	let mut canvas = canvas_with_one_block();
	canvas.day = day;
	canvas.alarm_mode = alarm_mode;
	canvas
}

fn today() -> chrono::NaiveDate {
	crate::clock::now().date_naive()
}

fn click_at(canvas: DayCanvas, point: Point) -> Vec<Message> {
	let element: Element<'_, Message> = canvas_widget(canvas).width(600).height(1440).into();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(600.0, 1440.0),
		element,
	);
	ui.point_at(point);
	ui.simulate([
		iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
		iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
	]);
	ui.into_messages().collect()
}

/// A trip of `minutes` hanging off the top of the 9:00 standup.
fn trip_before_standup(minutes: u32) -> TravelBox {
	TravelBox {
		leg: crate::travel::Leg { from: 1, to: 2 },
		between: ("Start of day".into(), "Standup".into()),
		label: "Walk".into(),
		anchor_min: 9 * 60,
		below: false,
		minutes,
		column: 0,
		columns: 1,
		column_span: 1,
		joined: layout::Joined::default(),
	}
}

#[test]
fn a_travel_box_sits_just_before_its_event_as_tall_as_the_trip() {
	let mut canvas = canvas_with_one_block();
	canvas.travel = vec![trip_before_standup(25)];

	// The grid is a pixel a minute, so 25 minutes ends where 9:00 starts.
	let rect = canvas.travel_rect(&canvas.travel[0], 600.0);
	assert_eq!((rect.y, rect.height), (9.0 * 60.0 - 25.0, 25.0));
	let event = canvas.block_rect(&canvas.blocks[0], 600.0);
	assert_eq!((rect.x, rect.width), (event.x, event.width));

	// A short trip is still tall enough for its rounded corners to show, and
	// one with no time yet is just tall enough for its words.
	let short = trip_before_standup(2);
	assert_eq!(canvas.travel_rect(&short, 600.0).height, TRAVEL_MIN_HEIGHT);
	let ten = trip_before_standup(10);
	assert_eq!(canvas.travel_rect(&ten, 600.0).height, 10.0);
	let unknown = trip_before_standup(0);
	assert_eq!(
		canvas.travel_rect(&unknown, 600.0).height,
		TRAVEL_LABEL_HEIGHT
	);

	// The trip home hangs off the end of the last event instead.
	let home = TravelBox {
		anchor_min: 9 * 60 + 30,
		below: true,
		..trip_before_standup(20)
	};
	let rect = canvas.travel_rect(&home, 600.0);
	assert_eq!((rect.y, rect.height), (9.0 * 60.0 + 30.0, 20.0));
}

#[test]
fn clicking_a_travel_box_opens_the_trip_and_not_the_event() {
	let mut canvas = canvas_with_one_block();
	canvas.travel = vec![trip_before_standup(25)];

	let messages = click_at(canvas, Point::new(200.0, 9.0 * 60.0 - 10.0));
	assert!(
		messages.iter().any(|m| matches!(
			m,
			Message::Travel(crate::travel::Action::OpenLeg(leg, Some((from, to))))
				if *leg == (crate::travel::Leg { from: 1, to: 2 })
					&& from == "Start of day"
					&& to == "Standup"
		)),
		"got {messages:?}"
	);
	assert!(
		!messages
			.iter()
			.any(|m| matches!(m, Message::Event(EventMessage::EventOpened(_))))
	);

	// The event itself still opens where the box is not.
	let mut canvas = canvas_with_one_block();
	canvas.travel = vec![trip_before_standup(25)];
	let messages = click_at(canvas, Point::new(200.0, 9.0 * 60.0 + 15.0));
	assert!(
		messages
			.iter()
			.any(|m| matches!(m, Message::Event(EventMessage::EventOpened(id)) if id == "standup"))
	);
}

#[test]
fn travel_hover_tracks_the_topmost_trip_and_clears_when_the_pointer_leaves() {
	let mut canvas = canvas_with_one_block();
	canvas.travel = vec![trip_before_standup(25), trip_before_standup(25)];
	let mut state = DrawState::default();
	let bounds = Rectangle::with_size(Size::new(600.0, 1440.0));
	let trip = mouse::Cursor::Available(Point::new(200.0, 9.0 * 60.0 - 10.0));
	assert!(canvas.track_hover(&mut state, bounds, trip).is_some());
	assert_eq!(state.hovered.get(), Some(HoverTarget::Travel(1)));
	assert!(canvas.track_hover(&mut state, bounds, trip).is_none());

	let event = mouse::Cursor::Available(Point::new(200.0, 9.0 * 60.0 + 15.0));
	assert!(canvas.track_hover(&mut state, bounds, event).is_some());
	assert_eq!(
		state.hovered.get(),
		Some(HoverTarget::Event(0, HoverPart::Body))
	);
	assert!(canvas.track_hover(&mut state, bounds, trip).is_some());
	assert!(
		canvas
			.track_hover(&mut state, bounds, mouse::Cursor::Unavailable)
			.is_some()
	);
	assert_eq!(state.hovered.get(), None);
}

#[test]
fn the_trips_of_a_day_become_boxes_on_the_events_they_lead_to() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let travel = &mut state.config.travel;
	let home = travel.add_place("Home", "1 Elm St", "g-home", 0.0, 0.0);
	let office = travel.add_place("Office", "2 Oak St", "g-office", 0.0, 1.0);
	travel.home = Some(home);
	travel.api_key = "key".into();
	for event in &mut state.calendar.events {
		if matches!(event.id.as_str(), "standup" | "review") {
			event.details.location = "Office".into();
		}
	}
	let route = crate::travel::Route {
		seconds: 1500,
		meters: 2100,
	};
	state.travel.routes.insert(
		crate::travel::RouteKey {
			from: home,
			to: office,
			mode: crate::config::TravelMode::Walk,
		},
		crate::travel::RouteState::Ready(route),
	);

	let at = |id: &str, start, end| Block {
		id: id.into(),
		title: id.into(),
		when: String::new(),
		start_min: start,
		end_min: end,
		column: 0,
		columns: 1,
		column_span: 1,
		color: Color::WHITE,
		editable: true,
		pending: false,
		invitation: false,
		tasks: Vec::new(),
		time_block: false,
		block_minutes: None,
		habit: None,
		completion: None,
		sleep_timer: None,
		note: None,
		location: None,
		joined: layout::Joined::default(),
	};
	let blocks = [at("standup", 540, 570), at("review", 840, 900)];

	let found = travel_boxes(&state, &blocks, state.calendar.day);

	// Home to the standup only: the review is at the same place as the
	// standup, so there is nothing to travel for.
	assert_eq!(found.len(), 1, "{found:?}");
	assert_eq!(
		(found[0].anchor_min, found[0].below, found[0].minutes),
		(540, false, 25)
	);
	assert_eq!(found[0].label, "25 min walk");
	assert_eq!(
		found[0].between,
		("Start of day".to_owned(), "Standup".to_owned())
	);

	// The cache key moves when a trip does, so the grid redraws.
	assert_ne!(travel_key(&found), travel_key(&[]));
}

/// A task or habit planned in a time block has no block of its own on the
/// grid, so the trip to it is drawn on its time block, ending where the task
/// starts in it.
#[test]
fn a_trip_to_a_task_in_a_time_block_ends_where_the_task_starts_in_the_block() {
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	state.config.calendar.app_calendar = Some("app".into());
	let travel = &mut state.config.travel;
	let home = travel.add_place("Home", "1 Elm St", "g-home", 0.0, 0.0);
	let gym = travel.add_place("Gym", "2 Oak St", "g-gym", 0.0, 1.0);
	travel.home = Some(home);

	let day = state.calendar.day;
	let template = state.calendar.event("lunch").unwrap().clone();
	let item = |id: &str, minute: u32, minutes: i64| {
		let start = calendar::at_clock(day, 17, minute);
		calendar::Event {
			id: id.into(),
			calendar_id: "app".into(),
			title: id.into(),
			start,
			end: start + chrono::Duration::minutes(minutes),
			details: Default::default(),
			..template.clone()
		}
	};
	// Posting a letter first, with no place, then a run from the gym.
	for (id, minute, place) in [("post", 0, None), ("run", 30, Some(gym))] {
		let mut task = item(id, minute, 30);
		task.details.task_data = Some(crate::task_db::TaskData {
			id: minute.into(),
			metadata: crate::timeblocking::Metadata {
				block: Some("app/errands".into()),
				minutes: 30,
				order: minute.into(),
				location: place,
				habit_id: place.map(|_| "run".to_owned()),
				..Default::default()
			},
		});
		state.calendar.events.push(task);
	}
	state.calendar.events.push(item("errands", 0, 60));

	let errands = Block {
		id: "errands".into(),
		title: "errands".into(),
		when: String::new(),
		start_min: 17 * 60,
		end_min: 18 * 60,
		column: 1,
		columns: 2,
		column_span: 1,
		color: Color::WHITE,
		editable: true,
		pending: false,
		invitation: false,
		tasks: vec![
			("post".into(), "post".into(), 30),
			("run".into(), "run".into(), 30),
		],
		time_block: true,
		block_minutes: None,
		habit: None,
		completion: None,
		sleep_timer: None,
		note: None,
		location: None,
		joined: layout::Joined::default(),
	};

	let found = travel_boxes(&state, &[errands], day);

	assert_eq!(found.len(), 1, "{found:?}");
	assert_eq!(
		found[0].leg,
		crate::travel::Leg {
			from: home,
			to: gym
		}
	);
	assert_eq!(
		(
			found[0].anchor_min,
			found[0].column,
			found[0].columns,
			found[0].below
		),
		(17 * 60 + 30, 1, 2, false)
	);
	assert_eq!(found[0].between.1, "run");
}

#[test]
fn a_click_in_alarm_mode_sets_the_alarm_at_the_minute_under_the_pointer() {
	let tomorrow = today().succ_opt().unwrap();
	let canvas = alarm_canvas(tomorrow, true);
	let expected = canvas.time_at(10 * 60 + 7);

	let messages = click_at(canvas, Point::new(200.0, 10.0 * 60.0 + 7.0));

	assert!(
		messages.iter().any(|m| matches!(
			m,
			Message::Alarms(alarms::Action::Place(at)) if *at == expected
		)),
		"got {messages:?}"
	);
}

#[test]
fn a_click_in_alarm_mode_never_reaches_the_events_underneath() {
	let tomorrow = today().succ_opt().unwrap();

	// The standup sits at 9:00-9:30, and this lands in the middle of it.
	let messages = click_at(
		alarm_canvas(tomorrow, true),
		Point::new(200.0, 9.0 * 60.0 + 15.0),
	);

	assert!(messages.iter().any(|m| matches!(m, Message::Alarms(_))));
	assert!(
		!messages.iter().any(|m| matches!(
			m,
			Message::Event(EventMessage::EventOpened(_))
				| Message::EventDraft(EventDraftMessage::EventDraftStarted { .. })
		)),
		"got {messages:?}"
	);
}

#[test]
fn a_click_in_alarm_mode_on_a_past_day_sets_nothing() {
	let yesterday = today().pred_opt().unwrap();

	let messages = click_at(alarm_canvas(yesterday, true), Point::new(200.0, 600.0));

	assert!(
		!messages.iter().any(|m| matches!(m, Message::Alarms(_))),
		"got {messages:?}"
	);
}

#[test]
fn the_pointer_says_whether_an_alarm_can_go_where_it_is() {
	let bounds = Rectangle::new(Point::ORIGIN, Size::new(600.0, 1440.0));
	let cursor = mouse::Cursor::Available(Point::new(200.0, 600.0));
	let interaction = |day| {
		canvas::Program::mouse_interaction(
			&alarm_canvas(day, true),
			&DrawState::default(),
			bounds,
			cursor,
		)
	};

	assert_eq!(
		interaction(today().succ_opt().unwrap()),
		mouse::Interaction::Crosshair
	);
	assert_eq!(
		interaction(today().pred_opt().unwrap()),
		mouse::Interaction::NotAllowed
	);
}

#[test]
fn an_alarm_needle_opens_when_its_dot_or_label_is_clicked() {
	let tomorrow = today().succ_opt().unwrap();
	let mut canvas = alarm_canvas(tomorrow, false);
	canvas.alarms = vec![AlarmMark {
		id: 7,
		minutes: 12 * 60,
		label: "12:00".into(),
	}];
	let pill = canvas.alarm_pill(&canvas.alarms[0], 600.0);

	for point in [Point::new(canvas.gutter, 12.0 * 60.0), pill.center()] {
		let messages = click_at(canvas_clone(&canvas), point);

		assert!(
			messages
				.iter()
				.any(|m| matches!(m, Message::Alarms(alarms::Action::Open(7)))),
			"{point:?} gave {messages:?}"
		);
	}
}

#[test]
fn an_alarm_needle_crossing_an_event_leaves_the_event_clickable() {
	let tomorrow = today().succ_opt().unwrap();
	let mut canvas = alarm_canvas(tomorrow, false);
	// Through the middle of the 9:00-9:30 standup.
	canvas.alarms = vec![AlarmMark {
		id: 7,
		minutes: 9 * 60 + 15,
		label: "09:15".into(),
	}];

	let messages = click_at(canvas, Point::new(120.0, 9.0 * 60.0 + 15.0));

	assert!(
		messages
			.iter()
			.any(|m| matches!(m, Message::Event(EventMessage::EventOpened(id)) if id == "standup")),
		"got {messages:?}"
	);
	assert!(!messages.iter().any(|m| matches!(m, Message::Alarms(_))));
}

#[test]
fn the_needle_line_opens_an_alarm_over_empty_time() {
	let tomorrow = today().succ_opt().unwrap();
	let mut canvas = alarm_canvas(tomorrow, false);
	canvas.alarms = vec![AlarmMark {
		id: 3,
		minutes: 15 * 60,
		label: "15:00".into(),
	}];

	let near = Point::new(150.0, 15.0 * 60.0 + 3.0);
	let far = Point::new(150.0, 15.0 * 60.0 + 20.0);

	assert_eq!(canvas.alarm_at(near, 600.0), Some(3));
	assert_eq!(canvas.alarm_at(far, 600.0), None);
}

fn canvas_clone(canvas: &DayCanvas) -> DayCanvas {
	DayCanvas {
		time_format: canvas.time_format,
		blocks: canvas.blocks.clone(),
		alarms: canvas.alarms.clone(),
		..alarm_canvas(canvas.day, canvas.alarm_mode)
	}
}

#[test]
fn the_cache_key_holds_until_a_traced_detail_changes() {
	let block = |title: &str, when: &str, alpha: f32| Block {
		id: title.to_owned(),
		title: title.to_owned(),
		when: when.to_owned(),
		start_min: 9 * 60,
		end_min: 9 * 60 + 30,
		column: 0,
		columns: 1,
		column_span: 1,
		color: Color {
			a: alpha,
			..Color::WHITE
		},
		editable: true,
		pending: false,
		invitation: false,
		tasks: Vec::new(),
		time_block: false,
		block_minutes: None,
		habit: None,
		completion: None,
		sleep_timer: None,
		note: None,
		location: None,
		joined: layout::Joined::default(),
	};

	let key = cache_key(
		&[block("Standup", "09:00 – 09:30", 1.0)],
		48.0,
		GUTTER,
		false,
		0,
		None,
	);

	// A key that drifts between frames would retrace the whole day while
	// scrolling, and one that ignores a label would draw it stale.
	assert_eq!(
		key,
		cache_key(
			&[block("Standup", "09:00 – 09:30", 1.0)],
			48.0,
			GUTTER,
			false,
			0,
			None,
		)
	);

	for changed in [
		block("Lunch", "09:00 – 09:30", 1.0),
		block("Standup", "09:00 – 10:00", 1.0),
		block("Standup", "09:00 – 09:30", 0.5),
		Block {
			note: Some("note".into()),
			..block("Standup", "09:00 – 09:30", 1.0)
		},
		Block {
			location: Some("https://example.com".into()),
			..block("Standup", "09:00 – 09:30", 1.0)
		},
	] {
		assert_ne!(
			key,
			cache_key(std::slice::from_ref(&changed), 48.0, GUTTER, false, 0, None),
			"a changed block has to be retraced"
		);
	}

	// Moving the day's boundary relabels every hour, so the grid has to be
	// retraced even though the events did not move.
	assert_ne!(
		key,
		cache_key(
			&[block("Standup", "09:00 – 09:30", 1.0)],
			48.0,
			GUTTER,
			false,
			3,
			None,
		),
		"a new day boundary has to relabel the grid"
	);

	// An unconfirmed write lightens the chip, and a drag leaves the dragged
	// block out of the cached grid. Both have to retrace.
	let pending = Block {
		pending: true,
		..block("Standup", "09:00 – 09:30", 1.0)
	};
	assert_ne!(
		key,
		cache_key(std::slice::from_ref(&pending), 48.0, GUTTER, false, 0, None),
		"a pending write has to retrace the lighter chip"
	);
	assert_ne!(
		key,
		cache_key(
			&[block("Standup", "09:00 – 09:30", 1.0)],
			48.0,
			GUTTER,
			false,
			0,
			Some(0),
		),
		"a drag has to leave the dragged block out of the cached grid"
	);
}

#[test]
fn a_wrapped_title_measures_taller_than_a_single_line() {
	// The time label is placed below the title using this measurement, so a
	// title that wraps to two lines has to report more than one line's
	// height or the time would be drawn through the second line.
	let one_line = wrap_title("Standup", 12.0, 200.0);
	let two_lines = wrap_title("Programming Team Meeting", 12.0, 90.0);

	assert_eq!(one_line.len(), 1);
	assert!(
		two_lines.len() > one_line.len(),
		"a wrapped title should take more lines than a single one"
	);
}

#[test]
fn a_click_in_the_top_half_opens_the_details_below_it() {
	record_pointer(40.0, 400.0);
	assert!(click_was_in_the_top_half());
}

#[test]
fn a_click_in_the_bottom_half_opens_the_details_above_it() {
	record_pointer(360.0, 400.0);
	assert!(!click_was_in_the_top_half());
}

#[test]
fn without_a_pointer_sample_the_details_stay_clear_of_the_header() {
	record_pointer(0.0, 0.0);
	assert!(click_was_in_the_top_half());
}

#[test]
fn the_pointer_hits_the_event_under_it() {
	let canvas = canvas_with_one_block();

	let rect = canvas.block_rect(&canvas.blocks[0], 240.0);
	assert_eq!(
		canvas.hit(Some(Point::new(rect.x + 4.0, rect.y + 4.0)), 240.0),
		Some(0)
	);
	assert_eq!(canvas.hit(Some(Point::new(8.0, rect.y + 4.0)), 240.0), None);
}

#[test]
fn the_edges_resize_and_the_middle_moves() {
	let canvas = canvas_with_one_block();
	let rect = canvas.block_rect(&canvas.blocks[0], 240.0);
	let at = |y: f32| canvas.grab(Point::new(rect.x + 4.0, y), 240.0);

	assert_eq!(at(rect.y + 1.0), Some((0, DragMode::ResizeStart)));
	assert_eq!(
		at(rect.y + rect.height - 1.0),
		Some((0, DragMode::ResizeEnd))
	);
	assert_eq!(at(rect.y + rect.height / 2.0), Some((0, DragMode::Move)));
	assert_eq!(canvas.grab(Point::new(8.0, rect.y + 1.0), 240.0), None);
}

#[test]
fn a_short_block_still_has_a_middle_to_grab() {
	let mut canvas = canvas_with_one_block();
	// A 15-minute block at the shortest hour row is 16px tall, so a fixed
	// 8px edge zone would leave no middle at all.
	canvas.hour_height = 24.0;
	canvas.blocks[0].end_min = canvas.blocks[0].start_min + 15;
	let rect = canvas.block_rect(&canvas.blocks[0], 240.0);
	assert_eq!(rect.height, 16.0);

	assert_eq!(
		canvas.grab(Point::new(rect.x + 4.0, rect.y + rect.height / 2.0), 240.0),
		Some((0, DragMode::Move))
	);
}

#[test]
fn dragging_updates_corners_on_the_preview_and_both_neighbours() {
	let mut canvas = canvas_with_one_block();
	for (id, start, end) in [("before", 480, 540), ("after", 600, 630)] {
		canvas.blocks.push(Block {
			id: id.into(),
			start_min: start,
			end_min: end,
			..canvas.blocks[0].clone()
		});
	}
	let drag = Drag {
		id: "standup".into(),
		mode: DragMode::Move,
		origin_y: 0.0,
		start_min: 540,
		end_min: 570,
		preview_start: 540,
		preview_end: 570,
		into: None,
	};
	let initial = canvas.preview_corners(&drag);
	assert_eq!(
		initial[0].radii(EVENT_RADIUS),
		[0.0, 0.0, EVENT_RADIUS, EVENT_RADIUS]
	);
	assert!(initial[1].bottom_left && initial[1].bottom_right);
	let moved = canvas.preview(&drag, 30.0);
	let corners = canvas.preview_corners(&moved);
	assert_eq!(
		corners[0].radii(EVENT_RADIUS),
		[EVENT_RADIUS, EVENT_RADIUS, 0.0, 0.0]
	);
	assert_eq!(corners[1], layout::Joined::default());
	assert!(corners[2].top_left && corners[2].top_right);
	assert_ne!(corners_key(&initial), corners_key(&corners));
	// Continuing through empty time keeps the cache until another join changes.
	let separated = canvas.preview_corners(&canvas.preview(&drag, 105.0));
	assert!(
		separated
			.iter()
			.all(|joined| *joined == layout::Joined::default())
	);
	assert_eq!(
		corners_key(&separated),
		corners_key(&canvas.preview_corners(&canvas.preview(&drag, 120.0)))
	);
	// Cancelling restores the original joins without changing stored times.
	assert_eq!(canvas.preview_corners(&drag), initial);
	assert_eq!(
		(canvas.blocks[0].start_min, canvas.blocks[0].end_min),
		(540, 570)
	);
}

#[test]
fn resizing_updates_partial_corners_and_travel_joins_before_release() {
	let mut canvas = canvas_with_one_block();
	canvas.blocks.push(Block {
		id: "after".into(),
		start_min: 600,
		end_min: 660,
		columns: 2,
		..canvas.blocks[0].clone()
	});
	canvas.travel = vec![trip_before_standup(25)];
	let drag = Drag {
		id: "standup".into(),
		mode: DragMode::ResizeEnd,
		origin_y: 0.0,
		start_min: 540,
		end_min: 570,
		preview_start: 540,
		preview_end: 570,
		into: None,
	};
	let corners = canvas.preview_corners(&canvas.preview(&drag, 30.0));
	assert_eq!(
		corners[0],
		layout::Joined {
			top_left: true,
			top_right: true,
			bottom_left: true,
			bottom_right: false,
		}
	);
	assert!(corners[1].top_left && corners[1].top_right);
	assert!(corners[2].bottom_left && corners[2].bottom_right);
	let drag = Drag {
		mode: DragMode::ResizeStart,
		..drag
	};
	let corners = canvas.preview_corners(&canvas.preview(&drag, 15.0));
	assert_eq!(corners[0], layout::Joined::default());
	assert_eq!(corners[2], layout::Joined::default());
}

#[test]
fn moving_keeps_the_length_and_snaps_to_the_quarter_hour() {
	let canvas = canvas_with_one_block();
	let drag = Drag {
		id: "standup".into(),
		mode: DragMode::Move,
		origin_y: 0.0,
		start_min: 9 * 60,
		end_min: 9 * 60 + 30,
		preview_start: 9 * 60,
		preview_end: 9 * 60 + 30,
		into: None,
	};

	// One hour down the grid is 60px at 60px/hour, so the event lands an
	// hour later with the same 30-minute length.
	let moved = canvas.preview(&drag, 60.0);
	assert_eq!(moved.preview_start, 10 * 60);
	assert_eq!(moved.preview_end, 10 * 60 + 30);

	// A press that does not move leaves the times alone.
	assert_eq!(canvas.preview(&drag, 0.0).preview_start, 9 * 60);

	// A few pixels of travel is not a whole snap step.
	assert_eq!(canvas.preview(&drag, 5.0).preview_start, 9 * 60);
}

#[test]
fn resizing_the_top_keeps_the_end_and_the_bottom_keeps_the_start() {
	let canvas = canvas_with_one_block();
	let drag = |mode| Drag {
		id: "standup".into(),
		mode,
		origin_y: 0.0,
		start_min: 9 * 60,
		end_min: 9 * 60 + 30,
		preview_start: 9 * 60,
		preview_end: 9 * 60 + 30,
		into: None,
	};

	// Pulling the top up by 30 minutes moves the start and leaves the end.
	let top = canvas.preview(&drag(DragMode::ResizeStart), -30.0);
	assert_eq!(top.preview_start, 8 * 60 + 30);
	assert_eq!(top.preview_end, 9 * 60 + 30);

	// Pulling the bottom down by 30 minutes moves the end and leaves the
	// start.
	let bottom = canvas.preview(&drag(DragMode::ResizeEnd), 30.0);
	assert_eq!(bottom.preview_start, 9 * 60);
	assert_eq!(bottom.preview_end, 10 * 60);
}

#[test]
fn a_cancelled_drag_is_dropped_before_its_release() {
	let state = DrawState::default();
	state.set_drag(Some(Drag {
		id: "standup".into(),
		mode: DragMode::Move,
		origin_y: 0.0,
		start_min: 9 * 60,
		end_min: 9 * 60 + 30,
		preview_start: 9 * 60 + 30,
		preview_end: 10 * 60,
		into: None,
	}));

	// The next token drops the preview, and only reports a drag the first
	// time; later events cannot still move the block.
	assert!(state.cancel_drag(1));
	assert!(state.drag().is_none());
	assert!(!state.cancel_drag(1));
}

#[test]
fn dragging_across_a_day_boundary_preserves_the_full_task_or_block_interval() {
	for hour in [0, 3] {
		for task in [false, true] {
			for next_day in [false, true] {
				let mut state = State::blank();
				let mut snapshot = calendar::sample_snapshot();
				let day = snapshot.day;
				let next = day.succ_opt().unwrap();
				let boundary = calendar::at_clock(next, hour, 0);
				let mut event = snapshot.events.remove(0);
				event.start = boundary - chrono::Duration::hours(1);
				event.end = boundary + chrono::Duration::hours(1);
				event.all_day = false;
				if task {
					event.details.task_data = Some(crate::task_db::TaskData {
						id: 101,
						metadata: Default::default(),
					});
				}
				state.config.calendar.app_calendar = Some(event.calendar_id.clone());
				state.config.calendar.day_end_hour = hour;
				snapshot.day = if next_day { next } else { day };
				snapshot.events = vec![event.clone()];
				state.calendar = calendar::Store::with_snapshot(snapshot);
				state.calendar.hour_height = 60.0;
				let metrics = Metrics::of(Size::new(600.0, 1440.0));
				let mut ui = iced_test::Simulator::with_size(
					Default::default(),
					Size::new(600.0, 1440.0),
					day_canvas(&state, &metrics, event.start, state.calendar.day, false),
				);
				let y = if next_day { 30.0 } else { 1410.0 };
				let delta = if next_day { 30 } else { -30 };
				ui.point_at(Point::new(90.0, y));
				ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
					mouse::Button::Left,
				))]);
				ui.point_at(Point::new(90.0, y + delta as f32));
				ui.simulate([
					iced::Event::Mouse(mouse::Event::CursorMoved {
						position: Point::new(90.0, y + delta as f32),
					}),
					iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
				]);
				let messages: Vec<_> = ui.into_messages().collect();
				assert!(
					messages.iter().any(|m| matches!(
						m,
						Message::Calendar(CalendarMessage::CalendarDragStarted)
					)),
					"a moving drag is announced to the app: {messages:?}"
				);
				assert!(
					messages.iter().any(|m| matches!(m,
						Message::Event(EventMessage::EventTimeChanged { start, end, .. })
						if *start == event.start + chrono::Duration::minutes(delta)
						&& *end == event.end + chrono::Duration::minutes(delta)
					)),
					"hour {hour}, task {task}, next day {next_day}: {messages:?}"
				);
			}
		}
	}
}

#[test]
fn only_real_event_edges_resize_at_a_day_boundary() {
	for (start, end, top, bottom) in [
		(-60, 60, DragMode::Move, DragMode::ResizeEnd),
		(1380, 1500, DragMode::ResizeStart, DragMode::Move),
		(-60, 1500, DragMode::Move, DragMode::Move),
	] {
		let mut canvas = canvas_with_one_block();
		canvas.blocks[0].start_min = start;
		canvas.blocks[0].end_min = end;
		let rect = canvas.block_rect(&canvas.blocks[0], 600.0);
		assert!(rect.y >= 0.0 && rect.y + rect.height <= 1440.0);
		assert_eq!(
			canvas.grab(Point::new(rect.x + 4.0, rect.y + 1.0), 600.0),
			Some((0, top))
		);
		assert_eq!(
			canvas.grab(Point::new(rect.x + 4.0, rect.y + rect.height - 1.0), 600.0),
			Some((0, bottom))
		);
		let drag = Drag {
			id: "standup".into(),
			mode: DragMode::Move,
			origin_y: 0.0,
			start_min: start,
			end_min: end,
			preview_start: start,
			preview_end: end,
			into: None,
		};
		let preview = canvas.preview(&drag, 0.0);
		assert_eq!((preview.preview_start, preview.preview_end), (start, end));
		for mode in [DragMode::ResizeStart, DragMode::ResizeEnd] {
			let resized = canvas.preview(
				&Drag {
					mode,
					..drag.clone()
				},
				30.0,
			);
			match mode {
				DragMode::ResizeStart => assert_eq!(resized.preview_end, end),
				DragMode::ResizeEnd => assert_eq!(resized.preview_start, start),
				_ => unreachable!(),
			}
		}
	}
}

#[test]
fn a_resize_cannot_invert_the_event() {
	let canvas = canvas_with_one_block();
	let drag = Drag {
		id: "standup".into(),
		mode: DragMode::ResizeStart,
		origin_y: 0.0,
		start_min: 9 * 60,
		end_min: 9 * 60 + 30,
		preview_start: 9 * 60,
		preview_end: 9 * 60 + 30,
		into: None,
	};

	// Dragging the top far past the bottom stops a snap step short of it.
	let squashed = canvas.preview(&drag, 600.0);
	assert_eq!(squashed.preview_end, 9 * 60 + 30);
	assert_eq!(squashed.preview_start, 9 * 60 + 30 - MIN_DURATION);
}

#[test]
fn a_previewed_minute_becomes_a_real_time() {
	let canvas = canvas_with_one_block();

	// Midnight boundary: minute 540 is 9:00 on the day in view.
	let nine = canvas.time_at(9 * 60);
	assert_eq!(nine.date_naive(), canvas.day);
	assert_eq!(nine.hour(), 9);
	assert_eq!(nine.minute(), 0);

	// A 3am boundary shifts the window, so minute 0 is 3am.
	let mut late = canvas_with_one_block();
	late.day_start_hour = 3;
	let three = late.time_at(0);
	assert_eq!(three.hour(), 3);
	assert_eq!(late.range_label(0, 60), "03:00 – 04:00");

	// A shared period is only shown once, as in "8 – 10p".
	late.time_format = TimeFormat::Compact;
	assert_eq!(late.range_label(17 * 60, 19 * 60), "8 – 10p");
	assert_eq!(late.range_label(8 * 60, 10 * 60), "11a – 1p");
}

#[test]
fn a_click_on_empty_space_gets_a_default_length() {
	let canvas = canvas_with_one_block();
	// 9:00 is 540px down at 60px/hour; the press and release are the same
	// pixel, so this is a click rather than a drag.
	let create = CreateDrag {
		anchor_min: canvas.snap_minute(540.0),
		head_min: canvas.snap_minute(540.0),
	};

	assert_eq!(canvas.create_range(&create), (9 * 60, 10 * 60));
}

#[test]
fn a_drag_on_empty_space_spans_what_was_drawn() {
	let canvas = canvas_with_one_block();
	let create = CreateDrag {
		anchor_min: canvas.snap_minute(540.0),
		head_min: canvas.snap_minute(660.0),
	};

	assert_eq!(canvas.create_range(&create), (9 * 60, 11 * 60));
}

#[test]
fn a_drag_upwards_still_spans_forwards() {
	let canvas = canvas_with_one_block();
	let create = CreateDrag {
		anchor_min: canvas.snap_minute(660.0),
		head_min: canvas.snap_minute(540.0),
	};

	assert_eq!(canvas.create_range(&create), (9 * 60, 11 * 60));
}

#[test]
fn a_new_event_never_runs_off_the_end_of_the_day() {
	let canvas = canvas_with_one_block();
	// A click at the very foot of the day still fits a full default span.
	let create = CreateDrag {
		anchor_min: canvas.snap_minute(24.0 * 60.0),
		head_min: canvas.snap_minute(24.0 * 60.0),
	};
	let (start, end) = canvas.create_range(&create);

	assert!(end <= DAY_MINUTES);
	assert!(end - start >= MIN_DURATION);
}

#[test]
fn the_new_event_ends_snap_to_the_quarter_hour() {
	let canvas = canvas_with_one_block();
	// 9:07 lands on 9:00, 9:08 on 9:15.
	assert_eq!(canvas.snap_minute(9.0 * 60.0 + 7.0), 9 * 60);
	assert_eq!(canvas.snap_minute(9.0 * 60.0 + 8.0), 9 * 60 + 15);
}

#[test]
fn pending_grid_items_show_the_prohibited_cursor_and_ignore_clicks() {
	for time_block in [false, true] {
		let mut canvas = canvas_with_one_block();
		canvas.blocks[0].time_block = time_block;
		canvas.blocks[0].pending = true;
		let bounds = Rectangle::with_size(Size::new(600.0, 1440.0));
		let rect = canvas.block_rect(&canvas.blocks[0], bounds.width);
		// Cover the resize edges, label, and both time-block actions.
		for (x, y) in [(0.2, 0.01), (0.2, 0.5), (0.2, 0.99), (0.8, 0.1), (0.8, 0.9)] {
			let point = Point::new(rect.x + rect.width * x, rect.y + rect.height * y);
			assert_eq!(
				canvas::Program::mouse_interaction(
					&canvas,
					&DrawState::default(),
					bounds,
					mouse::Cursor::Available(point),
				),
				mouse::Interaction::NotAllowed,
			);
			assert!(click_at(canvas_clone(&canvas), point).is_empty());
		}
		canvas.blocks[0].pending = false;
		assert_ne!(
			canvas::Program::mouse_interaction(
				&canvas,
				&DrawState::default(),
				bounds,
				mouse::Cursor::Available(rect.center()),
			),
			mouse::Interaction::NotAllowed,
		);
	}
}

#[test]
fn a_pending_chip_is_lighter_than_a_final_one() {
	let color = Color::from_rgb8(0xDC, 0x21, 0x27);
	let lighter = lighten(color);

	assert!(lighter.r > color.r && lighter.g > color.g && lighter.b > color.b);
	assert_eq!(lighter.a, color.a);
	// White cannot get any lighter.
	assert_eq!(lighten(Color::WHITE), Color::WHITE);
}

#[test]
fn a_block_only_holds_as_many_lines_as_it_has_room_for() {
	// A one-hour block at the default zoom is 48 pixels tall, which holds
	// two lines of a 12 pixel title.
	let (top, room) = text_room(48.0, 12.0);
	assert_eq!(room, 2);
	assert!(top + room as f32 * line_height(12.0) <= 48.0);

	// The shortest block still holds a single line, and the gap above it
	// shrinks so that the line fits inside.
	let (top, room) = text_room(16.0, 12.0);
	assert_eq!(room, 1);
	assert!(top + room as f32 * line_height(12.0) <= 16.0);

	// A block with no room at all holds nothing.
	let (_, room) = text_room(4.0, 12.0);
	assert_eq!(room, 0);
}

#[test]
fn a_title_that_fits_stays_on_one_line() {
	let lines = wrap_title("Standup", 12.0, 200.0);

	assert_eq!(lines, vec!["Standup".to_owned()]);
}

#[test]
fn every_wrapped_line_stays_inside_the_block() {
	// A title with a line break of its own, a word too long for the block
	// and a word that only just fits.
	let title = "17-4 HW10/22 (Thu)2pm: L18\nReading.Inaka vs Tokai-->Changed\nfrom the L18 department store";
	let width = 120.0;

	for line in wrap_title(title, 12.0, width) {
		assert!(
			text_width_of(&line, 12.0) <= width,
			"{line:?} is wider than the block"
		);
	}
}

#[test]
fn a_word_too_long_for_the_block_is_broken_up() {
	let word = "Supercalifragilisticexpialidociousandthensomemoreletters";
	let width = 120.0;

	let lines = wrap_title(word, 12.0, width);

	assert!(lines.len() > 1, "the word should have been broken up");
	for line in &lines {
		assert!(text_width_of(line, 12.0) <= width, "{line:?} is too wide");
	}
}

#[test]
fn a_title_too_long_for_the_block_is_cut_short_with_an_ellipsis() {
	let title =
		"17-4 HW10/22 (Thu)2pm: L18 Reading.Inaka vs Tokai-->Changed from the L18 department store";

	let lines = fit_lines(title, 12.0, 120.0, 2);

	assert_eq!(lines.len(), 2);
	assert!(lines.last().expect("a last line").ends_with(ELLIPSIS));
	for line in &lines {
		assert!(text_width_of(line, 12.0) <= 120.0, "{line:?} is too wide");
	}
}

#[test]
fn a_title_with_no_room_is_not_drawn_at_all() {
	let lines = fit_lines("Standup", 12.0, 120.0, 0);

	assert!(lines.is_empty());
}

#[test]
fn a_title_that_fits_is_left_alone() {
	let title = "Standup";

	let lines = fit_lines(title, 12.0, 200.0, 3);

	assert_eq!(lines, vec!["Standup".to_owned()]);
}

#[test]
fn a_line_that_does_not_fit_is_cut_with_an_ellipsis() {
	let line = fit_line("01:00 – 02:00", 11.0, 40.0);

	assert!(line.ends_with(ELLIPSIS));
	assert!(text_width_of(&line, 11.0) <= 40.0);
}

#[test]
fn a_narrow_block_keeps_the_start_of_the_time() {
	// The whole range fits.
	assert_eq!(
		time_label("09:15 – 11:00", 11.0, 200.0),
		Some("09:15 – 11:00".to_owned())
	);

	// Too narrow for the range, but the start time still fits.
	assert_eq!(
		time_label("09:15 – 11:00", 11.0, 40.0),
		Some("09:15".to_owned())
	);

	// Too narrow for either, so there is no time at all.
	assert_eq!(time_label("09:15 – 11:00", 11.0, 12.0), None);
}

#[test]
fn month_and_two_week_rows_grow_with_the_zoom() {
	let month = month_cell_height(900.0, 5, 1.0);
	assert_eq!(month, 148.0);
	assert_eq!(month_cell_height(900.0, 5, 2.0), month * 2.0);
	// A short window still scrolls at the same floor before any zoom.
	assert_eq!(month_cell_height(300.0, 5, 1.0), 135.0);

	assert_eq!(two_week_height(800.0, 1.0), 800.0);
	assert_eq!(two_week_height(800.0, 1.5), 1200.0);
	assert_eq!(two_week_height(100.0, 1.0), 270.0);
}

fn zoom_messages(ui: iced_test::Simulator<'_, Message>) -> Vec<(f32, Option<f32>)> {
	ui.into_messages()
		.filter_map(|message| match message {
			Message::Calendar(CalendarMessage::CalendarZoomed { factor, anchor }) => {
				Some((factor, anchor))
			}
			_ => None,
		})
		.collect()
}

#[test]
fn ctrl_and_the_wheel_zoom_the_month_grid_and_the_wheel_alone_does_not() {
	use iced::keyboard::{Event as KeyEvent, Modifiers};
	let wheel = iced::Event::Mouse(mouse::Event::WheelScrolled {
		delta: mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
	});
	let metrics = Metrics::of(Size::new(1000.0, 800.0));

	let mut state = State::blank();
	state.view = crate::app::CalendarView::Month;
	state.grid_scroll = (100.0, 600.0);

	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		monthly_view(&state, &metrics),
	);
	ui.point_at(Point::new(500.0, 400.0));
	let _ = ui.simulate([wheel.clone()]);
	assert!(zoom_messages(ui).is_empty(), "a bare wheel only scrolls");

	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		monthly_view(&state, &metrics),
	);
	ui.point_at(Point::new(500.0, 400.0));
	let _ = ui.simulate([
		iced::Event::Keyboard(KeyEvent::ModifiersChanged(Modifiers::COMMAND)),
		wheel,
	]);
	let zooms = zoom_messages(ui);
	assert_eq!(zooms.len(), 1);
	assert!(zooms[0].0 > 1.0, "scrolling up zooms in");
	// The anchor is a row of the grid, so it counts the scroll above the view.
	assert!(zooms[0].1.is_some_and(|anchor| anchor > 100.0));
}

#[test]
fn the_other_tab_zoom_section_offers_only_what_can_still_happen() {
	let metrics = Metrics::of(Size::new(400.0, 1400.0));

	let clicked = |state: &State, label: &str| -> Vec<Message> {
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			other_overlay(state, &metrics),
		);
		ui.click(label).unwrap();
		ui.into_messages().collect()
	};
	let resets = |messages: &[Message]| {
		messages.iter().any(|message| {
			matches!(
				message,
				Message::Calendar(CalendarMessage::CalendarZoomReset)
			)
		})
	};
	let zoomed = |messages: &[Message]| {
		messages
			.iter()
			.filter_map(|message| match message {
				Message::Calendar(CalendarMessage::CalendarZoomed { factor, anchor }) => {
					Some((*factor, *anchor))
				}
				_ => None,
			})
			.collect::<Vec<_>>()
	};

	let mut state = State::blank();
	// The sheet is capped to the window, and the section must be on screen.
	state.main_size = metrics.size;
	let zoom_in = clicked(&state, "Zoom in");
	assert_eq!(zoomed(&zoom_in), [(calendar::ZOOM_STEP, None)]);
	let zoom_out = clicked(&state, "Zoom out");
	assert_eq!(zoomed(&zoom_out), [(1.0 / calendar::ZOOM_STEP, None)]);
	assert!(
		!resets(&clicked(&state, "Reset zoom")),
		"already at default"
	);

	state.calendar.hour_height = calendar::MAX_HOUR_HEIGHT;
	assert!(zoomed(&clicked(&state, "Zoom in")).is_empty());
	assert!(resets(&clicked(&state, "Reset zoom")));

	state.calendar.hour_height = calendar::MIN_HOUR_HEIGHT;
	assert!(zoomed(&clicked(&state, "Zoom out")).is_empty());
}

#[test]
fn ctrl_and_the_wheel_zoom_the_day_grid_around_the_pointer() {
	use iced::keyboard::{Event as KeyEvent, Modifiers};
	let metrics = Metrics::of(Size::new(800.0, 700.0));
	let state = State::blank();
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		day_grid(&state, &metrics, crate::clock::now()),
	);
	ui.point_at(Point::new(400.0, 300.0));
	let _ = ui.simulate([
		iced::Event::Keyboard(KeyEvent::ModifiersChanged(Modifiers::COMMAND)),
		iced::Event::Mouse(mouse::Event::WheelScrolled {
			delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
		}),
	]);
	let zooms = zoom_messages(ui);
	assert_eq!(zooms.len(), 1);
	assert!(zooms[0].0 < 1.0, "scrolling down zooms out");
	assert!(zooms[0].1.is_some());
}

#[test]
fn the_month_zoom_layer_lets_clicks_through_to_the_days() {
	let metrics = Metrics::of(Size::new(1000.0, 800.0));
	let mut state = State::blank();
	state.view = crate::app::CalendarView::Month;
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		monthly_view(&state, &metrics),
	);
	ui.click("15").unwrap();
	// A cell wraps what it publishes with the day it belongs to.
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::Calendar(CalendarMessage::WeekDayAction(_, inner))
			if matches!(*inner, Message::Calendar(CalendarMessage::CalendarDayOpened(_)))
	)));
}

#[test]
fn shift_and_the_wheel_do_not_zoom_the_day_grid() {
	use iced::keyboard::{Event as KeyEvent, Modifiers};
	let metrics = Metrics::of(Size::new(800.0, 700.0));
	let state = State::blank();
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		day_grid(&state, &metrics, crate::clock::now()),
	);
	ui.point_at(Point::new(400.0, 300.0));
	let _ = ui.simulate([
		iced::Event::Keyboard(KeyEvent::ModifiersChanged(Modifiers::SHIFT)),
		iced::Event::Mouse(mouse::Event::WheelScrolled {
			delta: mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
		}),
	]);
	assert!(zoom_messages(ui).is_empty());
}

fn search_state() -> State {
	let mut state = State::blank();
	state.screen = crate::app::Screen::Calendar;
	state.main_size = Size::new(800.0, 1200.0);
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	state
}

fn search_action(state: &mut State, action: calendar::search::Action) {
	let _ = crate::app::update(
		state,
		Message::Calendar(CalendarMessage::CalendarSearch(action)),
	);
}

fn toggle_search(state: &mut State) {
	let _ = crate::app::update(
		state,
		Message::Calendar(CalendarMessage::CalendarSearchToggled),
	);
}

#[test]
fn search_popup_shows_each_section_and_reports_the_query() {
	let mut state = search_state();
	toggle_search(&mut state);
	assert_eq!(state.popup, Some(Popup::CalendarSearch));
	let metrics = Metrics::of(state.main_size);
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		search_overlay(&state, &metrics),
	);
	ui.click(iced::widget::Id::new(SEARCH_INPUT)).unwrap();
	ui.typewrite("st");
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::Calendar(CalendarMessage::CalendarSearch(
			calendar::search::Action::Query(_)
		))
	)));
}

#[test]
fn search_narrows_each_view_while_a_filter_is_on() {
	const TITLE: &str = "All-day search target";
	let mut state = search_state();
	state.week_anchor = state.calendar.day;
	let mut target = state.calendar.event("standup").unwrap().clone();
	target.id = "search-target".into();
	target.title = TITLE.into();
	target.all_day = true;
	state.calendar.events.push(target);
	let metrics = Metrics::of(Size::new(1400.0, 1000.0));

	fn shown(element: Element<'_, Message>, metrics: &Metrics) -> bool {
		iced_test::Simulator::with_size(Default::default(), metrics.size, element)
			.find(TITLE)
			.is_ok()
	}
	type Render = for<'a> fn(&'a State, &Metrics) -> Element<'a, Message>;
	let views: [(&str, Render); 4] = [
		("day", view),
		("week", weekly_view),
		("two weeks", two_week_view),
		("month", monthly_view),
	];
	for (name, render) in views {
		assert!(
			shown(render(&state, &metrics), &metrics),
			"{name}, no search"
		);
	}

	search_action(
		&mut state,
		calendar::search::Action::Query("no event has this title".into()),
	);
	for (name, render) in views {
		assert!(
			!shown(render(&state, &metrics), &metrics),
			"{name}, no match"
		);
	}

	search_action(
		&mut state,
		calendar::search::Action::Query("SEARCH TARGET".into()),
	);
	for (name, render) in views {
		assert!(shown(render(&state, &metrics), &metrics), "{name}, a match");
	}
}

#[test]
fn search_popup_and_the_other_sheets_replace_each_other() {
	let mut state = search_state();
	state.popup = Some(Popup::CalendarMenu);
	state.calendar.month_open = true;
	state.overview_month_open = true;
	toggle_search(&mut state);
	assert_eq!(state.popup, Some(Popup::CalendarSearch));
	assert_ne!(state.popup, Some(Popup::CalendarMenu));
	assert!(!state.calendar.month_open);
	assert!(!state.overview_month_open);

	let _ = crate::app::update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMenuToggled),
	);
	assert_eq!(state.popup, Some(Popup::CalendarMenu));
	assert_ne!(state.popup, Some(Popup::CalendarSearch));
}

#[test]
fn the_view_sheet_switches_tabs_and_actions_offers_sync_above_set_alarm() {
	let mut state = search_state();
	let metrics = Metrics::of(state.main_size);
	let clicked = |element: Element<'_, Message>, label: &str| -> Vec<Message> {
		let mut ui = iced_test::Simulator::with_size(Default::default(), metrics.size, element);
		ui.click(label).unwrap();
		ui.into_messages().collect()
	};

	// View opens on the Calendars tab, and Filter switches to the search.
	assert!(matches!(
		clicked(header(&state, &metrics, false), "View").as_slice(),
		[Message::Calendar(CalendarMessage::CalendarMenuToggled)]
	));
	let _ = crate::app::update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarMenuToggled),
	);
	let messages = clicked(menu_overlay(&state, &metrics), "Filter");
	for message in messages {
		let _ = crate::app::update(&mut state, message);
	}
	assert_eq!(state.popup, Some(Popup::CalendarSearch));
	assert_ne!(state.popup, Some(Popup::CalendarMenu));
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		search_overlay(&state, &metrics),
	);
	assert!(ui.find("Calendars").is_ok());
	drop(ui);

	// Actions puts the View sheet away and holds Sync now above Set alarm.
	let _ = crate::app::update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarActionsToggled),
	);
	assert_eq!(state.popup, Some(Popup::CalendarActions));
	assert_ne!(state.popup, Some(Popup::CalendarSearch));
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		actions_overlay(&state, &metrics, true),
	);
	let sync = ui.find("Sync now").unwrap().bounds();
	let alarm = ui.find("Set alarm").unwrap().bounds();
	assert!(sync.y < alarm.y, "Sync now sits above Set alarm");
	assert!((sync.width - alarm.width).abs() < 0.5, "the two look alike");
	drop(ui);
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		menu_overlay(&state, &metrics),
	);
	assert!(
		ui.find("Sync now").is_err(),
		"sync has left the Calendars tab"
	);
}

#[test]
fn closing_the_search_popup_leaves_the_filter_on() {
	let mut state = search_state();
	toggle_search(&mut state);
	search_action(
		&mut state,
		calendar::search::Action::Query("standup".into()),
	);
	toggle_search(&mut state);
	assert_ne!(state.popup, Some(Popup::CalendarSearch));
	assert!(state.calendar.search.is_active());
}

#[test]
fn search_ignores_a_project_that_no_longer_exists() {
	let mut state = search_state();
	search_action(
		&mut state,
		calendar::search::Action::Projects(calendar::projects::Action::Add(u64::MAX)),
	);
	assert!(state.calendar.search.projects.ids.is_empty());
}

fn detail_state() -> (State, Metrics) {
	let mut state = search_state();
	state.week_anchor = state.calendar.day;
	let standup = state.calendar.event("standup").unwrap().clone();
	for (id, title, visibility) in [
		(
			"secret",
			"Secret all-day",
			calendar::event_options::Visibility::Private,
		),
		(
			"open",
			"Open all-day",
			calendar::event_options::Visibility::Public,
		),
	] {
		let mut event = standup.clone();
		event.id = id.into();
		event.title = title.into();
		event.all_day = true;
		event.details.options.visibility = visibility;
		state.calendar.events.push(event);
	}
	(state, Metrics::of(Size::new(1400.0, 1000.0)))
}

#[test]
fn hidden_details_keep_private_events_on_screen_in_each_view() {
	fn has(element: Element<'_, Message>, metrics: &Metrics, wanted: &str) -> bool {
		iced_test::Simulator::with_size(Default::default(), metrics.size, element)
			.find(wanted)
			.is_ok()
	}
	type Render = for<'a> fn(&'a State, &Metrics) -> Element<'a, Message>;
	let views: [(&str, Render); 4] = [
		("day", view),
		("week", weekly_view),
		("two weeks", two_week_view),
		("month", monthly_view),
	];
	let (mut state, metrics) = detail_state();
	for (name, render) in views {
		assert!(
			has(render(&state, &metrics), &metrics, "Secret all-day"),
			"{name}"
		);
		assert!(
			!has(render(&state, &metrics), &metrics, PRIVATE_TITLE),
			"{name}"
		);
	}

	search_action(
		&mut state,
		calendar::search::Action::DetailsByVisibility(true),
	);
	for (name, render) in views {
		assert!(
			!has(render(&state, &metrics), &metrics, "Secret all-day"),
			"{name}"
		);
		assert!(
			has(render(&state, &metrics), &metrics, PRIVATE_TITLE),
			"{name}"
		);
		assert!(
			has(render(&state, &metrics), &metrics, "Open all-day"),
			"{name}"
		);
	}
}

#[test]
fn hidden_details_cannot_be_opened_and_close_a_pane_showing_them() {
	let (mut state, _) = detail_state();
	let open = |state: &mut State, id: &str| {
		let _ = crate::app::update(
			state,
			Message::Event(EventMessage::EventOpened(id.to_owned())),
		);
	};
	open(&mut state, "secret");
	assert_eq!(state.calendar.open_event.as_deref(), Some("secret"));

	search_action(
		&mut state,
		calendar::search::Action::DetailsByVisibility(true),
	);
	assert_eq!(state.calendar.open_event, None, "the pane closes");
	assert!(state.calendar.edit_draft.is_none());

	open(&mut state, "secret");
	assert_eq!(state.calendar.open_event, None, "and stays closed");
	open(&mut state, "open");
	assert_eq!(state.calendar.open_event.as_deref(), Some("open"));
}

#[test]
fn a_hidden_task_chip_shows_neither_its_title_nor_a_way_to_complete_it() {
	let (mut state, metrics) = detail_state();
	let mut task = state.calendar.event("standup").unwrap().clone();
	task.id = "task:hidden".into();
	task.calendar_id = "tasks:list".into();
	task.title = "Hidden task".into();
	search_action(
		&mut state,
		calendar::search::Action::DetailsByVisibility(true),
	);
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		weekly_task_chip(&state, &task, &metrics),
	);
	assert!(ui.find("Hidden task").is_err());
	assert!(ui.find(PRIVATE_TITLE).is_ok());
	let _ = ui.click("○");
	assert!(
		!ui.into_messages()
			.any(|m| matches!(m, Message::Task(TaskMessage::TaskToggled(_))))
	);
}

/// What pressing the mouse at `position` produces.
fn messages_after_click(
	overlay: Element<'_, Message>,
	size: Size,
	position: iced::Point,
) -> Vec<Message> {
	let mut ui = iced_test::Simulator::with_size(Default::default(), size, overlay);
	ui.point_at(position);
	ui.simulate([
		iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
		iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
	]);
	ui.into_messages().collect()
}

#[test]
fn clicking_a_popups_background_keeps_it_open_but_clicking_outside_closes_it() {
	let mut state = search_state();
	toggle_search(&mut state);
	state.main_size = Size::new(900.0, 800.0);
	let metrics = Metrics::of(state.main_size);
	// In each card's own padding, clear of every control.
	let top = header_offset(&state, &metrics) + metrics.padding + 2.0;
	// All tabs share one card, hung at the left below the header.
	let search_inside = iced::Point::new(metrics.padding * 2.0 + 2.0, top);
	let menu_inside = search_inside;
	let outside = iced::Point::new(5.0, metrics.size.height - 5.0);
	let dismissed = |messages: &[Message]| {
		messages.iter().any(|message| {
			matches!(
				message,
				Message::Calendar(
					CalendarMessage::CalendarSearchToggled | CalendarMessage::CalendarMenuToggled
				)
			)
		})
	};
	for (overlay, inside) in [
		(search_overlay(&state, &metrics), search_inside),
		(menu_overlay(&state, &metrics), menu_inside),
	] {
		assert!(!dismissed(&messages_after_click(
			overlay,
			metrics.size,
			inside
		)));
	}
	for overlay in [
		search_overlay(&state, &metrics),
		menu_overlay(&state, &metrics),
	] {
		assert!(dismissed(&messages_after_click(
			overlay,
			metrics.size,
			outside
		)));
	}
}

#[test]
fn enabling_the_detail_filter_marks_the_search_modified() {
	let (mut state, _) = detail_state();
	search_action(
		&mut state,
		calendar::search::Action::DetailsByVisibility(true),
	);
	assert!(state.calendar.search.is_modified());
}

#[test]
fn the_event_pane_offers_a_calendar_dropdown_without_timeparagon() {
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	snapshot.calendars.push(calendar::Calendar {
		id: "app".into(),
		name: "TimeParagon".into(),
		color: calendar::colors::DEFAULT_EVENT,
		primary: false,
		selected_by_google: true,
	});
	state.calendar = calendar::Store::with_snapshot(snapshot);
	let _ = crate::app::update(
		&mut state,
		Message::Event(EventMessage::EventOpened("standup".into())),
	);
	let event = state.calendar.event("standup").unwrap().clone();
	let current = event.calendar_id.clone();
	let other = state
		.calendar
		.calendars
		.iter()
		.find(|calendar| calendar.id != current && calendar.id != "app")
		.unwrap()
		.clone();
	let name = state
		.calendar
		.calendars
		.iter()
		.find(|calendar| calendar.id == current)
		.unwrap()
		.name
		.clone();
	let metrics = Metrics::of(Size::new(1200.0, 900.0));

	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		Size::new(400.0, 1200.0),
		event_editor(&state, &event, &metrics),
	);
	// The title's chip also names the calendar, so aim for the dropdown
	// beneath its "Calendar" caption instead.
	assert!(ui.find(name.as_str()).is_ok());
	let caption = ui.find("Calendar").unwrap().bounds();
	ui.point_at(iced::Point::new(
		caption.x + caption.width / 2.0,
		caption.y + caption.height + 12.0,
	));
	let _ = ui.simulate(iced_test::simulator::click());
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::EventEdit(EventEditMessage::EventEditCalendarDropdownToggled)
	)));

	let _ = crate::app::update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditCalendarDropdownToggled),
	);
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		Size::new(400.0, 1200.0),
		event_editor(&state, &event, &metrics),
	);
	assert!(ui.find("TimeParagon").is_err());
	ui.click(other.name.as_str()).unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::EventEdit(EventEditMessage::EventEditCalendarSelected(id)) if id == other.id
	)));
}

#[test]
fn a_habit_events_record_button_has_margins_and_leaves_the_rest_clickable() {
	let day = NaiveDate::from_ymd_opt(2026, 3, 4).unwrap();
	// (x fraction, y fraction, whether it lands on the button)
	for (x, y, record) in [
		(0.95, 0.2, true),
		(0.95, 0.5, true),
		(0.95, 0.8, true),
		(0.95, 0.02, false),
		(0.95, 0.98, false),
		(0.997, 0.5, false),
		(0.2, 0.5, false),
	] {
		let mut canvas = canvas_with_one_block();
		canvas.blocks[0].habit = Some(("h".into(), day));
		canvas.blocks[0].completion = Some(Completion::Habit(false));
		let bounds = canvas.block_rect(&canvas.blocks[0], 600.0);
		let (label, button) = habit_actions(bounds);
		assert!(button.x > label.x + label.width);
		assert!(button.y > bounds.y);
		assert!(button.y + button.height < bounds.y + bounds.height);
		assert!(button.x + button.width < bounds.x + bounds.width);
		let element: Element<'_, Message> = canvas_widget(canvas).width(600).height(1440).into();
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(600.0, 1440.0),
			element,
		);
		ui.point_at(Point::new(
			bounds.x + bounds.width * x,
			bounds.y + bounds.height * y,
		));
		ui.simulate([
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
			iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
		]);
		let messages: Vec<_> = ui.into_messages().collect();
		let recorded = messages.iter().any(|m| {
			matches!(m, Message::Habits(crate::habits::Action::OpenDay(id, on))
                if id == "h" && *on == day)
		});
		assert_eq!(recorded, record, "at {x}, {y}");
		if !record {
			assert!(messages.iter().any(
				|m| matches!(m, Message::Event(EventMessage::EventOpened(id)) if id == "standup")
			));
		}
	}
}

/// What a click at `point` on `canvas` sends.
fn clicked(canvas: DayCanvas, point: Point) -> Vec<Message> {
	let element: Element<'_, Message> = canvas_widget(canvas).width(600).height(1440).into();
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(600.0, 1440.0),
		element,
	);
	ui.point_at(point);
	ui.simulate([
		iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
		iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
	]);
	ui.into_messages().collect()
}

#[test]
fn a_blocks_note_and_location_icons_open_the_note_and_the_map() {
	let mut canvas = canvas_with_one_block();
	// An hour and a half leaves room for the icons under the title and time.
	canvas.blocks[0].end_min = 10 * 60 + 30;
	canvas.blocks[0].note = Some("agenda".into());
	canvas.blocks[0].location = Some("https://maps.example/office".into());
	let bounds = canvas.block_rect(&canvas.blocks[0], 600.0);
	let label = label_layout(bounds, "Standup", "09:00 – 09:30", 12.0);
	let slots = mark_slots(bounds, label.bottom, false, marks(true, true));
	let [(Mark::Note, note), (Mark::Location, pin)] = slots[..] else {
		panic!("both icons should fit: {slots:?}");
	};

	let opened_note = |messages: &[Message]| {
		messages
			.iter()
			.any(|m| matches!(m, Message::Notes(crate::notes::Action::Open(id)) if id == "agenda"))
	};
	let opened_map = |messages: &[Message]| {
		messages.iter().any(|m| {
			matches!(m, Message::Travel(crate::travel::Action::OpenLocation(url))
				if url == "https://maps.example/office")
		})
	};
	let opened_event = |messages: &[Message]| {
		messages
			.iter()
			.any(|m| matches!(m, Message::Event(EventMessage::EventOpened(id)) if id == "standup"))
	};

	// Each icon, and the slack just outside its corner, opens what it marks
	// and not the event.
	for point in [note.center(), Point::new(note.x - 1.0, note.y - 1.0)] {
		let messages = clicked(canvas_clone(&canvas), point);
		assert!(opened_note(&messages), "{point:?}");
		assert!(
			!opened_map(&messages) && !opened_event(&messages),
			"{point:?}"
		);
	}
	for point in [
		pin.center(),
		Point::new(pin.x + pin.width + 1.0, pin.center().y),
	] {
		let messages = clicked(canvas_clone(&canvas), point);
		assert!(opened_map(&messages), "{point:?}");
		assert!(
			!opened_note(&messages) && !opened_event(&messages),
			"{point:?}"
		);
	}

	// The rest of the block still opens the event.
	let messages = clicked(
		canvas_clone(&canvas),
		Point::new(bounds.center_x(), bounds.y + 6.0),
	);
	assert!(opened_event(&messages));
	assert!(!opened_note(&messages) && !opened_map(&messages));

	// A block without them has nothing there to press.
	canvas.blocks[0].note = None;
	canvas.blocks[0].location = None;
	assert!(canvas.mark_at(note.center(), 600.0).is_none());
}

#[test]
fn an_event_without_a_habit_has_no_record_button() {
	let canvas = canvas_with_one_block();
	let bounds = canvas.block_rect(&canvas.blocks[0], 600.0);
	assert!(
		canvas
			.record_at(
				Point::new(bounds.x + bounds.width - 2.0, bounds.y + 2.0),
				600.0
			)
			.is_none()
	);
}

/// An event on the sample calendar the user was invited to, answered with
/// `response`.
fn invitation(state: &mut State, response: calendar::meeting::Response) -> Event {
	use calendar::meeting::{Attendance, Guest};
	state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
	let event = state
		.calendar
		.events
		.iter_mut()
		.find(|e| !e.is_task())
		.unwrap();
	event.details.organizer = "Boss".into();
	event.details.attendance = Attendance {
		guests: vec![Guest {
			email: "me@example.com".into(),
			name: String::new(),
			response,
			optional: false,
		}],
		own_email: Some("me@example.com".into()),
		..Default::default()
	};
	event.clone()
}

#[test]
fn an_invitation_can_be_answered_but_its_guests_cannot_be_managed() {
	use calendar::meeting::Response;
	let mut state = State::blank();
	let event = invitation(&mut state, Response::Accepted);
	let form = calendar::meeting::Form::from_event(&event.details);
	let metrics = Metrics::of(Size::new(800.0, 600.0));
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(800.0, 1000.0),
		meeting_section(&state, &form, Some(&event), &metrics, |action| {
			Message::EventEdit(EventEditMessage::EventEditMeeting(action))
		}),
	);
	assert!(ui.find("Video call").is_err());
	assert!(ui.find("Guest permissions").is_err());
	ui.click("Maybe").unwrap();
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::Event(EventMessage::EventReply(id, Response::Tentative)) if id == event.id
	)));
}

#[test]
fn an_unanswered_invitation_asks_for_an_answer_at_the_top_of_its_pane() {
	use calendar::meeting::Response;
	let mut state = State::blank();
	let event = invitation(&mut state, Response::NeedsAction);
	let metrics = Metrics::of(Size::new(400.0, 600.0));

	{
		let banner = invitation_banner(&state, &event, &metrics).expect("an invitation banner");
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(400.0, 400.0),
			banner,
		);
		assert!(ui.find("From Boss").is_ok());
		// A one-off has no series to answer for.
		assert!(ui.find("Answer for all events in the series").is_err());
		ui.click("Yes").unwrap();
		assert!(ui.into_messages().any(|message| matches!(
			message,
			Message::Event(EventMessage::EventReply(id, Response::Accepted)) if id == event.id
		)));
	}

	// The Meeting section leaves the answer to the banner meanwhile.
	let form = calendar::meeting::Form::from_event(&event.details);
	{
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(400.0, 1000.0),
			meeting_section(&state, &form, Some(&event), &metrics, |action| {
				Message::EventEdit(EventEditMessage::EventEditMeeting(action))
			}),
		);
		assert!(ui.find("Going?").is_err());
	}

	// A repeating one can be answered for the whole series.
	let mut repeating = event.clone();
	repeating.details.recurring_event_id = Some("series".into());
	state.calendar.edit_draft = Some(calendar::EditDraft::from_event(&repeating));
	{
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(400.0, 400.0),
			invitation_banner(&state, &repeating, &metrics).unwrap(),
		);
		assert!(ui.find("Answer for all events in the series").is_ok());
	}

	// While the answer is on its way, the banner stays with the answers
	// locked, and the answer is not taken as given yet.
	state.calendar.edit_draft = None;
	state.calendar.begin_reply(calendar::meeting::PendingReply {
		id: event.id.clone(),
		series: None,
		response: Response::Accepted,
		was_waiting: true,
	});
	{
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(400.0, 400.0),
			invitation_banner(&state, &event, &metrics).expect("still an invitation"),
		);
		assert!(ui.find("Sending your answer to Google…").is_ok());
		let _ = ui.click("No");
		assert!(
			!ui.into_messages()
				.any(|message| matches!(message, Message::Event(EventMessage::EventReply(..))))
		);
	}

	// Answered, it is an ordinary event again.
	for response in [Response::Accepted, Response::Declined, Response::Tentative] {
		let answered = invitation(&mut state, response);
		assert!(invitation_banner(&state, &answered, &metrics).is_none());
	}
}

#[test]
fn an_unanswered_invitation_is_painted_in_the_theme_primary() {
	let theme = Theme::Light;
	let mut block = canvas_with_one_block().blocks.remove(0);
	block.color = Color::from_rgb(0.2, 0.6, 0.2);
	assert_eq!(block.paint(&theme), (block.color, on_color(block.color)));
	block.invitation = true;
	let primary = theme.extended_palette().primary;
	assert_eq!(block.paint(&theme), (primary.weak.color, primary.weak.text));
	// Retraced when the theme changes, but only when an invitation shows.
	assert_ne!(
		invitation_key(std::slice::from_ref(&block), &Theme::Light),
		invitation_key(std::slice::from_ref(&block), &Theme::Dark),
	);
	block.invitation = false;
	assert_eq!(
		invitation_key(std::slice::from_ref(&block), &Theme::Dark),
		0
	);
}

#[test]
fn the_draft_block_moves_and_resizes_with_matching_cursors() {
	use iced::widget::canvas::Program;

	let draft_canvas = || {
		let mut canvas = canvas_with_one_block();
		canvas.can_create = false;
		canvas.draft_open = true;
		// 11:00 to 12:00 at 60px/hour -> y in [660, 720].
		canvas.draft_selection = Some((11 * 60, 12 * 60));
		canvas
	};
	let drag_between = |from: Point, to: Point| -> Vec<Message> {
		let element: Element<'_, Message> = layered_canvas(draft_canvas())
			.width(600)
			.height(1440)
			.into();
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(600.0, 1440.0),
			element,
		);
		ui.point_at(from);
		ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
			mouse::Button::Left,
		))]);
		ui.point_at(to);
		ui.simulate([
			iced::Event::Mouse(mouse::Event::CursorMoved { position: to }),
			iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
		]);
		ui.into_messages().collect()
	};

	let canvas = draft_canvas();
	let bounds = Rectangle::new(Point::ORIGIN, Size::new(600.0, 1440.0));
	let x = canvas.gutter + 80.0;
	let top_edge = Point::new(x, 662.0);
	let middle = Point::new(x, 690.0);
	let bottom_edge = Point::new(x, 718.0);
	let existing_event = Point::new(x, 9.0 * 60.0 + 15.0);

	let mut state = DrawState::default();
	assert_eq!(
		canvas.mouse_interaction(&state, bounds, mouse::Cursor::Available(top_edge)),
		mouse::Interaction::ResizingVertically
	);
	assert_eq!(
		canvas.mouse_interaction(&state, bounds, mouse::Cursor::Available(middle)),
		mouse::Interaction::Grab
	);
	assert_eq!(
		canvas.mouse_interaction(&state, bounds, mouse::Cursor::Available(bottom_edge)),
		mouse::Interaction::ResizingVertically
	);
	assert_eq!(
		canvas.mouse_interaction(&state, bounds, mouse::Cursor::Available(existing_event)),
		mouse::Interaction::default()
	);

	// Pressing the middle switches the cursor to Grabbing; pressing an edge keeps ResizingVertically.
	let _ = canvas.update(
		&mut state,
		&iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
		bounds,
		mouse::Cursor::Available(middle),
	);
	assert_eq!(
		canvas.mouse_interaction(&state, bounds, mouse::Cursor::Available(middle)),
		mouse::Interaction::Grabbing
	);
	let _ = canvas.update(
		&mut state,
		&iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
		bounds,
		mouse::Cursor::Available(middle),
	);
	let _ = canvas.update(
		&mut state,
		&iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
		bounds,
		mouse::Cursor::Available(top_edge),
	);
	assert_eq!(
		canvas.mouse_interaction(&state, bounds, mouse::Cursor::Available(top_edge)),
		mouse::Interaction::ResizingVertically
	);

	// Moving the draft block down by 1 hour keeps its 1-hour duration.
	let messages = drag_between(middle, Point::new(x, middle.y + 60.0));
	assert!(matches!(
		messages.as_slice(),
		[
			Message::EventDraft(EventDraftMessage::EventDraftDragging(true)),
			Message::EventDraft(EventDraftMessage::EventDraftAdjusted { start, end }),
		] if *start == canvas.time_at(12 * 60) && *end == canvas.time_at(13 * 60)
	));

	// Resizing the top edge up by 30 minutes keeps the end fixed.
	let messages = drag_between(top_edge, Point::new(x, top_edge.y - 30.0));
	assert!(matches!(
		messages.as_slice(),
		[
			Message::EventDraft(EventDraftMessage::EventDraftDragging(true)),
			Message::EventDraft(EventDraftMessage::EventDraftAdjusted { start, end }),
		] if *start == canvas.time_at(10 * 60 + 30) && *end == canvas.time_at(12 * 60)
	));

	// Resizing the bottom edge down by 45 minutes keeps the start fixed.
	let messages = drag_between(bottom_edge, Point::new(x, bottom_edge.y + 45.0));
	assert!(matches!(
		messages.as_slice(),
		[
			Message::EventDraft(EventDraftMessage::EventDraftDragging(true)),
			Message::EventDraft(EventDraftMessage::EventDraftAdjusted { start, end }),
		] if *start == canvas.time_at(11 * 60) && *end == canvas.time_at(12 * 60 + 45)
	));

	// Clicking elsewhere on the grid dismisses the draft without opening the event underneath.
	let messages = click_at(draft_canvas(), existing_event);
	assert!(matches!(
		messages.as_slice(),
		[Message::EventDraft(EventDraftMessage::EventDraftCancelled)]
	));
}

#[test]
fn calendar_checkboxes_toggle_without_opening_or_dragging_the_event() {
	for compact in [false, true] {
		for completion in [
			Completion::Habit(false),
			Completion::Habit(true),
			Completion::Task(false),
			Completion::Task(true),
		] {
			for linked in [false, true] {
				let mut canvas = canvas_with_one_block();
				canvas.compact = compact;
				canvas.blocks[0].completion = Some(completion);
				let has_record = linked && matches!(completion, Completion::Habit(_));
				if has_record {
					canvas.blocks[0].habit = Some(("h".into(), canvas.day));
				}
				let bounds = canvas.block_rect(&canvas.blocks[0], 600.0);
				let label = if canvas.blocks[0].habit.is_some() {
					habit_actions(bounds).0
				} else {
					bounds
				};
				let checkbox = completion_bounds(label).1;
				assert_eq!(
					canvas.completion_at(checkbox.center(), 600.0),
					(!has_record).then_some(("standup", completion))
				);
				assert!(canvas.record_at(checkbox.center(), 600.0).is_none());
				let element: Element<'_, Message> =
					canvas_widget(canvas).width(600).height(1440).into();
				let mut ui = iced_test::Simulator::with_size(
					Default::default(),
					Size::new(600.0, 1440.0),
					element,
				);
				ui.point_at(checkbox.center());
				ui.simulate([
					iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
					iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
				]);
				let messages: Vec<_> = ui.into_messages().collect();
				assert_eq!(messages.len(), 1, "{messages:?}");
				if has_record {
					assert!(
						matches!(&messages[0], Message::Event(EventMessage::EventOpened(id)) if id == "standup")
					);
					continue;
				}
				match completion {
					Completion::Habit(_) => assert!(
						matches!(&messages[0], Message::Habits(crate::habits::Action::ToggleCompleted(id)) if id == "standup")
					),
					Completion::Task(_) => assert!(
						matches!(&messages[0], Message::Task(TaskMessage::TaskToggled(id)) if id == "standup")
					),
				}
			}
		}
	}
}

#[test]
fn a_completion_change_invalidates_the_grid_cache() {
	let mut canvas = canvas_with_one_block();
	let mut keys = Vec::new();
	for completion in [
		None,
		Some(Completion::Habit(false)),
		Some(Completion::Habit(true)),
		Some(Completion::Task(false)),
		Some(Completion::Task(true)),
	] {
		canvas.blocks[0].completion = completion;
		let key = cache_key(&canvas.blocks, 48.0, GUTTER, false, 0, None);
		assert!(!keys.contains(&key));
		keys.push(key);
	}
}

#[test]
fn calendar_tasks_offer_completion_but_deadline_markers_and_events_do_not() {
	let mut state = State::blank();
	let mut event = calendar::sample_snapshot().events.remove(0);
	assert_eq!(event_completion(&state, &event), None);
	event.id = "task:checkbox".into();
	assert_eq!(
		event_completion(&state, &event),
		Some(Completion::Task(false))
	);
	event.completed = true;
	assert_eq!(
		event_completion(&state, &event),
		Some(Completion::Task(true))
	);
	search_action(
		&mut state,
		calendar::search::Action::DetailsByVisibility(true),
	);
	assert_eq!(event_completion(&state, &event), None);
	search_action(
		&mut state,
		calendar::search::Action::DetailsByVisibility(false),
	);
	event.id = "calendar-task".into();
	event.details.task_data = Some(timeparagon_core::task_db::TaskData {
		id: 100,
		metadata: Default::default(),
	});
	assert!(event.is_calendar_task());
	assert_eq!(
		event_completion(&state, &event),
		Some(Completion::Task(true))
	);
	event.id = "deadline:calendar-task".into();
	assert_eq!(event_completion(&state, &event), None);
}

#[test]
fn a_compact_task_checkbox_captures_the_click_inside_the_event_button() {
	let mut state = State::blank();
	let mut event = calendar::sample_snapshot().events.remove(0);
	event.id = "task:checkbox".into();
	let metrics = Metrics::of(Size::new(400.0, 100.0));
	for completed in [false, true] {
		event.completed = completed;
		for busy in [false, true] {
			state.task_operations.busy.remove_task(&event.id);
			if busy {
				state.task_operations.busy.insert(event.id.clone());
			}
			let mut ui = iced_test::Simulator::with_size(
				Default::default(),
				Size::new(400.0, 100.0),
				all_day_chip(&state, &event, &metrics),
			);
			ui.point_at(Point::new(385.0, 13.0));
			ui.simulate([
				iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
				iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
			]);
			let messages: Vec<_> = ui.into_messages().collect();
			if !busy {
				assert_eq!(messages.len(), 1, "{messages:?}");
				assert!(
					matches!(&messages[0], Message::Task(TaskMessage::TaskToggled(id)) if id == &event.id)
				);
			} else {
				assert!(
					!messages
						.iter()
						.any(|message| matches!(message, Message::Task(_)))
				);
			}
		}
	}
}

#[test]
fn a_compact_habit_checkbox_captures_the_click_inside_the_event_button() {
	let mut state = State::blank();
	let mut event = calendar::sample_snapshot().events.remove(0);
	event.details.habit = true;
	let metrics = Metrics::of(Size::new(400.0, 100.0));
	for busy in [false, true] {
		if busy {
			state.habits.completing.insert(event.id.clone());
		}
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			Size::new(400.0, 100.0),
			all_day_chip(&state, &event, &metrics),
		);
		ui.point_at(Point::new(385.0, 13.0));
		ui.simulate([
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
			iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
		]);
		let messages: Vec<_> = ui.into_messages().collect();
		if !busy {
			assert_eq!(messages.len(), 1, "{messages:?}");
			assert!(
				matches!(&messages[0], Message::Habits(crate::habits::Action::ToggleCompleted(id)) if id == &event.id)
			);
		} else {
			assert!(
				!messages
					.iter()
					.any(|message| matches!(message, Message::Habits(_)))
			);
		}
	}
}

#[test]
fn day_unslotted_count_matches_today_and_keeps_unfinished_separate() {
	let mut state = State::blank();
	let today = crate::clock::now().date_naive();
	let mut task = calendar::sample_snapshot().events.remove(0);
	task.id = "task:open".into();
	task.calendar_id = "tasks:inbox".into();
	task.title = "Open".into();
	task.all_day = true;
	task.completed = false;
	task.start = calendar::at_clock(today, 0, 0);
	task.end = task.start + chrono::Duration::days(1);
	task.details = Default::default();
	let mut overdue = task.clone();
	overdue.id = "task:overdue".into();
	overdue.details.description = "".into();
	overdue
		.details
		.task_data
		.get_or_insert_with(|| timeparagon_core::task_db::TaskData {
			id: 100,
			metadata: Default::default(),
		})
		.metadata
		.deadline = Some(
		timeparagon_core::calendar::deadline::parse_input(&format!(
			"{} 00:00",
			today.pred_opt().unwrap()
		))
		.unwrap(),
	);
	let mut done = task.clone();
	done.id = "task:done".into();
	done.completed = true;
	let mut blocked = task.clone();
	blocked.id = "task:blocked".into();
	blocked.details.task_data = Some(crate::task_db::TaskData {
		id: 101,
		metadata: crate::timeblocking::Metadata {
			block: Some("missing-block".into()),
			..Default::default()
		},
	});
	state.calendar.day = today;
	state.calendar.events = vec![task, overdue, done, blocked];
	assert_eq!(crate::inbox::today_tasks(&state).len(), 1);
	assert_eq!(crate::inbox::unfinished_tasks(&state).len(), 1);
	let metrics = Metrics::of(Size::new(900.0, 700.0));
	let mut ui = iced_test::Simulator::with_size(
		iced_test::core::Settings::default(),
		Size::new(900.0, 700.0),
		header::all_day_row_on(&state, &metrics, today, false).unwrap(),
	);
	assert!(
		ui.find("1 unfinished.  0 in inbox.  1 not slotted in")
			.is_ok()
	);
}

#[test]
fn recurring_time_change_prompt_offers_each_scope_at_narrow_and_wide_widths() {
	use iced_test::{Simulator, core::Settings};
	for size in [Size::new(360.0, 640.0), Size::new(1000.0, 700.0)] {
		for (label, scope) in [
			("This event", calendar::SaveScope::Current),
			(
				"This and following events",
				calendar::SaveScope::CurrentAndFuture,
			),
			("All events", calendar::SaveScope::All),
		] {
			let mut state = State::blank();
			state.calendar = calendar::Store::with_snapshot(calendar::sample_snapshot());
			let event = state
				.calendar
				.events
				.iter_mut()
				.find(|e| !e.is_task())
				.unwrap();
			event.details.recurring_event_id = Some("series".into());
			let original = event.clone();
			state.calendar.pending_move = Some(calendar::PendingMove {
				id: original.id.clone(),
				start: original.start,
				end: original.end,
				original,
				scope: None,
				partner: None,
				with_partner: None,
			});
			let metrics = Metrics::of(size);
			let mut ui = Simulator::with_size(
				Settings::default(),
				size,
				move_confirmation(&state, &metrics),
			);
			ui.click(label).unwrap();
			assert!(ui.into_messages().any(|m| matches!(m,
				Message::Event(EventMessage::EventMoveScoped(chosen)) if chosen == scope
			)));
		}
	}
}

#[test]
fn scheduled_task_deadline_follows_repeat_and_opens_the_original_task() {
	let mut state = State::blank();
	let mut snapshot = calendar::sample_snapshot();
	let task = snapshot
		.events
		.iter_mut()
		.find(|event| event.id == "standup")
		.unwrap();
	let deadline_day = task.start.date_naive().succ_opt().unwrap();
	task.details.task_data = Some(crate::task_db::TaskData {
		id: 81,
		metadata: crate::timeblocking::Metadata {
			deadline: Some(
				calendar::deadline::parse_input(&format!("{deadline_day} 17:00")).unwrap(),
			),
			..Default::default()
		},
	});
	let original_times = (task.start, task.end);
	state.calendar = calendar::Store::with_snapshot(snapshot);
	let markers = state
		.calendar
		.deadline_markers_on(deadline_day, &state.config.calendar);
	assert_eq!(markers.len(), 1);
	assert!(
		state
			.calendar
			.deadline_markers_on(deadline_day.succ_opt().unwrap(), &state.config.calendar)
			.is_empty()
	);
	let _ = crate::app::update(
		&mut state,
		Message::Event(EventMessage::EventOpened(markers[0].id.clone())),
	);
	assert_eq!(state.calendar.open_event.as_deref(), Some("standup"));
	let draft = state.calendar.edit_draft.as_ref().unwrap();
	assert_eq!((draft.start, draft.end), original_times);
	assert_eq!(draft.deadline_text, format!("{deadline_day} 17:00"));
	let metrics = Metrics::of(Size::new(480.0, 2200.0));
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		details_pane(&state, &metrics),
	);
	let repeat = ui.find("Repeat").unwrap().bounds();
	let deadline = ui.find("Deadline").unwrap().bounds();
	let projects = ui.find("Projects").unwrap().bounds();
	assert!(repeat.y < deadline.y && deadline.y < projects.y);
}

/// The week view widens its columns by exactly this much to fit the bar, so
/// the day headings stay over their columns when the hour grid scrolls.
#[test]
fn a_scrolling_grid_gives_its_bar_exactly_the_reserved_space() {
	use iced::advanced::renderer::Headless;
	let renderer = iced::futures::executor::block_on(iced::Renderer::new(
		iced::Font::DEFAULT,
		iced::Pixels(16.0),
		Some("tiny-skia"),
	))
	.unwrap();
	let mut grid: Element<'_, Message> =
		crate::ui::controls::scrollable(iced::widget::Space::new().width(Fill).height(600.0))
			.direction(scrollable::Direction::Vertical(grid_scrollbar()))
			.height(Fill)
			.into();
	let mut tree = iced::advanced::widget::Tree::new(&grid);
	let limits = iced::advanced::layout::Limits::new(Size::ZERO, Size::new(200.0, 100.0));
	grid.as_widget_mut().layout(&mut tree, &renderer, &limits);
	let node = grid.as_widget_mut().layout(&mut tree, &renderer, &limits);
	assert_eq!(
		node.children()[0].size().width,
		200.0 - GRID_SCROLLBAR_SPACE
	);
}

#[test]
fn notes_and_a_location_are_marked_in_the_bottom_left_corner() {
	let tall = Rectangle::new(Point::new(100.0, 200.0), Size::new(120.0, 90.0));
	let text_bottom = tall.y + 35.0;

	// The note comes first, in the corner, and the pin to its right.
	let slots = mark_slots(tall, text_bottom, false, marks(true, true));
	assert_eq!(
		slots.iter().map(|(mark, _)| *mark).collect::<Vec<_>>(),
		[Mark::Note, Mark::Location]
	);
	let (note, pin) = (slots[0].1, slots[1].1);
	assert_eq!(note.x, tall.x + BLOCK_PADDING);
	assert!(pin.x > note.x + note.width);
	assert_eq!(note.y, pin.y);
	assert!((tall.y + tall.height) - (note.y + note.height) < 6.0);

	// With no note the pin takes the corner itself.
	let slots = mark_slots(tall, text_bottom, false, marks(false, true));
	assert_eq!(slots.len(), 1);
	assert_eq!(slots[0], (Mark::Location, note));

	assert!(mark_slots(tall, text_bottom, false, marks(false, false)).is_empty());
}

#[test]
fn block_marks_are_left_out_where_they_do_not_fit() {
	let block = Rectangle::new(Point::new(0.0, 0.0), Size::new(120.0, 40.0));

	// Below a title and time that fill the block there is no room at all.
	assert!(mark_slots(block, 35.0, false, marks(true, true)).is_empty());

	// A block wide enough for one icon keeps the note and drops the pin.
	let narrow = Rectangle {
		width: BLOCK_PADDING + BLOCK_PADDING_RIGHT + 16.0,
		..block
	};
	let slots = mark_slots(narrow, 10.0, false, marks(true, true));
	assert_eq!(slots.len(), 1);
	assert_eq!(slots[0].0, Mark::Note);
	assert!(slots[0].1.x + slots[0].1.width <= narrow.x + narrow.width);

	// And one narrower still shows neither.
	let sliver = Rectangle {
		width: BLOCK_PADDING + 4.0,
		..block
	};
	assert!(mark_slots(sliver, 10.0, false, marks(true, true)).is_empty());
}

#[test]
fn a_block_is_marked_when_notes_are_connected_to_its_event() {
	let mut state = State::blank();
	let snapshot = calendar::sample_snapshot();
	let (event, other) = (snapshot.events[0].clone(), snapshot.events[1].clone());
	state.calendar = calendar::Store::with_snapshot(snapshot);
	assert_eq!(newest_note(&state, &event), None);

	let link = crate::notes::target_of(&state, &event).unwrap();
	let agenda = state.notes.library.create("Agenda", vec![link]);
	assert_eq!(newest_note(&state, &event), Some(agenda));
	assert_eq!(newest_note(&state, &other), None);
}

#[test]
fn a_block_is_marked_when_its_event_or_task_has_a_location() {
	use timeparagon_core::places::has_location;
	let mut state = State::blank();
	let mut event = calendar::sample_snapshot().events.remove(1);
	assert!(!has_location(&state.config.travel.places, &event));
	event.details.location = "  ".into();
	assert!(!has_location(&state.config.travel.places, &event));
	event.details.location = "Cafe on Main St".into();
	assert!(has_location(&state.config.travel.places, &event));

	// A task keeps its place in its metadata, not Google's location text.
	let mut task = calendar::sample_snapshot().events.remove(1);
	let place = state
		.config
		.travel
		.add_place("Library", "1 Main St", "m-library", 1.0, 2.0);
	let mut metadata = crate::timeblocking::Metadata::default();
	task.details.task_data = Some(crate::task_db::TaskData {
		id: 7,
		metadata: metadata.clone(),
	});
	assert!(!has_location(&state.config.travel.places, &task));
	metadata.location = Some(place);
	task.details.task_data.as_mut().unwrap().metadata = metadata;
	assert!(has_location(&state.config.travel.places, &task));
}

#[test]
fn hidden_events_leave_every_calendar_view_and_other_can_restore_them() {
	let mut state = search_state();
	state.week_anchor = state.calendar.day;
	let mut target = state.calendar.event("standup").unwrap().clone();
	target.id = "hidden-target".into();
	target.title = "Hidden target event".into();
	target.all_day = true;
	target.start = calendar::at_clock(state.calendar.day, 0, 0);
	target.end = calendar::at_clock(state.calendar.day.succ_opt().unwrap(), 0, 0);
	state.calendar.events.push(target.clone());
	let metrics = Metrics::of(Size::new(1400.0, 1000.0));
	type Render = for<'a> fn(&'a State, &Metrics) -> Element<'a, Message>;
	let views: [Render; 5] = [
		view,
		weekly_view,
		two_week_view,
		monthly_view,
		schedule_view,
	];
	for render in views {
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			render(&state, &metrics),
		);
		assert!(ui.find("Hidden target event").is_ok());
	}
	state.config.calendar.set_event_hidden(&target, true);
	for render in views {
		let mut ui = iced_test::Simulator::with_size(
			Default::default(),
			metrics.size,
			render(&state, &metrics),
		);
		assert!(ui.find("Hidden target event").is_err());
	}
	// The recovery list survives navigating away from the event's range and filters.
	state.calendar.events.clear();
	search_action(
		&mut state,
		calendar::search::Action::Query("no match".into()),
	);
	let _ = crate::app::update(
		&mut state,
		Message::Calendar(CalendarMessage::CalendarOtherToggled),
	);
	assert_eq!(state.popup, Some(Popup::CalendarOther));
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		other_overlay(&state, &metrics),
	);
	assert!(ui.find("Hidden target event").is_ok());
	assert!(ui.find("Zoom in").is_ok());
	ui.click("Unhide").unwrap();
	let messages: Vec<_> = ui.into_messages().collect();
	assert!(messages.iter().any(|message| matches!(
		message,
		Message::Calendar(CalendarMessage::CalendarEventUnhidden(_, _))
	)));
	for message in messages {
		let _ = crate::app::update(&mut state, message);
	}
	assert!(!state.config.calendar.event_hidden(&target));
	let mut calendars = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		menu_overlay(&state, &metrics),
	);
	assert!(calendars.find("Zoom in").is_err());
	calendars.click("Other").unwrap();
	assert!(calendars.into_messages().any(|message| matches!(
		message,
		Message::Calendar(CalendarMessage::CalendarOtherToggled)
	)));
}

#[test]
fn saving_the_hidden_toggle_applies_only_after_success_and_closes_the_event() {
	let mut state = search_state();
	let target = state.calendar.event("standup").unwrap().clone();
	state.calendar.open_event = Some(target.id.clone());
	state.calendar.edit_draft = Some(calendar::EditDraft::from_event(&target));
	let _ = crate::app::update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditHiddenToggled(true)),
	);
	assert!(!state.config.calendar.event_hidden(&target));
	assert!(!state.calendar.edit_draft.as_ref().unwrap().changes(&target));
	state.calendar.edit_draft.as_mut().unwrap().saving = true;
	let _ = crate::app::update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditSaved(Ok(calendar::api::Saved {
			link: String::new(),
			zoom_needed: false,
		}))),
	);
	assert!(state.config.calendar.event_hidden(&target));
	assert!(state.calendar.open_event.is_none());
	assert!(state.calendar.edit_draft.is_none());
}

#[test]
fn the_draft_block_renders_opaque_above_other_blocks_with_a_gray_border() {
	let make_canvas = |with_block: bool| {
		let mut canvas = canvas_with_one_block();
		canvas.can_create = false;
		canvas.draft_open = true;
		canvas.draft_selection = Some((60, 180));
		if with_block {
			canvas.blocks[0].title = "Underlying Event Title That Must Not Show".into();
			canvas.blocks[0].when = "1:00AM – 3:00AM".into();
			canvas.blocks[0].start_min = 60;
			canvas.blocks[0].end_min = 180;
			canvas.blocks[0].color = Color::from_rgb8(0xE5, 0x39, 0x35);
		} else {
			canvas.blocks.clear();
		}
		canvas
	};
	let render = |canvas: DayCanvas, theme: &Theme| {
		let size = Size::new(300.0, 240.0);
		let element: Element<'_, Message> = layered_canvas(canvas)
			.width(size.width)
			.height(size.height)
			.into();
		let mut ui =
			iced_test::Simulator::with_size(iced_test::core::Settings::default(), size, element);
		let directory = tempfile::tempdir().unwrap();
		ui.snapshot(theme)
			.unwrap()
			.matches_image(directory.path().join("draft"))
			.unwrap();
		let path = std::fs::read_dir(directory.path())
			.unwrap()
			.next()
			.unwrap()
			.unwrap()
			.path();
		iced::advanced::graphics::image::load(&iced::advanced::image::Handle::from_path(path))
			.unwrap()
	};

	let rect = make_canvas(true).draft_rect(60, 180, 300.0);
	for theme in [Theme::Light, Theme::Dark] {
		let overlapping = render(make_canvas(true), &theme);
		let alone = render(make_canvas(false), &theme);
		let scale = overlapping.width() as f32 / 300.0;

		let x0 = ((rect.x + 4.0) * scale).ceil() as u32;
		let x1 = ((rect.x + rect.width - 4.0) * scale).floor() as u32;
		let y0 = ((rect.y + 4.0) * scale).ceil() as u32;
		let y1 = ((rect.y + rect.height - 4.0) * scale).floor() as u32;
		for y in y0..y1 {
			for x in x0..x1 {
				assert_eq!(
					overlapping.get_pixel(x, y).0,
					alone.get_pixel(x, y).0,
					"underlying block leaked into draft interior at ({x}, {y}) in {theme:?}"
				);
			}
		}

		// The border along the top edge is neutral gray rather than accent blue.
		let bx = ((rect.x + rect.width / 2.0) * scale).round() as u32;
		let by = (rect.y * scale).round() as u32;
		let [r, g, b, _] = overlapping.get_pixel(bx, by).0;
		assert!(
			(r as i16 - g as i16).abs() <= 6 && (g as i16 - b as i16).abs() <= 6,
			"expected gray draft border at ({bx}, {by}) in {theme:?}, got rgb({r}, {g}, {b})"
		);
	}
}

#[test]
fn dragging_half_of_a_combined_pair_to_another_day_asks_to_move_both() {
	let mut snapshot = calendar::sample_snapshot();
	let timed = snapshot
		.events
		.iter_mut()
		.find(|e| e.id == "standup")
		.unwrap();
	timed.details.all_day_pair = Some("pair".into());
	let mut whole = timed.clone();
	whole.id = "standup-day".into();
	whole.all_day = true;
	whole.start = calendar::at_clock(timed.start.date_naive(), 0, 0);
	whole.end = whole.start + chrono::Duration::days(1);
	let (timed, whole) = (timed.clone(), whole.clone());
	snapshot.events.push(whole.clone());
	let drag = |state: &mut State, hours: i64| {
		let _ = crate::app::update(
			state,
			Message::Event(EventMessage::EventTimeChanged {
				id: "standup".into(),
				start: timed.start + chrono::Duration::hours(hours),
				end: timed.end + chrono::Duration::hours(hours),
			}),
		);
	};

	// Later the same day: the all-day half stays, and nothing is asked.
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(snapshot.clone());
	drag(&mut state, 1);
	assert!(state.calendar.pending_move.is_none());
	assert_eq!(
		state.calendar.event("standup-day").unwrap().start,
		whole.start
	);

	// The next day: asked first, then both move.
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(snapshot.clone());
	drag(&mut state, 24);
	assert!(state.calendar.pending_move.as_ref().unwrap().asks_pair());
	let metrics = Metrics::of(Size::new(360.0, 640.0));
	let mut ui = iced_test::Simulator::with_size(
		Default::default(),
		metrics.size,
		move_confirmation(&state, &metrics),
	);
	assert!(ui.find("Move its all-day event too?").is_ok());
	ui.click("Move both").unwrap();
	let message = ui
		.into_messages()
		.find(|m| matches!(m, Message::Event(EventMessage::EventMovePaired(true))))
		.unwrap();
	let _ = crate::app::update(&mut state, message);
	assert!(state.calendar.pending_move.is_none());
	let moved = state.calendar.event("standup-day").unwrap();
	assert_eq!(moved.start, whole.start + chrono::Duration::days(1));
	assert_eq!(moved.end, whole.end + chrono::Duration::days(1));

	// Only this one: the all-day half stays where it was.
	let mut state = State::blank();
	state.calendar = calendar::Store::with_snapshot(snapshot);
	drag(&mut state, 24);
	let _ = crate::app::update(
		&mut state,
		Message::Event(EventMessage::EventMovePaired(false)),
	);
	assert!(state.calendar.pending_move.is_none());
	assert_eq!(
		state.calendar.event("standup-day").unwrap().start,
		whole.start
	);
}
