//! When an item starts and ends, as the desktop editors show it: a rail from
//! a filled dot to a hollow one, each end's label, day and time beside its
//! dot, and the length between them.
//!
//! Days and times are chosen with Android's own pickers. Each chip shows its
//! value in the app's words, and a native date or time input lies invisibly
//! over it, so a tap opens the system dialog.

use chrono::{Datelike, NaiveDate, NaiveTime, Timelike};
use dioxus::prelude::*;
use timeparagon_core::calendar::{self, all_day::Mode, span, time_format::TimeFormat};

/// "Nov 30", with the year only when it is not this one.
pub fn day_caption(day: NaiveDate) -> String {
	let label = calendar::month_day_label(day);
	if day.year() == timeparagon_core::clock::now().year() {
		label
	} else {
		format!("{label}, {}", day.year())
	}
}

/// "10:00 AM", "10:00 a" or "10:00": always with minutes, so a start and an
/// end read alike.
pub fn clock_caption(time: NaiveTime, format: TimeFormat) -> String {
	if format.is_24_hour() {
		return time.format("%H:%M").to_string();
	}
	let period = match (format.is_compact(), time.hour() >= 12) {
		(true, false) => "a",
		(true, true) => "p",
		(false, false) => "AM",
		(false, true) => "PM",
	};
	format!(
		"{}:{:02} {period}",
		(time.hour() + 11) % 12 + 1,
		time.minute()
	)
}

/// `start` and, when the span has one, its `length` and `end`. `all_day`
/// sits above them, in line with the days.
#[component]
pub fn TimeSpan(
	start_label: &'static str,
	start: Element,
	end_label: Option<&'static str>,
	end: Option<Element>,
	length: Option<Element>,
	all_day: Option<Element>,
) -> Element {
	// Labels share a column so the days line up.
	let width = [Some(start_label), end_label]
		.into_iter()
		.flatten()
		.map(|label| label.chars().count())
		.max()
		.unwrap_or(0) as f32
		* 0.62;
	let label_style = format!("width: {width:.2}em;");
	// What is not an end lines up with the days.
	let indent_style = format!("padding-left: calc({width:.2}em + 8px);");
	let end = end_label.zip(end);
	let start_rail = if end.is_some() {
		"span-rail span-start span-joined"
	} else {
		"span-rail span-start"
	};

	rsx! {
		div { class: "time-span",
			if let Some(all_day) = all_day {
				div { class: "span-line",
					span { class: "span-rail" }
					div { class: "span-content", style: "{indent_style}", {all_day} }
				}
			}
			div { class: "span-line",
				span { class: start_rail }
				div { class: "span-content span-point",
					span { class: "span-label", style: "{label_style}", "{start_label}" }
					div { class: "span-fields", {start} }
				}
			}
			if let Some(length) = length {
				div { class: "span-line",
					span { class: "span-rail span-through" }
					div { class: "span-content", style: "{indent_style}", {length} }
				}
			}
			if let Some((label, end)) = end {
				div { class: "span-line",
					span { class: "span-rail span-end" }
					div { class: "span-content span-point",
						span { class: "span-label", style: "{label_style}", "{label}" }
						div { class: "span-fields", {end} }
					}
				}
			}
		}
	}
}

/// A day, shown as "Nov 30" and chosen with the system date picker. An
/// empty `value` reads "Choose date".
#[component]
pub fn DateChip(
	value: String,
	label: &'static str,
	disabled: bool,
	on_change: EventHandler<String>,
) -> Element {
	let caption = calendar::deadline::parse_date(value.trim())
		.ok()
		.map(day_caption)
		.unwrap_or_else(|| "Choose date".to_owned());
	rsx! {
		div { class: if disabled { "span-chip disabled" } else { "span-chip" },
			CalendarIcon {}
			span { class: "span-chip-text", "{caption}" }
			input {
				class: "span-native",
				r#type: "date",
				aria_label: label,
				disabled,
				value: "{value}",
				onchange: move |event| on_change.call(event.value()),
			}
		}
	}
}

/// A clock time, shown in the time format from Settings and chosen with the
/// system time picker. `value` is `HH:MM`.
#[component]
pub fn TimeChip(
	value: String,
	label: &'static str,
	format: TimeFormat,
	disabled: bool,
	on_change: EventHandler<String>,
) -> Element {
	let caption = NaiveTime::parse_from_str(value.trim(), "%H:%M")
		.map(|time| clock_caption(time, format))
		.unwrap_or_else(|_| "Set time".to_owned());
	rsx! {
		div { class: if disabled { "span-chip disabled" } else { "span-chip" },
			span { class: "span-chip-text", "{caption}" }
			input {
				class: "span-native",
				r#type: "time",
				aria_label: label,
				disabled,
				value: "{value}",
				onchange: move |event| on_change.call(event.value()),
			}
		}
	}
}

/// The `− 40 min +` stepper. `on_change` gets the new length in minutes,
/// which never goes past `longest`.
#[component]
pub fn Length(
	minutes: i64,
	longest: Option<i64>,
	disabled: bool,
	on_change: EventHandler<i64>,
) -> Element {
	let shorter = (!disabled && span::can_shorten(minutes)).then(|| span::step(minutes, false));
	let longer = Some(span::step(minutes, true))
		.filter(|&next| !disabled && longest.is_none_or(|longest| next <= longest));
	let label = span::label(minutes);
	rsx! {
		div { class: "span-length", role: "group", aria_label: "Length",
			button {
				class: "span-step",
				r#type: "button",
				aria_label: "Shorter",
				disabled: shorter.is_none(),
				onclick: move |_| {
					if let Some(minutes) = shorter {
						on_change.call(minutes);
					}
				},
				"−"
			}
			span { class: "span-length-text", "{label}" }
			button {
				class: "span-step",
				r#type: "button",
				aria_label: "Longer",
				disabled: longer.is_none(),
				onclick: move |_| {
					if let Some(minutes) = longer {
						on_change.call(minutes);
					}
				},
				"+"
			}
		}
	}
}

/// The All-day control: one icon per mode in `modes`, side by side in a
/// track, the chosen one raised, and its name beside them.
#[component]
pub fn AllDay(
	mode: Mode,
	/// Which modes can be picked. A task is one item, so it offers only
	/// Intraday and All-day only.
	#[props(default = Mode::ALL.to_vec())]
	modes: Vec<Mode>,
	disabled: bool,
	on_select: EventHandler<Mode>,
) -> Element {
	let label = mode.label();
	rsx! {
		div { class: "all-day",
			div { class: "all-day-track", role: "radiogroup", aria_label: "All-day",
				for choice in modes {
					button {
						key: "{choice.label()}",
						class: "all-day-segment",
						r#type: "button",
						role: "radio",
						aria_checked: (choice == mode).to_string(),
						aria_label: choice.label(),
						title: choice.label(),
						disabled,
						onclick: move |_| on_select.call(choice),
						span {
							class: "all-day-icon",
							aria_hidden: "true",
							dangerous_inner_html: choice.icon(),
						}
					}
				}
			}
			span { class: "all-day-label", "{label}" }
		}
	}
}

/// A calendar page, in the text color.
#[component]
pub fn CalendarIcon() -> Element {
	rsx! {
		svg {
			class: "chip-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			rect { x: "3", y: "4", width: "18", height: "18", rx: "2.5" }
			path { d: "M8 2v4M16 2v4M3 10h18" }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn clock_captions_follow_the_time_format_and_keep_their_minutes() {
		let time = NaiveTime::from_hms_opt(14, 0, 0).unwrap();
		assert_eq!(clock_caption(time, TimeFormat::TwelveHour), "2:00 PM");
		assert_eq!(clock_caption(time, TimeFormat::Compact), "2:00 p");
		assert_eq!(clock_caption(time, TimeFormat::TwentyFourHour), "14:00");
		let midnight = NaiveTime::from_hms_opt(0, 5, 0).unwrap();
		assert_eq!(clock_caption(midnight, TimeFormat::TwelveHour), "12:05 AM");
	}
}
