//! More → About: the app's name, what it is for, who wrote it, its version
//! and where its source code lives.

use iced::widget::{column, container, row, text};
use iced::{Alignment, Element, Fill, Length};
use timeparagon_core::about;

use super::layout::Metrics;
use crate::app::Message;

/// Wide enough for the longest label, so the values line up.
const LABEL_WIDTH: f32 = 72.0;

pub fn view<'a>(metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let detail = |label: &'a str, value: Element<'a, Message>| -> Element<'a, Message> {
		row![
			text(label)
				.size(size)
				.style(text::secondary)
				.width(Length::Fixed(LABEL_WIDTH)),
			container(value).width(Fill),
		]
		.spacing(metrics.spacing)
		.align_y(Alignment::Start)
		.into()
	};
	let details = column![
		detail("Author", text(about::AUTHOR).size(size).into()),
		detail("Version", text(about::VERSION).size(size).into()),
		detail("GitHub", super::links::text(about::REPOSITORY, size)),
	]
	.spacing(8)
	.width(Fill);

	column![
		super::controls::page_heading(about::NAME, about::DESCRIPTION, None, metrics),
		container(details)
			.padding(8)
			.width(Fill)
			.style(super::controls::card_surface),
	]
	.spacing(metrics.spacing)
	.padding(metrics.padding)
	.width(Fill)
	.height(Fill)
	.into()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_page_shows_every_detail_and_links_to_github() {
		let metrics = Metrics::of(iced::Size::new(420.0, 600.0));
		let mut ui = iced_test::Simulator::with_size(
			iced_test::core::Settings::default(),
			iced::Size::new(420.0, 600.0),
			view(&metrics),
		);
		for wanted in [
			about::NAME,
			about::DESCRIPTION,
			about::AUTHOR,
			about::VERSION,
		] {
			assert!(ui.find(wanted).is_ok(), "{wanted} is missing");
		}
		// The address is rich text, which the simulator cannot find by its
		// words, so this clicks just right of its label instead.
		let label = ui.find("GitHub").expect("the GitHub label").bounds();
		ui.point_at(iced::Point::new(
			label.x + LABEL_WIDTH + metrics.spacing + 10.0,
			label.center_y(),
		));
		ui.simulate(iced_test::simulator::click());
		assert!(ui.into_messages().any(
			|message| matches!(message, Message::OpenEventLink(url) if url == about::REPOSITORY)
		));
	}
}
