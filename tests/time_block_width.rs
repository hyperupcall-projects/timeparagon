//! All task/event/habit/block editors share one independent window lifecycle.
use iced::{Size, Task, futures::StreamExt, window};
use iced_test::runtime::{self, Action, window::Action as WindowAction};
use timeparagon::app::{EventMessage, NavigationMessage, SettingsMessage, SystemMessage};
use timeparagon::{
	app::{self, LayoutField, Message, Screen, Sidebar, State},
	calendar,
	config::Config,
	panel, timeblocking,
};

fn state(sidebar: bool, screen: Screen) -> State {
	let mut state = State::blank();
	state.main_window = Some(window::Id::unique());
	state.screen = screen;
	if sidebar {
		state.sidebar = Some(Sidebar {
			width: 200.0,
			side: panel::Side::Left,
		});
		state.main_size = Size::new(216.0, 700.0);
	}
	let mut snapshot = calendar::sample_snapshot();
	let mut task = snapshot.events[1].clone();
	task.id = "task:example".into();
	task.calendar_id = "tasks:list".into();
	snapshot.events.push(task);
	state.calendar = calendar::Store::with_snapshot(snapshot);
	state.config.calendar.app_calendar =
		Some(state.calendar.event("standup").unwrap().calendar_id.clone());
	state
}

#[derive(Debug)]
enum Geometry {
	Open(window::Id, window::Settings),
	Resize(window::Id, Size),
	Close(window::Id),
}

fn actions(task: Task<Message>) -> Vec<Geometry> {
	iced::futures::executor::block_on(async {
		let mut result = Vec::new();
		if let Some(mut stream) = runtime::task::into_stream(task) {
			while let Some(action) = stream.next().await {
				match action {
					Action::Window(WindowAction::Open(id, settings, sender)) => {
						result.push(Geometry::Open(id, settings));
						let _ = sender.send(id);
					}
					Action::Window(WindowAction::Resize(id, size)) => {
						result.push(Geometry::Resize(id, size))
					}
					Action::Window(WindowAction::Close(id)) => result.push(Geometry::Close(id)),
					_ => {}
				}
			}
		}
		result
	})
}

/// The message that opens `event`'s editor: a block is planned, anything else opened.
fn opening(event: &str) -> Message {
	if event == "standup" {
		Message::TimeBlocking(timeblocking::Action::Plan(event.into()))
	} else {
		Message::Event(EventMessage::EventOpened(event.into()))
	}
}

#[test]
fn every_details_destination_uses_an_independent_editor() {
	for sidebar in [false, true] {
		for screen in [
			Screen::Calendar,
			Screen::Inbox,
			Screen::Overdue,
			Screen::Triaged,
			Screen::Backlog,
			Screen::Habits,
		] {
			for event in ["lunch", "task:example", "standup"] {
				let mut state = state(sidebar, screen);
				let original = state.main_size;
				let main = state.main_window.unwrap();
				let result = actions(app::update(&mut state, opening(event)));
				let editor = state.editor_window.unwrap();
				let width = (if event == "standup" {
					state.config.views.time_block_width()
				} else {
					state.config.views.detail_width()
				}) + if state.day_plan_active() {
					state.calendar_width()
				} else {
					0.0
				};
				assert!(matches!(result.as_slice(), [Geometry::Open(id, settings)]
                    if *id == editor && settings.size.width == width && !settings.decorations));
				assert_ne!(main, editor);
				assert_eq!(state.main_size, original);
				assert_eq!(state.main_window, Some(main));
				// Switching among same-kind items reuses the editor surface.
				assert!(actions(app::update(&mut state, opening(event))).is_empty());
				assert_eq!(state.editor_window, Some(editor));
			}
		}
	}
}

#[test]
fn closing_a_block_preserves_details_and_resizes_only_the_editor() {
	for sidebar in [false, true] {
		let mut state = state(sidebar, Screen::Calendar);
		let _ = actions(app::update(
			&mut state,
			Message::TimeBlocking(timeparagon::timeblocking::Action::Plan("standup".into())),
		));
		let editor = state.editor_window.unwrap();
		let _ = actions(app::update(
			&mut state,
			Message::TimeBlocking(timeblocking::Action::Details("lunch".into())),
		));
		let result = actions(app::update(
			&mut state,
			Message::TimeBlocking(timeblocking::Action::Close),
		));
		assert!(
			matches!(result.as_slice(), [Geometry::Resize(id, size)] if *id == editor && size.width == state.config.views.detail_width())
		);
		assert!(state.details_pane_open);
		assert!(state.timeblocking.block.is_none());
		let result = actions(app::update(
			&mut state,
			Message::Event(EventMessage::EventClosed),
		));
		assert!(matches!(result.as_slice(), [Geometry::Close(id)] if *id == editor));
		assert!(state.editor_window.is_none());
	}
}

#[test]
fn deleting_an_open_block_closes_its_editor_only_on_success() {
	for sidebar in [false, true] {
		let mut state = state(sidebar, Screen::Calendar);
		let _ = actions(app::update(
			&mut state,
			Message::TimeBlocking(timeparagon::timeblocking::Action::Plan("standup".into())),
		));
		let editor = state.editor_window.unwrap();
		assert!(
			actions(app::update(
				&mut state,
				Message::Event(EventMessage::EventDeleted(
					"standup".into(),
					Err("Offline".into())
				))
			))
			.is_empty()
		);
		assert_eq!(state.editor_window, Some(editor));
		let result = actions(app::update(
			&mut state,
			Message::Event(EventMessage::EventDeleted("standup".into(), Ok(()))),
		));
		assert!(matches!(result.as_slice(), [Geometry::Close(id)] if *id == editor));
		// The block stays in view, locked by the local edits, until Google
		// confirms the delete.
		assert!(state.calendar.event("standup").is_some());
		assert!(state.timeblocking.block.is_none());
		assert!(state.editor_window.is_none());
	}
}

#[test]
fn configured_editor_widths_apply_live_and_survive_restart() {
	for sidebar in [false, true] {
		let mut state = state(sidebar, Screen::Inbox);
		let _ = actions(app::update(
			&mut state,
			Message::TimeBlocking(timeparagon::timeblocking::Action::Plan("standup".into())),
		));
		let editor = state.editor_window.unwrap();
		let original = state.main_size;
		let result = actions(app::update(
			&mut state,
			Message::Settings(SettingsMessage::TimeBlockWidthChanged(240.0)),
		));
		assert!(
			matches!(result.as_slice(), [Geometry::Resize(id, size)] if *id == editor && size.width == 240.0 + state.calendar_width())
		);
		let mut config = state.config.clone();
		config.views.time_block_width = 220.0;
		let result = actions(app::update(
			&mut state,
			Message::System(SystemMessage::ConfigReloaded(config)),
		));
		assert!(
			matches!(result.as_slice(), [Geometry::Resize(id, size)] if *id == editor && size.width == 220.0 + state.calendar_width())
		);
		assert_eq!(state.main_size, original);
		let config: Config = toml::from_str(&toml::to_string(&state.config).unwrap()).unwrap();
		assert_eq!(config.views.time_block_width(), 220.0);
	}
}

#[test]
fn sidebar_margin_and_width_changes_do_not_add_editor_width_to_the_panel() {
	for side in [panel::Side::Left, panel::Side::Right] {
		let mut state = state(true, Screen::Inbox);
		state.sidebar.as_mut().unwrap().side = side;
		let _ = actions(app::update(
			&mut state,
			Message::Event(EventMessage::EventOpened("task:example".into())),
		));
		let main = state.main_window.unwrap();
		let result = actions(app::update(
			&mut state,
			Message::Settings(SettingsMessage::ScreenMarginChanged(20.0)),
		));
		assert!(result.iter().any(
			|a| matches!(a, Geometry::Resize(id, size) if *id == main && size.width == 240.0)
		));
		let result = actions(app::update(
			&mut state,
			Message::Settings(SettingsMessage::CalendarWidthChanged(300.0)),
		));
		assert!(result.iter().any(
			|a| matches!(a, Geometry::Resize(id, size) if *id == main && size.width == 340.0)
		));
	}
}

#[test]
fn switching_tabs_closes_and_reopens_the_editor_surface() {
	for sidebar in [false, true] {
		let mut state = state(sidebar, Screen::Calendar);
		let _ = actions(app::update(
			&mut state,
			Message::Event(EventMessage::EventOpened("lunch".into())),
		));
		let editor = state.editor_window.unwrap();
		let result = actions(app::update(
			&mut state,
			Message::Navigation(NavigationMessage::ScreenSelected(Screen::Settings)),
		));
		assert!(
			result
				.iter()
				.any(|a| matches!(a, Geometry::Close(id) if *id == editor))
		);
		assert!(state.editor_window.is_none());
		let result = actions(app::update(
			&mut state,
			Message::Navigation(NavigationMessage::ScreenSelected(Screen::Calendar)),
		));
		assert!(result.iter().any(|a| matches!(a, Geometry::Open(..))));
		assert_ne!(state.editor_window, Some(editor));
	}
}

#[test]
fn hiding_and_reopening_a_panel_preserves_only_its_original_reservation() {
	use std::sync::mpsc;
	use timeparagon::app::PanelCommand;
	let mut state = state(true, Screen::Inbox);
	state.panel_config = Some(panel::PanelConfig::default());
	let (tx, rx) = mpsc::channel();
	state.panel_command_rx = Some(rx);
	let main = state.main_window.unwrap();
	let _ = actions(app::update(
		&mut state,
		Message::Event(EventMessage::EventOpened("task:example".into())),
	));
	let editor = state.editor_window.unwrap();
	tx.send(PanelCommand::Hide).unwrap();
	let result = actions(app::update(
		&mut state,
		Message::System(SystemMessage::PanelCommandPolled),
	));
	for target in [main, editor] {
		assert!(
			result
				.iter()
				.any(|a| matches!(a, Geometry::Close(id) if *id == target))
		);
	}
	let _ = actions(app::update(
		&mut state,
		Message::System(SystemMessage::WindowClosed(main)),
	));
	assert!(state.editor_window.is_none());
	tx.send(PanelCommand::Show).unwrap();
	let result = actions(app::update(
		&mut state,
		Message::System(SystemMessage::PanelCommandPolled),
	));
	assert!(
		matches!(result.as_slice(), [Geometry::Open(_, settings)] if settings.size.width == 216.0)
	);
}

#[test]
fn layout_numbers_can_be_cleared_retyped_and_submitted_with_bounds() {
	let mut state = state(false, Screen::Calendar);
	for input in ["", "2", "28", "280"] {
		let _ = app::update(
			&mut state,
			Message::Settings(SettingsMessage::ViewLayoutInputChanged(
				LayoutField::CalendarWidth,
				input.into(),
			)),
		);
	}
	assert_eq!(state.config.views.calendar_width, Some(280.0));
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::ViewLayoutInputChanged(
			LayoutField::ScreenMargin,
			"31".into(),
		)),
	);
	assert_eq!(state.config.views.margin(), 8.0);
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::ViewLayoutInputSubmitted(
			LayoutField::ScreenMargin,
		)),
	);
	assert_eq!(state.config.views.margin(), 30.0);
	let _ = app::update(
		&mut state,
		Message::Settings(SettingsMessage::ScreenMarginChanged(-1.0)),
	);
	assert_eq!(state.config.views.margin(), 0.0);
}

#[test]
fn focus_replaces_the_day_pane_without_opening_or_resizing_a_window() {
	use timeparagon::app::Pane;
	for sidebar in [false, true] {
		for screen in [Screen::Calendar, Screen::Today] {
			let mut state = state(sidebar, screen);
			// Reconcile the initial day timeline (beside the list on Today).
			let _ = actions(app::update(
				&mut state,
				Message::TimeBlocking(timeblocking::Action::CloseView),
			));
			let panes = state.overlay_panes();
			let editor = state.editor_window;
			let main_size = state.main_size;
			let editor_size = Size::new(state.overlay_width(), 900.0);
			let result = actions(app::update(
				&mut state,
				Message::TimeBlocking(timeblocking::Action::View("standup".into())),
			));
			assert!(result.is_empty(), "{screen:?}: {result:?}");
			assert_eq!(state.overlay_panes(), panes);
			assert!(!panes.contains(&Pane::TimeBlock));
			assert_eq!(state.editor_window, editor);
			assert_eq!(state.main_size, main_size);
			assert!(state.timeblocking.block.is_none());
			{
				let mut main = iced_test::Simulator::with_size(
					iced_test::core::Settings::default(),
					main_size,
					timeparagon::ui::view(&state),
				);
				assert_eq!(
					main.find("I got distracted").is_ok(),
					!state.day_plan_active()
				);
				if editor.is_some() {
					let mut ui = iced_test::Simulator::with_size(
						iced_test::core::Settings::default(),
						editor_size,
						timeparagon::ui::editor_window(&state),
					);
					assert!(ui.find("I got distracted").is_ok());
					assert!(ui.find("Actions").is_err(), "day timeline was replaced");
				}
			}
			let result = actions(app::update(
				&mut state,
				Message::TimeBlocking(timeblocking::Action::CloseView),
			));
			assert!(result.is_empty());
			assert_eq!(state.overlay_panes(), panes);
			if editor.is_some() {
				let mut ui = iced_test::Simulator::with_size(
					iced_test::core::Settings::default(),
					editor_size,
					timeparagon::ui::editor_window(&state),
				);
				assert!(ui.find("Actions").is_ok(), "day timeline returns on Close");
				assert!(ui.find("I got distracted").is_err());
			}
		}
	}
}

#[test]
fn a_task_opened_from_the_focus_page_goes_beside_it_and_each_closes_alone() {
	use timeparagon::app::Pane;
	for screen in [Screen::Calendar, Screen::Today] {
		let mut state = state(true, screen);
		let _ = actions(app::update(
			&mut state,
			Message::TimeBlocking(timeblocking::Action::View("standup".into())),
		));
		let _ = actions(app::update(&mut state, opening("task:example")));
		let mut expected = vec![Pane::Detail];
		if state.day_plan_active() {
			expected.insert(0, Pane::PlanCalendar);
		}
		assert_eq!(state.overlay_panes(), expected, "{screen:?}");
		{
			let mut ui = iced_test::Simulator::with_size(
				iced_test::core::Settings::default(),
				Size::new(state.overlay_width(), 800.0),
				timeparagon::ui::editor_window(&state),
			);
			assert_eq!(ui.find("Pomodoro").is_ok(), state.day_plan_active());
			assert!(ui.find("Complete task").is_ok(), "task shown on {screen:?}");
			if state.day_plan_active() {
				let focus = ui.find("I got distracted").unwrap().bounds();
				let task = ui.find("Complete task").unwrap().bounds();
				assert!(focus.x + focus.width < task.x);
				assert!(ui.find("Actions").is_err(), "focus stays in the day pane");
			}
			let mut main = iced_test::Simulator::with_size(
				iced_test::core::Settings::default(),
				state.main_size,
				timeparagon::ui::view(&state),
			);
			assert_eq!(main.find("Pomodoro").is_ok(), !state.day_plan_active());
		}

		let _ = actions(app::update(
			&mut state,
			Message::TimeBlocking(timeblocking::Action::CloseView),
		));
		assert_eq!(state.calendar.open_event.as_deref(), Some("task:example"));
		assert!(!state.overlay_panes().contains(&Pane::TimeBlock));

		let _ = actions(app::update(
			&mut state,
			Message::TimeBlocking(timeblocking::Action::View("standup".into())),
		));
		let _ = actions(app::update(&mut state, opening("task:example")));
		let _ = actions(app::update(
			&mut state,
			Message::Event(EventMessage::EventClosed),
		));
		assert_eq!(state.timeblocking.focus.as_deref(), Some("standup"));
		assert!(!state.overlay_panes().contains(&Pane::TimeBlock));
		assert_eq!(state.editor_window.is_some(), state.day_plan_active());
	}
}

#[test]
fn plan_and_its_task_open_successive_panes_to_the_right_of_the_day() {
	assert_plan_task_panes(false, false);
}

#[test]
fn a_calendar_task_in_plan_opens_a_third_view_without_closing_plan() {
	assert_plan_task_panes(true, false);
}

#[test]
fn an_available_task_from_another_block_opens_beside_the_current_plan() {
	assert_plan_task_panes(false, true);
}

fn assert_plan_task_panes(calendar_task: bool, other_block: bool) {
	use timeparagon::app::Pane;
	let task_id = if calendar_task {
		"calendar-task"
	} else {
		"task:example"
	};
	for screen in [Screen::Calendar, Screen::Today] {
		let mut state = state(true, screen);
		let mut block = state.calendar.event("standup").unwrap().clone();
		if other_block {
			block.id = "other-block".into();
			block.start += chrono::Duration::hours(2);
			block.end += chrono::Duration::hours(2);
			state.calendar.add_event(block.clone());
		}
		let block = timeblocking::block_key(&block);
		let task = state.calendar.event_mut("task:example").unwrap();
		if calendar_task {
			task.id = task_id.into();
			task.calendar_id = "work".into();
		}
		task.title = "Plan pane task".into();
		task.details.task_data = Some(timeparagon::task_db::TaskData {
			id: 1,
			metadata: timeblocking::Metadata {
				block: Some(block),
				minutes: 20,
				..Default::default()
			},
		});
		let main_size = state.main_size;
		let _ = actions(app::update(&mut state, opening("standup")));
		if other_block {
			state.timeblocking.available_all = true;
			state.timeblocking.available_planned = true;
		}
		let editor = state.editor_window.unwrap();
		let plan_width = state.overlay_width();
		assert!(state.timeblocking.focus.is_none());
		let mut expected = vec![Pane::TimeBlock];
		if state.day_plan_active() {
			expected.insert(0, Pane::PlanCalendar);
		}
		assert_eq!(state.overlay_panes(), expected);

		// Click the same task title rendered in the planning pane.
		let title = state.calendar.event(task_id).unwrap().title.clone();
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(plan_width, 900.0),
			timeparagon::ui::editor_window(&state),
		);
		ui.click(title.as_str()).unwrap();
		let messages: Vec<_> = ui.into_messages().collect();
		assert!(
			messages.iter().any(|message| matches!(
				message,
				Message::Event(EventMessage::EventOpened(id)) if id == task_id
			)),
			"task title opens its details"
		);
		let result: Vec<_> = messages
			.into_iter()
			.flat_map(|message| actions(app::update(&mut state, message)))
			.collect();
		expected.push(Pane::Detail);
		assert_eq!(state.overlay_panes(), expected);
		assert_eq!(state.editor_window, Some(editor));
		assert_eq!(state.main_size, main_size);
		assert_eq!(state.timeblocking.block.as_deref(), Some("standup"));
		assert!(matches!(result.as_slice(), [Geometry::Resize(id, size)]
			if *id == editor && size.width == plan_width + state.config.views.detail_width()));

		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(state.overlay_width(), 900.0),
			timeparagon::ui::editor_window(&state),
		);
		let plan = ui.find("Planned Tasks").unwrap().bounds();
		let task = ui.find("Complete task").unwrap().bounds();
		assert!(plan.x + plan.width < task.x);
		assert_eq!(ui.find("Actions").is_ok(), state.day_plan_active());
		drop(ui);

		if screen == Screen::Calendar
			&& calendar_task
			&& let Ok(path) = std::env::var("PLAN_PANE_PREVIEW")
		{
			// A combined preview of the main window and its two editor panes.
			state.calendar.hour_height = 24.0;
			let mut preview: iced_test::Simulator<'_, Message> = iced_test::Simulator::with_size(
				iced_test::core::Settings::default(),
				Size::new(main_size.width + state.overlay_width(), 900.0),
				iced::widget::row![
					iced::widget::container(timeparagon::ui::view(&state)).width(main_size.width),
					iced::widget::container(timeparagon::ui::editor_window(&state))
						.width(state.overlay_width()),
				],
			);
			preview
				.snapshot(&iced::Theme::Light)
				.unwrap()
				.matches_image(path)
				.unwrap();
		}

		let _ = actions(app::update(
			&mut state,
			Message::Event(EventMessage::EventClosed),
		));
		assert_eq!(state.timeblocking.block.as_deref(), Some("standup"));
		assert!(state.calendar.open_event.is_none());
		expected.pop();
		assert_eq!(state.overlay_panes(), expected);
	}
}
