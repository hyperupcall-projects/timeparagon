//! Calendar selection and multiline forms exercised through the real widget tree.
use iced::{Size, widget::text_editor};
use iced_test::{Simulator, core::Settings};
use timeparagon::app::{EventDraftMessage, EventEditMessage, EventMessage};
use timeparagon::{
	app::{self, Message, State},
	ui,
};

fn state() -> State {
	State::blank()
}

#[test]
fn task_dates_open_calendar_and_day_buttons_select_real_dates() {
	for width in [200.0, 320.0, 720.0] {
		let mut state = state();
		let _ = app::update(
			&mut state,
			Message::Inbox(timeparagon::inbox::Action::NewTask),
		);
		let mut form: Simulator<'_, Message> = Simulator::with_size(
			Settings::default(),
			Size::new(width, 700.0),
			ui::view(&state),
		);
		form.click("Choose date").unwrap();
		let open = form
			.into_messages()
			.find(|m| matches!(m, Message::Picker(_)))
			.unwrap();
		let _ = app::update(&mut state, open);
		let mut calendar = Simulator::with_size(
			Settings::default(),
			Size::new(width, 700.0),
			ui::view(&state),
		);
		calendar.click("15").unwrap();
		assert!(calendar.into_messages().any(|m| matches!(m,Message::Picker(ui::controls::Action::Select(day)) if chrono::Datelike::day(&day)==15)));
	}
}

#[test]
fn multiline_descriptions_survive_editing_a_new_habit() {
	let mut state = state();
	let now = chrono::Local::now();
	state.calendar.draft = Some(timeparagon::calendar::Draft::new(
		"calendar".into(),
		now,
		now + chrono::Duration::hours(1),
	));
	let _ = app::update(
		&mut state,
		Message::EventDraft(EventDraftMessage::EventDraftKindSelected(
			timeparagon::calendar::DraftKind::Habit,
		)),
	);
	let _ = app::update(
		&mut state,
		Message::EventEdit(EventEditMessage::EventEditDescriptionChanged(
			"First line\nSecond line".into(),
		)),
	);
	assert_eq!(
		state.form_editors.event_edit.text(),
		"First line\nSecond line"
	);
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::FormEdited(
			timeparagon::app::FormField::EventEdit,
			text_editor::Action::Edit(text_editor::Edit::Insert('!')),
		)),
	);
	let expected = state.form_editors.event_edit.text();
	assert!(expected.contains('\n'));
	assert_eq!(
		state.calendar.edit_draft.as_ref().unwrap().description,
		expected
	);
	let id = state.calendar.open_event.clone().unwrap();
	let _ = app::update(
		&mut state,
		Message::Event(EventMessage::DescriptionOpen(id)),
	);
	assert_eq!(state.description_editor.text(), expected);
}

#[test]
fn clock_field_opens_the_dial_in_each_time_format() {
	use timeparagon::calendar::time_format::TimeFormat;
	for (format, caption) in [
		(TimeFormat::TwentyFourHour, "13:47"),
		(TimeFormat::TwelveHour, "1:47 PM"),
		(TimeFormat::Compact, "1:47 p"),
	] {
		let control = ui::controls::clock(
			format,
			"13:47",
			"test:time".into(),
			None,
			true,
			13.0,
			|value| Message::EventEdit(EventEditMessage::EventEditStartChanged(value)),
		);
		let mut form: Simulator<'_, Message> =
			Simulator::with_size(Settings::default(), Size::new(320.0, 700.0), control);
		form.click(caption).unwrap();
		assert!(form.into_messages().any(|message| matches!(message,
			Message::Picker(ui::controls::Action::Clock(Some(key))) if key == "test:time"
		)));
	}
}

#[test]
fn clock_period_keeps_noon_midnight_and_minutes() {
	use timeparagon::calendar::time_format::TimeFormat;
	for format in TimeFormat::ALL {
		for (value, period, expected) in [
			("14:47", "Day", "02:47"),
			("12:47", "Day", "00:47"),
			("00:47", "Night", "12:47"),
		] {
			let control = ui::controls::clock(
				format,
				value,
				"test:time".into(),
				Some(false),
				true,
				13.0,
				|value| Message::EventEdit(EventEditMessage::EventEditStartChanged(value)),
			);
			let mut form: Simulator<'_, Message> =
				Simulator::with_size(Settings::default(), Size::new(320.0, 700.0), control);
			form.click(period).unwrap();
			assert!(
				form.into_messages().any(|message| matches!(message,
					Message::EventEdit(EventEditMessage::EventEditStartChanged(actual)) if actual == expected
				)),
				"{value} -> {expected}"
			);
		}
	}
}

#[test]
fn clock_minute_readout_changes_the_dial_and_escape_dismisses_it() {
	let control = ui::controls::clock(
		timeparagon::calendar::time_format::TimeFormat::Compact,
		"13:47",
		"test:time".into(),
		Some(false),
		true,
		13.0,
		|value| Message::EventEdit(EventEditMessage::EventEditStartChanged(value)),
	);
	let mut form: Simulator<'_, Message> =
		Simulator::with_size(Settings::default(), Size::new(320.0, 700.0), control);
	form.click("47").unwrap();
	form.tap_key(iced::keyboard::key::Named::Escape);
	let messages: Vec<_> = form.into_messages().collect();
	assert!(messages.iter().any(|message| matches!(
		message,
		Message::Picker(ui::controls::Action::ClockMinutes(true))
	)));
	assert!(
		messages
			.iter()
			.any(|message| matches!(message, Message::Picker(ui::controls::Action::Clock(None))))
	);
}

#[test]
fn disabled_clock_cannot_open_or_change_time() {
	let control = ui::controls::clock(
		timeparagon::calendar::time_format::TimeFormat::Compact,
		"13:47",
		"test:time".into(),
		Some(false),
		false,
		13.0,
		|value| Message::EventEdit(EventEditMessage::EventEditStartChanged(value)),
	);
	let mut form: Simulator<'_, Message> =
		Simulator::with_size(Settings::default(), Size::new(320.0, 700.0), control);
	assert!(form.find("Day").is_err());
	form.click("1:47 p").unwrap();
	assert_eq!(form.into_messages().count(), 0);
}

#[test]
fn date_picker_time_opens_a_clock_and_keeps_the_selected_time() {
	use chrono::{NaiveDate, NaiveTime};
	use ui::controls::{Action, Picker};

	for width in [240.0, 420.0] {
		let mut state = state();
		let day = NaiveDate::from_ymd_opt(2030, 11, 4).unwrap();
		state.picker = Some(Picker {
			value: day.to_string(),
			month: day,
			focus: day,
			change: std::sync::Arc::new(|_| Message::Ignored),
			optional: true,
			with_time: true,
			time: NaiveTime::from_hms_opt(9, 47, 0),
		});
		let mut form = Simulator::with_size(
			Settings::default(),
			Size::new(width, 800.0),
			ui::view(&state),
		);
		form.click("09:47").unwrap();
		for message in form.into_messages() {
			let _ = app::update(&mut state, message);
		}
		assert_eq!(state.clock_open.as_deref(), Some("date-picker:time"));
		let mut form = Simulator::with_size(
			Settings::default(),
			Size::new(width, 800.0),
			ui::view(&state),
		);
		form.click("Night").unwrap();
		for message in form.into_messages() {
			let _ = app::update(&mut state, message);
		}
		assert_eq!(
			state.picker.as_ref().unwrap().time,
			NaiveTime::from_hms_opt(21, 47, 0)
		);
		let _ = app::update(&mut state, Message::Picker(Action::ToggleTime));
		assert!(state.picker.as_ref().unwrap().time.is_none());
		assert!(state.clock_open.is_none());
	}
}
