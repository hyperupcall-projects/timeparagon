//! Headless tests for routine navigation, starting a flow, and resuming it.

use iced::Size;
use iced_test::core::Settings;
use iced_test::{Error, Simulator};

use timeparagon::app::{self, Message, NavigationMessage, Screen, State};
use timeparagon::routines::{Action, Routine};

fn render(state: &State, size: Size) -> Simulator<'_, Message> {
	Simulator::with_size(
		Settings::default(),
		size,
		app::view(state, iced::window::Id::unique()),
	)
}

fn routines() -> State {
	let mut state = State::blank();
	let _ = app::update(
		&mut state,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Routines)),
	);
	state
}

#[test]
fn the_routines_item_in_more_opens_the_overview() -> Result<(), Error> {
	let mut state = State::blank();
	let mut ui = render(&state, Size::new(420.0, 700.0));
	let _ = ui.click(iced::widget::Id::new("nav-more"))?;
	for message in ui.into_messages() {
		let _ = app::update(&mut state, message);
	}
	let mut ui = render(&state, Size::new(420.0, 700.0));
	let _ = ui.click("Routines")?;
	assert!(ui.into_messages().any(|message| matches!(
		message,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Routines))
	)));

	let state = routines();
	assert_eq!(state.screen, Screen::Routines);
	Ok(())
}

#[test]
fn starting_a_routine_from_the_overview_opens_its_first_step() -> Result<(), Error> {
	let mut state = routines();
	let mut ui = render(&state, Size::new(420.0, 1400.0));
	let _ = ui.click("Start")?;
	let messages: Vec<Message> = ui.into_messages().collect();
	let start = messages
		.into_iter()
		.find(|message| matches!(message, Message::Routines(Action::Start(_))))
		.expect("Start sends a routine on its way");
	let _ = app::update(&mut state, start);
	let flow = state.routines.flow.as_ref().expect("a routine is open");
	assert_eq!(flow.step, 0);
	Ok(())
}

#[test]
fn leaving_a_routine_keeps_it_to_continue() -> Result<(), Error> {
	let mut state = routines();
	let _ = app::update(
		&mut state,
		Message::Routines(Action::Start(Routine::WeeklyPlan)),
	);
	let _ = app::update(&mut state, Message::Routines(Action::Next));
	let mut ui = render(&state, Size::new(420.0, 700.0));
	let _ = ui.click("‹ Routines")?;
	for message in ui.into_messages().collect::<Vec<_>>() {
		let _ = app::update(&mut state, message);
	}
	assert!(state.routines.flow.is_none());
	let mut ui = render(&state, Size::new(420.0, 1400.0));
	assert!(ui.find("Continue").is_ok());
	Ok(())
}
