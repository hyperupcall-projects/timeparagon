//! Official Google Calendar color palettes.
//!
//! These IDs and hex values are what the Calendar colors endpoint returns.
//! Hard-coding them means the day view still looks like Google Calendar when
//! we have not fetched the palette yet, and it keeps event chips stable if
//! that request fails.

use iced_core::Color;

use crate::hex;

/// The red Google Calendar uses for the current-time needle.
pub const NEEDLE: Color = Color {
	r: 0xEA as f32 / 255.0,
	g: 0x43 as f32 / 255.0,
	b: 0x35 as f32 / 255.0,
	a: 1.0,
};

/// The purple of an alarm's needle, picked to read apart from the red of the
/// current-time needle even where the two sit close together.
pub const ALARM: Color = Color {
	r: 0x8E as f32 / 255.0,
	g: 0x44 as f32 / 255.0,
	b: 0xC9 as f32 / 255.0,
	a: 1.0,
};

/// The gray of a travel box, which has to read apart from every event color.
pub const TRAVEL: Color = Color {
	r: 0x70 as f32 / 255.0,
	g: 0x75 as f32 / 255.0,
	b: 0x7A as f32 / 255.0,
	a: 1.0,
};

/// An alarm needle that cannot be set, because its time has passed.
pub const ALARM_REFUSED: Color = Color {
	r: 0x9A as f32 / 255.0,
	g: 0x8F as f32 / 255.0,
	b: 0xA6 as f32 / 255.0,
	a: 1.0,
};

/// Hour-grid lines, matching the light Google Calendar day view.
pub const GRID_LINE: Color = Color {
	r: 0xDA as f32 / 255.0,
	g: 0xDC as f32 / 255.0,
	b: 0xE0 as f32 / 255.0,
	a: 1.0,
};

/// Hour labels in the gutter.
pub const GUTTER_TEXT: Color = Color {
	r: 0x70 as f32 / 255.0,
	g: 0x75 as f32 / 255.0,
	b: 0x7A as f32 / 255.0,
	a: 1.0,
};

/// Google's task blue. Calendar paints every Google Tasks chip, and every
/// task list before it is given a color of its own, with this.
pub const TASK: Color = Color {
	r: 0x54 as f32 / 255.0,
	g: 0x84 as f32 / 255.0,
	b: 0xED as f32 / 255.0,
	a: 1.0,
};

/// The default color of a time-block event on the app's TimeParagon calendar.
/// Banana, so blocks read apart from the blue of a scheduled task before the
/// user picks colors of their own.
pub const TIME_BLOCK: Color = Color {
	r: 0xFB as f32 / 255.0,
	g: 0xD7 as f32 / 255.0,
	b: 0x5B as f32 / 255.0,
	a: 1.0,
};

/// The Google event `colorId` for `color`, when it is one of the palette
/// colors. The settings pickers only offer palette colors, so a chosen color
/// always maps back to the id Google needs for an event.
pub fn event_id(color: Color) -> Option<&'static str> {
	EVENT
		.iter()
		.find(|(_, hex)| hex::parse(hex).ok() == Some(color))
		.map(|(id, _)| *id)
}

/// The default color of a habit event on the app's TimeParagon calendar. Grape,
/// so recurring habits read apart from banana time blocks and blue tasks.
pub const HABIT: Color = Color {
	r: 0xDB as f32 / 255.0,
	g: 0xAD as f32 / 255.0,
	b: 0xFF as f32 / 255.0,
	a: 1.0,
};

/// Fallback when a calendar has no color of its own.
pub const DEFAULT_EVENT: Color = Color {
	r: 0x03 as f32 / 255.0,
	g: 0x87 as f32 / 255.0,
	b: 0xCD as f32 / 255.0,
	a: 1.0,
};

/// Event `colorId` values from the Google Calendar colors API.
const EVENT: &[(&str, &str)] = &[
	("1", "#A4BDFC"),  // Lavender
	("2", "#7AE7BF"),  // Sage
	("3", "#DBADFF"),  // Grape
	("4", "#FF887C"),  // Flamingo
	("5", "#FBD75B"),  // Banana
	("6", "#FFB878"),  // Tangerine
	("7", "#46D6DB"),  // Peacock
	("8", "#E1E1E1"),  // Graphite
	("9", "#5484ED"),  // Blueberry
	("10", "#51B749"), // Basil
	("11", "#DC2127"), // Tomato
];

/// Calendar `colorId` values from the same endpoint.
const CALENDAR: &[(&str, &str)] = &[
	("1", "#AC725E"),
	("2", "#D06B64"),
	("3", "#F83A22"),
	("4", "#FA573C"),
	("5", "#FF7537"),
	("6", "#FFAD46"),
	("7", "#42D692"),
	("8", "#16A765"),
	("9", "#7BD148"),
	("10", "#B3DC6C"),
	("11", "#FBE983"),
	("12", "#FAD165"),
	("13", "#92E1C0"),
	("14", "#9FE1E7"),
	("15", "#9FC6E7"),
	("16", "#4986E7"),
	("17", "#9A9CFF"),
	("18", "#B99AFF"),
	("19", "#C2C2C2"),
	("20", "#CABDBF"),
	("21", "#CCA6AC"),
	("22", "#F691B2"),
	("23", "#CD74E6"),
	("24", "#A47AE2"),
];

/// Google's name for an event `colorId`, as Google Calendar shows it.
pub fn event_name(id: &str) -> Option<&'static str> {
	Some(match id {
		"1" => "Lavender",
		"2" => "Sage",
		"3" => "Grape",
		"4" => "Flamingo",
		"5" => "Banana",
		"6" => "Tangerine",
		"7" => "Peacock",
		"8" => "Graphite",
		"9" => "Blueberry",
		"10" => "Basil",
		"11" => "Tomato",
		_ => return None,
	})
}

pub fn event(id: &str) -> Option<Color> {
	lookup(EVENT, id)
}

pub fn calendar(id: &str) -> Option<Color> {
	lookup(CALENDAR, id)
}

/// The colors offered when customizing a Google Tasks list, in the same order
/// as Google Calendar's event palette.
pub fn palette() -> Vec<Color> {
	EVENT
		.iter()
		.filter_map(|(_, hex)| hex::parse(hex).ok())
		.collect()
}

/// All colors offered for regular calendars.
pub fn calendar_palette() -> Vec<Color> {
	CALENDAR
		.iter()
		.filter_map(|(_, hex)| hex::parse(hex).ok())
		.collect()
}

/// Picks a readable label color for a Google Calendar chip.
///
/// Google itself uses near-black on the pastel event colors and white on the
/// few dark ones (Tomato, the deep calendar reds). Luminance is enough to
/// match that split without shipping a second palette.
pub fn on_color(background: Color) -> Color {
	let luminance = 0.2126 * background.r + 0.7152 * background.g + 0.0722 * background.b;

	if luminance > 0.55 {
		Color::from_rgb8(0x1F, 0x1F, 0x1F)
	} else {
		Color::WHITE
	}
}

fn lookup(table: &[(&str, &str)], id: &str) -> Option<Color> {
	table
		.iter()
		.find(|(key, _)| *key == id)
		.and_then(|(_, hex)| hex::parse(hex).ok())
}

/// A palette ID or an opaque custom RGB color.
pub fn resolve(value: &str) -> Option<Color> {
	event(value).or_else(|| crate::hex::parse(value).ok())
}

/// Validate picker input before starting a write. Empty means calendar default.
pub fn selection(input: &str) -> Result<Option<String>, String> {
	let input = input.trim();
	if input.is_empty() {
		return Ok(None);
	}
	if event(input).is_some() {
		return Ok(Some(input.to_owned()));
	}
	if !input.starts_with('#') || !matches!(input.len(), 4 | 7) {
		return Err("Choose a Google color or enter a hex color such as #336699".into());
	}
	let color = crate::hex::parse(input).map_err(|e| e.to_string())?;
	Ok(Some(crate::hex::HexColor(color).to_string()))
}

/// Add an explicit choice to a Calendar body; None leaves existing colors alone.
pub(crate) fn write(body: &mut serde_json::Value, choice: Option<&str>) {
	if let Some(choice) = choice {
		body["colorId"] = choice.into();
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_eleven_event_colors_match_google() {
		assert_eq!(event("1"), Some(hex::parse("#A4BDFC").unwrap()));
		assert_eq!(event("11"), Some(hex::parse("#DC2127").unwrap()));
		assert_eq!(event("99"), None);
	}

	#[test]
	fn every_event_color_has_a_name() {
		for (id, _) in EVENT {
			assert!(event_name(id).is_some(), "{id}");
		}
		assert_eq!(event_name("4"), Some("Flamingo"));
		assert_eq!(event_name("99"), None);
	}

	#[test]
	fn tomato_gets_white_text_and_sage_gets_dark_text() {
		let tomato = event("11").unwrap();
		let sage = event("2").unwrap();

		assert_eq!(on_color(tomato), Color::WHITE);
		assert_ne!(on_color(sage), Color::WHITE);
	}

	#[test]
	fn the_needle_is_google_red() {
		assert_eq!(NEEDLE, hex::parse("#EA4335").unwrap());
	}

	#[test]
	fn the_kind_defaults_map_to_google_event_ids() {
		assert_eq!(event_id(TIME_BLOCK), Some("5"));
		assert_eq!(event_id(TASK), Some("9"));
		assert_eq!(event_id(Color::from_rgb8(1, 2, 3)), None);
	}
}
