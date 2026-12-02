//! Shared phone alarm settings in the desktop settings page.

use iced::widget::{
	Space, button, column, container, mouse_area, rich_text, row, span, stack, text,
};
use iced::{Center, Element, Fill};
use timeparagon_core::reminders::Sound;

use crate::app::{Message, State};
use crate::sleep_alarms::Action;

use super::layout::Metrics;
use super::settings::{choice, field, switch};

pub const INFO: &str = "Alarm settings sync to your phone, where the alarms ring. They follow your sleep schedule or current sleep target. Stopping a morning alarm records your wake-up time and cancels later alarms for that night. Each alarm uses its own volume, independent of the phone’s alarm volume. Choose phone sounds, audio files and test alarms on your phone.";

fn msg(action: Action) -> Message {
	Message::SleepAlarms(action)
}

pub fn settings_section<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let mut body = column![].spacing(metrics.spacing);
	let italic = iced::Font {
		style: iced::font::Style::Italic,
		..iced::Font::DEFAULT
	};
	for alarm in &state.config.sleep_alarms.alarms {
		let id = alarm.id;
		let mut spans = vec![
			span("At "),
			span(alarm.timing_label()).font(italic),
			span(", play "),
			span(alarm.sound.label()).font(italic),
		];
		if !alarm.enabled {
			spans.push(span(" · Off"));
		}
		body = body.push(
			row![
				rich_text::<(), _, _, _>(spans)
					.size(metrics.label())
					.width(Fill),
				button(text("Edit").size(metrics.label()))
					.style(super::controls::secondary)
					.on_press(msg(Action::Edit(id))),
			]
			.spacing(metrics.spacing)
			.align_y(Center),
		);
	}
	body.push(
		button(text("Add sleep alarm").size(metrics.label()))
			.style(super::controls::primary)
			.on_press(msg(Action::Add)),
	)
	.into()
}

#[derive(Clone, Copy, PartialEq)]
struct Direction(i32);

impl std::fmt::Display for Direction {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(match self.0 {
			-1 => "Minutes before",
			1 => "Minutes after",
			_ => "On wake up",
		})
	}
}

pub fn editor_overlay<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(editor) = &state.sleep_alarm_editor else {
		return Space::new().into();
	};
	let Some(alarm) = state
		.config
		.sleep_alarms
		.alarms
		.iter()
		.find(|alarm| alarm.id == editor.id)
	else {
		return Space::new().into();
	};
	let mut sounds = Sound::builtin_choices();
	if !sounds.contains(&alarm.sound) {
		sounds.push(alarm.sound.clone());
	}
	let mut body = column![
		switch(
			"Enabled",
			alarm.enabled,
			|enabled| msg(Action::Enabled(enabled)),
			metrics
		),
		choice(
			"Relative to wake up",
			vec![Direction(-1), Direction(0), Direction(1)],
			Some(Direction(alarm.offset_minutes.signum())),
			|direction| msg(Action::Direction(direction.0)),
			metrics
		),
	]
	.spacing(metrics.spacing)
	.width(Fill);
	if alarm.offset_minutes != 0 {
		body = body.push(field(
			"Minutes from wake up",
			super::controls::text_input("1–1440", &editor.minutes)
				.on_input(|value| msg(Action::Minutes(value)))
				.size(metrics.label())
				.into(),
			metrics,
		));
		if !editor
			.minutes
			.parse::<u32>()
			.is_ok_and(|minutes| (1..=1440).contains(&minutes))
		{
			body = body.push(
				text("Enter 1 to 1440 minutes.")
					.size(metrics.label())
					.style(text::danger),
			);
		}
	}
	body = body
		.push(choice(
			"Sound",
			sounds,
			Some(alarm.sound.clone()),
			|sound| msg(Action::Sound(sound)),
			metrics,
		))
		.push(field(
			format!("Volume · {}%", alarm.volume),
			super::controls::slider(0..=100_u8, alarm.volume.min(100), |volume| msg(Action::Volume(volume))).into(),
			metrics,
		))
		.push(
			text("Alarms ring on your phone after settings sync. Choose phone sounds, audio files and test alarms there.")
				.size(metrics.label())
				.style(text::secondary),
		);
	let id = alarm.id;
	let chrome = metrics.icon_button() * 4.0 + metrics.spacing * 3.0 + metrics.padding * 4.0 + 10.0;
	let panel = column![
		text("Sleep alarm").size(metrics.label() + 1.0),
		container(super::controls::scrollable(body).width(Fill))
			.max_height((metrics.size.height - chrome).max(80.0)),
		row![
			button(text("Delete").size(metrics.label()))
				.style(super::controls::danger)
				.on_press(msg(Action::Delete(id))),
			Space::new().width(Fill),
			button(text("Done").size(metrics.label()))
				.style(super::controls::primary)
				.on_press(msg(Action::Close)),
		]
		.spacing(metrics.spacing)
		.align_y(Center),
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
	let dismiss =
		mouse_area(container(Space::new()).width(Fill).height(Fill)).on_press(msg(Action::Close));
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

	#[test]
	fn desktop_sleep_alarm_controls_work_in_narrow_and_wide_panels() {
		for width in [180.0, 560.0] {
			let mut state = State::new(Config::default(), Catalog::built_in());
			let metrics = Metrics::of(iced::Size::new(width, 700.0));
			let mut ui = Simulator::with_size(
				Settings::default(),
				metrics.size,
				settings_section(&state, &metrics),
			);
			ui.click("Add sleep alarm").unwrap();
			let add = ui.into_messages().next().unwrap();
			assert!(matches!(add, Message::SleepAlarms(Action::Add)));
			let _ = app::update(&mut state, add);
			let id = state.config.sleep_alarms.alarms[0].id;
			let _ = app::update(&mut state, msg(Action::Direction(-1)));
			let _ = app::update(&mut state, msg(Action::Minutes("20".into())));
			let _ = app::update(&mut state, msg(Action::Volume(25)));
			let _ = app::update(&mut state, msg(Action::Enabled(false)));
			let mut ui = Simulator::with_size(
				Settings::default(),
				metrics.size,
				editor_overlay(&state, &metrics),
			);
			ui.click("Done").unwrap();
			let action = ui.into_messages().next().unwrap();
			let _ = app::update(&mut state, action);
			assert!(state.sleep_alarm_editor.is_none());
			assert_eq!(state.config.sleep_alarms.alarms[0].offset_minutes, -20);
			assert_eq!(state.config.sleep_alarms.alarms[0].volume, 25);
			assert!(!state.config.sleep_alarms.alarms[0].enabled);
			let mut ui = Simulator::with_size(
				Settings::default(),
				metrics.size,
				settings_section(&state, &metrics),
			);
			ui.click("Edit").unwrap();
			let action = ui.into_messages().next().unwrap();
			let _ = app::update(&mut state, action);
			assert_eq!(state.sleep_alarm_editor.as_ref().unwrap().id, id);
			let mut ui = Simulator::with_size(
				Settings::default(),
				metrics.size,
				editor_overlay(&state, &metrics),
			);
			ui.click("Delete").unwrap();
			let action = ui.into_messages().next().unwrap();
			let _ = app::update(&mut state, action);
			assert!(state.config.sleep_alarms.alarms.is_empty());
		}
	}

	#[test]
	fn desktop_sleep_alarm_settings_can_be_read_and_edited_by_the_phone() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		let mut state = State::new(Config::default(), Catalog::built_in());
		let _ = app::update(&mut state, msg(Action::Add));
		let _ = app::update(&mut state, msg(Action::Direction(1)));
		let _ = app::update(&mut state, msg(Action::Minutes("15".into())));
		let _ = app::update(&mut state, msg(Action::Volume(40)));
		timeparagon_core::settings::save(&path, &Config::default(), &state.config).unwrap();
		let phone =
			timeparagon_core::settings::load::<timeparagon_core::config::Config>(&path, |_| {})
				.unwrap()
				.value;
		assert_eq!(phone.sleep_alarms, state.config.sleep_alarms);
		timeparagon_core::settings::update(
			&path,
			|phone: &mut timeparagon_core::config::Config| {
				phone.sleep_alarms.alarms[0].enabled = false
			},
		)
		.unwrap();
		let desktop = timeparagon_core::settings::load::<Config>(&path, |_| {})
			.unwrap()
			.value;
		assert!(!desktop.sleep_alarms.alarms[0].enabled);
		assert_eq!(desktop.sleep_alarms.alarms[0].offset_minutes, 15);
		assert_eq!(
			desktop.sleep_alarms.alarms[0].sound.label(),
			"Mobile device default"
		);
	}
}
