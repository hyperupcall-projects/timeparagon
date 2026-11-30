use iced::advanced::{renderer::Headless, widget::operation::focusable};
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::{Id, text_editor};
use iced::{Event, Renderer, Size, mouse};
use iced_runtime::{UserInterface, user_interface};
use iced_test::Simulator;
use timeparagon::ui::controls;

fn key_press(key: impl Into<Key>, modifiers: Modifiers) -> Event {
	let key = key.into();
	Event::Keyboard(iced::keyboard::Event::KeyPressed {
		key: key.clone(),
		modified_key: key,
		physical_key: iced::keyboard::key::Physical::Unidentified(
			iced::keyboard::key::NativeCode::Unidentified,
		),
		location: iced::keyboard::Location::Standard,
		modifiers,
		repeat: false,
		text: None,
	})
}

fn editor_key(content: &mut text_editor::Content, key: Event, focused: bool) {
	let mut renderer = iced::futures::executor::block_on(Renderer::new(
		iced::Font::DEFAULT,
		iced::Pixels(16.0),
		Some("tiny-skia"),
	))
	.unwrap();
	let id = Id::unique();
	let mut ui = UserInterface::build(
		controls::text_editor(content)
			.id(id.clone())
			.on_action(|action| action),
		Size::new(400.0, 200.0),
		user_interface::Cache::default(),
		&mut renderer,
	);
	if focused {
		ui.operate(&renderer, &mut focusable::focus::<()>(id));
	}
	let mut actions = Vec::new();
	let (_, statuses) = ui.update(
		&[key],
		mouse::Cursor::Unavailable,
		&mut renderer,
		&mut iced::advanced::clipboard::Null,
		&mut actions,
	);
	assert_eq!(
		statuses,
		vec![if focused {
			iced::event::Status::Captured
		} else {
			iced::event::Status::Ignored
		}]
	);
	drop(ui);
	for action in actions {
		content.perform(action);
	}
}

fn position(line: usize, column: usize) -> text_editor::Position {
	text_editor::Position { line, column }
}

#[test]
fn ctrl_backspace_deletes_the_previous_word_in_multiline_editors() {
	for (text, caret, expected) in [
		("one two", position(0, 7), "one "),
		("one two three", position(0, 7), "one  three"),
		("one two", position(0, 5), "one wo"),
		("one café", position(0, 9), "one "),
		("one e\u{301}", position(0, 7), "one "),
		("one two   ", position(0, 10), "one "),
		("one, two", position(0, 8), "one, "),
		("one two\nthree four", position(1, 10), "one two\nthree "),
		("one two\nthree four", position(1, 0), "one twothree four"),
		("one two", position(0, 0), "one two"),
		("", position(0, 0), ""),
	] {
		let mut content = text_editor::Content::with_text(text);
		content.move_to(text_editor::Cursor {
			position: caret,
			selection: None,
		});
		editor_key(
			&mut content,
			key_press(Named::Backspace, Modifiers::CTRL),
			true,
		);
		assert_eq!(content.text(), expected, "{text:?} at {caret:?}");
	}
}

#[test]
fn ctrl_backspace_deletes_only_the_existing_selection_in_either_direction() {
	for (caret, anchor) in [
		(position(0, 6), position(0, 5)),
		(position(0, 5), position(0, 6)),
		(position(1, 2), position(0, 5)),
		(position(0, 5), position(1, 2)),
	] {
		let mut content = text_editor::Content::with_text("one two\nthree");
		content.move_to(text_editor::Cursor {
			position: caret,
			selection: Some(anchor),
		});
		let expected = if caret.line == anchor.line {
			"one to\nthree"
		} else {
			"one tree"
		};
		editor_key(
			&mut content,
			key_press(Named::Backspace, Modifiers::CTRL),
			true,
		);
		assert_eq!(content.text(), expected);
	}
}

#[test]
fn editor_shortcuts_require_focus_and_keep_default_bindings() {
	let mut content = text_editor::Content::with_text("one two");
	content.perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
	editor_key(
		&mut content,
		key_press(Named::Backspace, Modifiers::CTRL),
		false,
	);
	assert_eq!(content.text(), "one two");
	editor_key(
		&mut content,
		key_press(Named::Backspace, Modifiers::empty()),
		true,
	);
	assert_eq!(content.text(), "one tw");
	editor_key(
		&mut content,
		key_press(Key::Character("a".into()), Modifiers::CTRL),
		true,
	);
	assert_eq!(content.selection().as_deref(), Some("one tw"));
}

#[test]
fn ctrl_backspace_already_deletes_words_in_single_line_inputs() {
	let id = Id::unique();
	let mut ui: Simulator<'_, String> = Simulator::new(
		controls::text_input("Title", "one two")
			.id(id.clone())
			.on_input(|value| value),
	);
	ui.click(id).unwrap();
	ui.tap_key(Named::End);
	ui.simulate([
		Event::Keyboard(iced::keyboard::Event::ModifiersChanged(Modifiers::CTRL)),
		key_press(Named::Backspace, Modifiers::CTRL),
	]);
	assert_eq!(ui.into_messages().last().as_deref(), Some("one "));
}
