//! Inline description editor shared by task, event and habit details,
//! expanding from 2 to 6 lines with an attached "See more" popup when longer.
use super::layout::Metrics;
use crate::app::EventMessage;
use crate::app::{Message, State};
use iced::widget::{Space, button, column, container, mouse_area, row, stack, text, text_editor};
use iced::{Border, Color, Element, Fill, Theme};

const MIN_LINES: usize = 2;
const MAX_LINES: usize = 6;

/// How many visual lines `value` occupies at font `size` inside `available_width`.
pub fn visual_lines(value: &str, size: f32, available_width: f32) -> usize {
	let inner_width = (available_width - 20.0).max(80.0);
	let mut total = 0usize;
	for line in value.split('\n') {
		if line.is_empty() {
			total += 1;
		} else {
			let width = super::calendar::text_width_of(line, size);
			total += ((width / inner_width).ceil() as usize).max(1);
		}
	}
	total.max(1)
}

/// Inline description textarea under a "Description" label: at least 2 lines
/// high, growing up to 6 lines as the user types, and attaching a "See more"
/// button directly beneath the textarea when the text exceeds 6 lines.
pub fn inline_editor<'a>(
	id: &str,
	content: &'a text_editor::Content,
	value: &str,
	disabled: bool,
	metrics: &Metrics,
	on_action: impl Fn(text_editor::Action) -> Message + 'a,
) -> Element<'a, Message> {
	let size = metrics.label();
	let available_width = (metrics.size.width - metrics.padding * 2.0 - 24.0 - 16.0).max(120.0);
	let lines = visual_lines(value, size, available_width);
	let shown = lines.clamp(MIN_LINES, MAX_LINES);
	let height = shown as f32 * (size * 1.35) + 12.0;
	let overflows = lines > MAX_LINES;

	let mut editor = crate::ui::controls::text_editor(content)
		.placeholder("Add description")
		.size(size)
		.height(height);
	if !disabled {
		editor = editor.on_action(on_action);
	}

	let field: Element<'a, Message> = if overflows {
		let editor = editor.style(|theme: &Theme, status| {
			let mut style = crate::ui::controls::editor_style(theme, status);
			style.border = Border {
				color: Color::TRANSPARENT,
				width: 0.0,
				radius: iced::border::Radius {
					top_left: crate::ui::controls::RADIUS_CONTROL,
					top_right: crate::ui::controls::RADIUS_CONTROL,
					bottom_right: 0.0,
					bottom_left: 0.0,
				},
			};
			style
		});
		let see_more = button(text("See more").size(size - 1.0).center().width(Fill))
			.width(Fill)
			.padding([5, 8])
			.on_press(Message::Event(EventMessage::DescriptionOpen(id.to_owned())))
			.style(|theme: &Theme, status| {
				let palette = theme.extended_palette();
				let background = match status {
					button::Status::Hovered => palette.background.weak.color,
					button::Status::Pressed => palette.background.strong.color,
					_ => palette.background.weaker.color,
				};
				button::Style {
					background: Some(background.into()),
					text_color: palette.secondary.base.color,
					border: Border {
						color: Color::TRANSPARENT,
						width: 0.0,
						radius: iced::border::Radius {
							top_left: 0.0,
							top_right: 0.0,
							bottom_right: crate::ui::controls::RADIUS_CONTROL,
							bottom_left: crate::ui::controls::RADIUS_CONTROL,
						},
					},
					..button::Style::default()
				}
			});
		container(
			column![editor, iced::widget::rule::horizontal(1), see_more,]
				.spacing(0)
				.width(Fill),
		)
		.clip(true)
		.width(Fill)
		.style(|theme: &Theme| container::Style {
			background: Some(crate::ui::controls::card_color(theme).color.into()),
			border: Border {
				color: crate::ui::controls::edge_color(theme),
				width: 1.0,
				radius: crate::ui::controls::RADIUS_CONTROL.into(),
			},
			..Default::default()
		})
		.into()
	} else {
		editor.into()
	};

	let mut body = column![crate::ui::controls::field_label("Description", size), field,]
		.spacing(6)
		.width(Fill);
	if let Some(links) = super::links::for_editor(value, size) {
		body = body.push(container(links).id(iced::widget::Id::new("description-links")));
	}
	body.into()
}

pub fn overlay<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let mut description = column![
		text("Description").size(metrics.label() + 6.0),
		crate::ui::controls::text_editor(&state.description_editor)
			.placeholder("Add description")
			.on_action(|v0| Message::Event(EventMessage::DescriptionEdited(v0)))
			.size(metrics.label())
			.height((metrics.size.height - 180.0).clamp(80.0, 480.0)),
	]
	.spacing(12);
	if let Some(links) = super::links::for_editor(&state.description_editor.text(), metrics.label())
	{
		description = description.push(links);
	}
	let card = container(
		description.push(
			row![
				button("Save description").on_press(Message::Event(EventMessage::DescriptionSave)),
				button("Cancel")
					.on_press(Message::Event(EventMessage::DescriptionClose))
					.style(super::controls::secondary),
			]
			.spacing(8),
		),
	)
	.padding(16)
	.width(Fill)
	.max_width(640)
	.style(super::controls::surface);
	stack![
		mouse_area(
			container(Space::new())
				.width(Fill)
				.height(Fill)
				.style(|_| container::Style {
					background: Some(crate::ui::controls::SCRIM.into()),
					..Default::default()
				})
		)
		.on_press(Message::Event(EventMessage::DescriptionClose))
		.on_scroll(|_| Message::Ignored),
		container(
			mouse_area(card)
				.on_press(Message::Ignored)
				.on_scroll(|_| Message::Ignored)
		)
		.padding(16)
		.center_x(Fill)
		.center_y(Fill),
	]
	.into()
}

#[cfg(test)]
mod tests {
	use super::*;
	use iced::Size;

	#[test]
	fn description_links_open_the_full_http_or_https_url() {
		let metrics = Metrics::of(Size::new(360.0, 800.0));
		for url in [
			"http://example.com/notes",
			"https://example.com/notes?q=1&view=full#section",
		] {
			let value = format!("{url}.\nMore notes");
			let content = text_editor::Content::with_text(&value);
			let mut ui = iced_test::Simulator::with_size(
				iced_test::core::Settings::default(),
				Size::new(600.0, 300.0),
				inline_editor("item-id", &content, &value, false, &metrics, |_| {
					Message::Ignored
				}),
			);
			let links = ui
				.find(iced::widget::Id::new("description-links"))
				.unwrap()
				.bounds();
			ui.point_at(iced::Point::new(
				links.x + 10.0,
				links.y + links.height * 0.5,
			));
			ui.simulate(iced_test::simulator::click());
			assert!(ui.into_messages().any(|message| matches!(
				message,
				Message::OpenEventLink(target) if target == url
			)));
		}
	}

	#[test]
	fn see_more_appears_only_past_six_lines_and_opens_popup() {
		let metrics = Metrics::of(Size::new(360.0, 800.0));
		let short = "line 1\nline 2\nline 3";
		let short_content = text_editor::Content::with_text(short);
		let mut ui_short = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(360.0, 400.0),
			inline_editor("item-id", &short_content, short, false, &metrics, |_| {
				Message::Ignored
			}),
		);
		assert!(ui_short.find("Description").is_ok());
		assert!(ui_short.find("See more").is_err());

		let long = "1\n2\n3\n4\n5\n6\n7";
		let long_content = text_editor::Content::with_text(long);
		let mut ui_long = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			Size::new(360.0, 400.0),
			inline_editor("item-id", &long_content, long, false, &metrics, |_| {
				Message::Ignored
			}),
		);
		ui_long.click("See more").unwrap();
		assert!(ui_long.into_messages().any(|message| matches!(
			message,
			Message::Event(EventMessage::DescriptionOpen(id)) if id == "item-id"
		)));
	}
}
