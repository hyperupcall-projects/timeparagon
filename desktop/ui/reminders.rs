//! The Reminders section and its alarm editor.

use iced::widget::{
	Space, button, column, container, mouse_area, rich_text, row, span, stack, text,
};
use iced::{Center, Element, Fill};

use super::layout::Metrics;
use super::settings::{choice, field, indent, switch};
use crate::app::{Message, State};
use crate::reminders::{Action, Category, Sound};

fn message(action: Action) -> Message {
	Message::Reminders(action)
}

pub fn settings_section<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let settings = &state.config.reminders;
	let mut body = column![
		crate::ui::controls::with_info(
			switch("Remind me of what is coming up", settings.enabled,
				|enabled| message(Action::Toggled(enabled)), metrics),
			"Reminders appear as desktop notifications and play at the alarm volume. T-0 is the start, bedtime, or departure time; T-10 is 10 minutes before and T+10 is 10 minutes after.",
			metrics.label(),
		),
		crate::ui::controls::with_info(
			switch("Use Google Calendar reminders for each event", settings.use_calendar_reminders,
				|enabled| message(Action::CalendarRemindersToggled(enabled)), metrics),
			"Events follow their Google Calendar reminder times when available; otherwise they use the Events alarms below. Calendar and per-event reminders use the first enabled alarm’s sound. Google Calendar’s own app may also notify you.",
			metrics.label(),
		),
	].spacing(metrics.spacing);
	if settings.enabled {
		for category in Category::ALL {
			body = body.push(category_block(state, category, metrics));
		}
	}
	body.into()
}

fn sound_choices(state: &State) -> Vec<Sound> {
	let mut sounds = Sound::builtin_choices();
	for category in Category::ALL {
		for alarm in &state.config.reminders.get(category).alarms {
			if !sounds.contains(&alarm.sound) {
				sounds.push(alarm.sound.clone());
			}
		}
	}
	if let Some(editor) = &state.reminders.editor {
		if !sounds.contains(&editor.alarm.sound) {
			sounds.push(editor.alarm.sound.clone());
		}
	}
	sounds
}

fn category_block<'a>(
	state: &'a State,
	category: Category,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let settings = state.config.reminders.get(category);
	let color = category.color(&state.config.calendar);
	let swatch = container(text(""))
		.width(12)
		.height(12)
		.style(move |_theme| container::Style {
			background: Some(color.into()),
			border: iced::Border {
				radius: 3.0.into(),
				..Default::default()
			},
			..Default::default()
		});
	let header = row![
		swatch,
		text(category.label()).size(metrics.label()).width(Fill),
		super::controls::toggler(settings.enabled)
			.on_toggle(move |enabled| message(Action::CategoryToggled(category, enabled))),
	]
	.spacing(8)
	.align_y(Center);
	let mut details = column![].spacing(metrics.spacing);
	let italic = iced::Font {
		style: iced::font::Style::Italic,
		..iced::Font::DEFAULT
	};
	for (index, alarm) in settings.alarms.iter().enumerate() {
		let summary = rich_text::<(), _, _, _>([
			span("At "),
			span(alarm.timing_label()).font(italic),
			span(", play "),
			span(alarm.sound.label()).font(italic),
		])
		.size(metrics.label())
		.width(Fill);
		details = details.push(
			row![
				summary,
				button(text("Edit").size(metrics.label()))
					.style(super::controls::secondary)
					.on_press(message(Action::Edit(category, index))),
				super::controls::toggler(alarm.enabled).on_toggle(move |enabled| message(
					Action::AlarmToggled(category, index, enabled)
				)),
			]
			.spacing(6)
			.align_y(Center),
		);
	}
	details = details.push(
		button(text("Add alarm").size(metrics.label()))
			.style(super::controls::secondary)
			.on_press(message(Action::Add(category))),
	);
	column![header, indent(details.into(), metrics)]
		.spacing(metrics.spacing)
		.into()
}

#[derive(Clone, Copy, PartialEq)]
struct Direction(i32);
impl std::fmt::Display for Direction {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(if self.0 > 0 { "Before" } else { "After" })
	}
}

pub fn editor_overlay<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(editor) = &state.reminders.editor else {
		return Space::new().into();
	};
	let reference = match editor.category {
		Category::Sleep => "bedtime",
		Category::Travel => "departure",
		_ => "start",
	};
	let mut body = column![
		switch(
			"Enabled",
			editor.alarm.enabled,
			|enabled| message(Action::Enabled(enabled)),
			metrics
		),
		choice(
			"Timing",
			vec![Direction(1), Direction(-1)],
			Some(Direction(editor.direction)),
			|direction| message(Action::Direction(direction.0)),
			metrics
		),
		field(
			"Minutes (0–60)",
			super::controls::text_input("0–60", &editor.minutes)
				.on_input(|value| message(Action::Minutes(value)))
				.size(metrics.label())
				.into(),
			metrics
		),
		text(format!("Relative to {reference}. 0 means at the time."))
			.size(metrics.label())
			.style(text::secondary),
		choice(
			"Sound",
			sound_choices(state),
			Some(editor.alarm.sound.clone()),
			|sound| message(Action::Sound(sound)),
			metrics
		),
		button(text("Test").size(metrics.label()))
			.style(super::controls::secondary)
			.on_press(message(Action::Test)),
	]
	.spacing(metrics.spacing)
	.width(Fill);
	if editor.valid_minutes().is_none() {
		body = body.push(
			text("Enter 0 to 60 minutes.")
				.size(metrics.label())
				.style(text::danger),
		);
	}
	let save_cancel = row![
		button(text("Cancel").size(metrics.label()))
			.style(super::controls::secondary)
			.on_press(message(Action::Close)),
		button(text("Save").size(metrics.label()))
			.style(super::controls::primary)
			.on_press_maybe(editor.valid_minutes().map(|_| message(Action::Save))),
	]
	.spacing(metrics.spacing)
	.align_y(Center);
	let delete = editor.index.map(|_| {
		button(text("Delete").size(metrics.label()))
			.style(super::controls::danger)
			.on_press(message(Action::Delete))
	});
	let actions: Element<'a, Message> = if metrics.size.width < 300.0 {
		let mut actions = column![].spacing(metrics.spacing);
		if let Some(delete) = delete {
			actions = actions.push(delete);
		}
		actions.push(save_cancel).into()
	} else {
		let mut actions = row![].spacing(metrics.spacing).align_y(Center);
		if let Some(delete) = delete {
			actions = actions.push(delete);
		}
		actions
			.push(Space::new().width(Fill))
			.push(save_cancel)
			.into()
	};
	let panel = column![
		text(format!("{} alarm", editor.category.label())).size(metrics.label() + 1.0),
		container(super::controls::scrollable(body).width(Fill))
			.max_height((metrics.size.height - 160.0).max(80.0)),
		actions,
	]
	.spacing(metrics.spacing)
	.width(Fill);
	let card = mouse_area(
		container(panel)
			.padding(metrics.padding)
			.width(Fill)
			.max_width(560)
			.style(super::controls::card_surface),
	)
	.on_press(Message::Ignored);
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill))
		.on_press(message(Action::Close));
	stack![
		dismiss,
		container(card)
			.padding(metrics.padding)
			.center_x(Fill)
			.center_y(Fill)
	]
	.into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{app, config::Config, theme::Catalog};
	use iced_test::{Simulator, core::Settings};
	use timeparagon_core::sounds::Tone;

	#[test]
	fn reminder_alarm_editor_adds_saves_cancels_and_deletes_at_both_widths() {
		for width in [180.0, 560.0] {
			let mut state = State::new(Config::default(), Catalog::built_in());
			let metrics = Metrics::of(iced::Size::new(width, 700.0));
			let mut ui = Simulator::with_size(
				Settings::default(),
				metrics.size,
				category_block(&state, Category::Tasks, &metrics),
			);
			ui.click("Add alarm").unwrap();
			let action = ui.into_messages().next().unwrap();
			let _ = app::update(&mut state, action);
			let _ = app::update(&mut state, message(Action::Direction(-1)));
			let _ = app::update(&mut state, message(Action::Minutes("60".into())));
			let _ = app::update(
				&mut state,
				message(Action::Sound(Sound::Tone { tone: Tone::Knock })),
			);
			let mut ui = Simulator::with_size(
				Settings::default(),
				metrics.size,
				editor_overlay(&state, &metrics),
			);
			ui.click("Save").unwrap();
			let action = ui.into_messages().next().unwrap();
			let _ = app::update(&mut state, action);
			assert!(state.reminders.editor.is_none());
			assert_eq!(state.config.reminders.tasks.alarms.len(), 2);
			assert_eq!(state.config.reminders.tasks.alarms[1].minutes_before, -60);
			assert_eq!(
				state.config.reminders.tasks.alarms[1].sound,
				Sound::Tone { tone: Tone::Knock }
			);
			let _ = app::update(&mut state, message(Action::Edit(Category::Tasks, 1)));
			let _ = app::update(&mut state, message(Action::Minutes("61".into())));
			let _ = app::update(&mut state, message(Action::Save));
			assert!(state.reminders.editor.is_some());
			let mut ui = Simulator::with_size(
				Settings::default(),
				metrics.size,
				editor_overlay(&state, &metrics),
			);
			ui.click("Cancel").unwrap();
			let action = ui.into_messages().next().unwrap();
			let _ = app::update(&mut state, action);
			assert_eq!(state.config.reminders.tasks.alarms[1].minutes_before, -60);
			let _ = app::update(
				&mut state,
				message(Action::AlarmToggled(Category::Tasks, 1, false)),
			);
			assert!(!state.config.reminders.tasks.alarms[1].enabled);
			let _ = app::update(&mut state, message(Action::Edit(Category::Tasks, 1)));
			let mut ui = Simulator::with_size(
				Settings::default(),
				metrics.size,
				editor_overlay(&state, &metrics),
			);
			ui.click("Delete").unwrap();
			let action = ui.into_messages().next().unwrap();
			let _ = app::update(&mut state, action);
			assert_eq!(state.config.reminders.tasks.alarms.len(), 1);
		}
	}
}
