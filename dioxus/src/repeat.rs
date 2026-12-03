//! The repeat controls shared by tasks, events, time blocks and habits, and
//! the calendar that previews the days a repeat falls on.
//!
//! These read as the desktop editors do: a switch turns repeating on, "When"
//! says how often and on which days, and "Finishes" says when the series
//! stops, each choice reading as a sentence. Only the handler that applies a
//! change differs between editors.

use chrono::{Datelike, Months, NaiveDate, Weekday};
use dioxus::prelude::*;
use timeparagon_core::calendar::{self, first_day::FirstDayOfWeek};
use timeparagon_core::recurrence::{Action, EndKind, MonthlyMode, RepeatMode, Rule};

use crate::time_span::{CalendarIcon, DateChip};

/// The units "Every" counts in, in the order the list offers them.
const UNITS: [RepeatMode; 4] = [
	RepeatMode::Daily,
	RepeatMode::Weekly,
	RepeatMode::Monthly,
	RepeatMode::Yearly,
];

const NTH: [(i8, &str); 6] = [
	(1, "first"),
	(2, "second"),
	(3, "third"),
	(4, "fourth"),
	(5, "fifth"),
	(-1, "last"),
];

/// How many months the preview shows at once.
const PREVIEW_MONTHS: u32 = 4;

/// "day" or "weeks", as the list after "Every" reads.
fn unit_name(mode: RepeatMode, plural: bool) -> String {
	let name = match mode {
		RepeatMode::Daily => "day",
		RepeatMode::Weekly | RepeatMode::Weekdays => "week",
		RepeatMode::Monthly => "month",
		RepeatMode::Yearly => "year",
		RepeatMode::Never | RepeatMode::Custom => "",
	};
	format!("{name}{}", if plural { "s" } else { "" })
}

fn weekday_name(day: Weekday) -> &'static str {
	match day {
		Weekday::Mon => "Monday",
		Weekday::Tue => "Tuesday",
		Weekday::Wed => "Wednesday",
		Weekday::Thu => "Thursday",
		Weekday::Fri => "Friday",
		Weekday::Sat => "Saturday",
		Weekday::Sun => "Sunday",
	}
}

/// The weekdays in the order the week shows them, each with its Monday-first
/// index into the rule.
pub(crate) fn weekday_choices(
	first_day: FirstDayOfWeek,
) -> impl Iterator<Item = (usize, &'static str)> {
	first_day
		.weekdays()
		.into_iter()
		.map(|day| day.num_days_from_monday() as usize)
		.zip(first_day.short_labels())
}

/// The full repeat editor: the switch, how often it repeats and when the
/// series finishes, with a Preview of the days it falls on from `anchor`,
/// its first day. `always_repeat` keeps repeating turned on and visually
/// disables the switch so it cannot be turned off.
#[component]
pub fn RepeatEditor(
	rule: Rule,
	anchor: NaiveDate,
	first_day: FirstDayOfWeek,
	busy: bool,
	#[props(default)] always_repeat: bool,
	on_action: EventHandler<Action>,
) -> Element {
	let mut preview = use_signal(|| None::<NaiveDate>);
	let repeating = always_repeat || rule.repeat != RepeatMode::Never;
	let custom = rule.repeat == RepeatMode::Custom;

	rsx! {
		div { class: "repeat",
			div { class: "repeat-head",
				button {
					class: "source-row repeat-switch",
					role: "switch",
					aria_checked: repeating.to_string(),
					disabled: busy || always_repeat,
					onclick: move |_| {
						if !always_repeat {
							on_action.call(Action::Repeat(if repeating { RepeatMode::Never } else { RepeatMode::Weekly }))
						}
					},
					RepeatIcon {}
					span { class: "editor-label", "Repeat" }
					span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
				}
				if repeating && !custom {
					button {
						class: "btn small repeat-preview-open",
						onclick: move |_| preview.set(Some(calendar::first_of_month(anchor))),
						CalendarIcon {}
						"Preview"
					}
				}
			}
			if custom {
				p { class: "hint",
					"This item has a custom schedule that these controls cannot show. You can keep it as it is, or replace it with a simple schedule."
				}
				button {
					class: "btn editor-wide",
					disabled: busy,
					onclick: move |_| on_action.call(Action::SimpleRepeat),
					"Use a simple schedule"
				}
			} else if repeating {
				div { class: "repeat-body",
					RepeatLines { rule: rule.clone(), first_day, busy, on_action }
				}
			}
		}
		if let Some(month) = preview() {
			RepeatPreview {
				rule,
				anchor,
				month,
				first_day,
				on_month: move |month| preview.set(month),
			}
		}
	}
}

/// The lines under the switch, each headed by its label in a column of its
/// own, or with the label above them when the sheet is narrow.
#[component]
fn RepeatLines(
	rule: Rule,
	first_day: FirstDayOfWeek,
	busy: bool,
	on_action: EventHandler<Action>,
) -> Element {
	// Every weekday is written as a weekly repeat on Monday to Friday.
	let weekdays = rule.repeat == RepeatMode::Weekdays;
	let interval = if weekdays {
		"1".to_owned()
	} else {
		rule.interval.clone()
	};
	let plural = interval.trim().parse::<u32>().is_ok_and(|every| every > 1);
	let current = match rule.repeat {
		RepeatMode::Weekdays | RepeatMode::Never => RepeatMode::Weekly,
		mode => mode,
	};
	let picked_day = rule.monthly != MonthlyMode::NthWeekday;
	let last_day = rule.monthly == MonthlyMode::LastDay;
	let month_day = rule.monthly_day.trim().parse::<u32>().unwrap_or(1);

	rsx! {
		div { class: "repeat-lines",
			span { class: "repeat-label", "When" }
			div { class: "repeat-sentence",
				span { "Every" }
				Number {
					value: interval,
					label: "Repeat interval",
					disabled: busy,
					on_change: move |value| on_action.call(Action::Interval(value)),
				}
				select {
					class: "client-input repeat-select",
					aria_label: "Repeat unit",
					disabled: busy,
					onchange: move |event| {
						if let Some(mode) = event.value().parse::<usize>().ok().and_then(|index| UNITS.get(index)) {
							on_action.call(Action::Repeat(*mode));
						}
					},
					for (index, mode) in UNITS.into_iter().enumerate() {
						option { key: "{index}", value: "{index}", selected: mode == current, "{unit_name(mode, plural)}" }
					}
				}
			}
			if matches!(rule.repeat, RepeatMode::Weekly | RepeatMode::Weekdays) {
				span { class: "repeat-label" }
				div { class: "repeat-weekdays",
					for (index, day) in weekday_choices(first_day) {
						button {
							key: "{day}",
							class: if (weekdays && index < 5) || (!weekdays && rule.weekdays.get(index).copied().unwrap_or(false)) {
								"btn small primary"
							} else {
								"btn small"
							},
							aria_pressed: ((weekdays && index < 5) || (!weekdays && rule.weekdays.get(index).copied().unwrap_or(false))).to_string(),
							disabled: busy,
							onclick: move |_| on_action.call(Action::ToggleWeekday(index)),
							"{day}"
						}
					}
				}
			}
			if rule.repeat == RepeatMode::Monthly {
				span { class: "repeat-label" }
				div { class: "repeat-sentence",
					Choice {
						group: "repeat-monthly",
						label: "Day",
						checked: picked_day,
						disabled: busy,
						on_pick: move |_| on_action.call(Action::MonthlyMode(MonthlyMode::Day)),
					}
					select {
						class: "client-input repeat-select",
						aria_label: "Day of the month",
						disabled: busy,
						onchange: move |event| {
							let value = event.value();
							on_action.call(if value == "last" {
								Action::MonthlyMode(MonthlyMode::LastDay)
							} else {
								Action::MonthlyDay(value)
							});
						},
						for day in 1..=31u32 {
							option { key: "{day}", value: "{day}", selected: !last_day && month_day == day, "{day}" }
						}
						option { value: "last", selected: last_day, "last" }
					}
					span { "of the month" }
				}
				span { class: "repeat-label" }
				div { class: "repeat-sentence",
					Choice {
						group: "repeat-monthly",
						label: "The",
						checked: !picked_day,
						disabled: busy,
						on_pick: move |_| on_action.call(Action::MonthlyMode(MonthlyMode::NthWeekday)),
					}
					select {
						class: "client-input repeat-select",
						aria_label: "Week of the month",
						disabled: busy,
						onchange: move |event| {
							if let Ok(nth) = event.value().parse::<i8>() {
								on_action.call(Action::MonthlyNth(nth));
							}
						},
						for (nth, name) in NTH {
							option { key: "{nth}", value: "{nth}", selected: rule.monthly_nth == nth, "{name}" }
						}
					}
					select {
						class: "client-input repeat-select",
						aria_label: "Weekday of the month",
						disabled: busy,
						onchange: move |event| {
							if let Some(day) = first_day.weekdays().into_iter().find(|day| weekday_name(*day) == event.value()) {
								on_action.call(Action::MonthlyWeekday(day));
							}
						},
						for day in first_day.weekdays() {
							option {
								key: "{weekday_name(day)}",
								value: weekday_name(day),
								selected: rule.monthly_weekday == day,
								"{weekday_name(day)}"
							}
						}
					}
				}
			}
			div { class: "repeat-gap" }
			span { class: "repeat-label", "Finishes" }
			Choice {
				group: "repeat-ends",
				label: "Forever",
				checked: rule.ends == EndKind::Never,
				disabled: busy,
				on_pick: move |_| on_action.call(Action::Ends(EndKind::Never)),
			}
			span { class: "repeat-label" }
			div { class: "repeat-sentence",
				Choice {
					group: "repeat-ends",
					label: "Until",
					checked: rule.ends == EndKind::OnDate,
					disabled: busy,
					on_pick: move |_| on_action.call(Action::Ends(EndKind::OnDate)),
				}
				DateChip {
					value: rule.until.clone(),
					label: "Repeat end date",
					disabled: busy,
					on_change: move |value| on_action.call(Action::Until(value)),
				}
			}
			// Under the date, in line with the words beside the choices.
			span { class: "repeat-label" }
			div { class: "repeat-indent",
				div { class: "repeat-segmented", role: "group", aria_label: "End date",
					for (label, exclusive) in [("Inclusive", false), ("Exclusive", true)] {
						button {
							key: "{label}",
							class: if rule.until_exclusive == exclusive { "repeat-segment chosen" } else { "repeat-segment" },
							aria_pressed: (rule.until_exclusive == exclusive).to_string(),
							disabled: busy,
							onclick: move |_| on_action.call(Action::UntilExclusive(exclusive)),
							"{label}"
						}
					}
				}
			}
			span { class: "repeat-label" }
			div { class: "repeat-sentence",
				Choice {
					group: "repeat-ends",
					label: "After",
					checked: rule.ends == EndKind::After,
					disabled: busy,
					on_pick: move |_| on_action.call(Action::Ends(EndKind::After)),
				}
				Number {
					value: rule.count.clone(),
					label: "Number of occurrences",
					disabled: busy,
					on_change: move |value| on_action.call(Action::Count(value)),
				}
				span { "occurrences" }
			}
		}
	}
}

/// A round choice and its words, chosen when `checked`. Choices sharing a
/// `group` exclude each other.
#[component]
fn Choice(
	group: &'static str,
	label: &'static str,
	checked: bool,
	disabled: bool,
	on_pick: EventHandler<()>,
) -> Element {
	rsx! {
		label { class: "repeat-choice",
			input {
				r#type: "radio",
				name: group,
				checked,
				disabled,
				onchange: move |_| on_pick.call(()),
			}
			"{label}"
		}
	}
}

/// A whole number with `−` and `+` beside it, inside one outline. A step
/// never goes below one.
#[component]
fn Number(
	value: String,
	label: &'static str,
	disabled: bool,
	on_change: EventHandler<String>,
) -> Element {
	let current = value.trim().parse::<u32>().ok();
	let fewer = current
		.filter(|&number| number > 1)
		.map(|number| number - 1);
	let more = current.map_or(1, |number| number.saturating_add(1));
	rsx! {
		div { class: "repeat-number",
			button {
				class: "span-step",
				aria_label: "Fewer",
				disabled: disabled || fewer.is_none(),
				onclick: move |_| {
					if let Some(number) = fewer {
						on_change.call(number.to_string());
					}
				},
				"−"
			}
			input {
				class: "repeat-number-input",
				r#type: "number",
				inputmode: "numeric",
				min: "1",
				placeholder: "1",
				aria_label: label,
				disabled,
				value: "{value}",
				oninput: move |event| on_change.call(event.value()),
			}
			button {
				class: "span-step",
				aria_label: "More",
				disabled,
				onclick: move |_| on_change.call(more.to_string()),
				"+"
			}
		}
	}
}

/// The calendar preview of the days `rule` falls on, `PREVIEW_MONTHS`
/// months from `month`. `on_month` gets the month to show from, or `None`
/// to close it.
#[component]
fn RepeatPreview(
	rule: Rule,
	anchor: NaiveDate,
	month: NaiveDate,
	first_day: FirstDayOfWeek,
	on_month: EventHandler<Option<NaiveDate>>,
) -> Element {
	let first = calendar::first_of_month(month);
	let months: Vec<NaiveDate> = (0..PREVIEW_MONTHS)
		.filter_map(|offset| first.checked_add_months(Months::new(offset)))
		.collect();
	let through = months
		.last()
		.and_then(|last| last.checked_add_months(Months::new(1)))
		.and_then(|next| next.pred_opt())
		.unwrap_or(first);
	let days = rule.occurrences(anchor, through);
	// Nothing comes before the first day, so there is nothing to go back to.
	let earlier = (first > calendar::first_of_month(anchor))
		.then(|| first.checked_sub_months(Months::new(1)))
		.flatten();
	let later = first.checked_add_months(Months::new(1));
	let summary = rule.summary(anchor);

	rsx! {
		div {
			class: "modal-backdrop repeat-preview-backdrop",
			onclick: move |_| on_month.call(None),
			div {
				class: "modal repeat-preview",
				role: "dialog",
				aria_label: "Preview",
				onclick: move |event| event.stop_propagation(),
				div { class: "modal-head",
					div { class: "modal-titles",
						h2 { class: "modal-title", "Preview" }
						div { class: "modal-sub", "{summary}" }
					}
					button {
						class: "modal-close",
						title: "Close",
						aria_label: "Close",
						onclick: move |_| on_month.call(None),
						"×"
					}
				}
				div { class: "modal-body",
					div { class: "repeat-preview-steps",
						button {
							class: "btn small",
							disabled: earlier.is_none(),
							onclick: move |_| {
								if earlier.is_some() {
									on_month.call(earlier);
								}
							},
							"‹ Previous"
						}
						button {
							class: "btn small",
							disabled: later.is_none(),
							onclick: move |_| {
								if later.is_some() {
									on_month.call(later);
								}
							},
							"Next ›"
						}
					}
					div { class: "repeat-months",
						for month in months {
							{month_card(month, &days, anchor, first_day)}
						}
					}
				}
			}
		}
	}
}

/// One month of the preview: its days, those the series falls on filled in
/// and its first day ringed.
fn month_card(
	month: NaiveDate,
	days: &[NaiveDate],
	anchor: NaiveDate,
	first_day: FirstDayOfWeek,
) -> Element {
	let title = month.format("%b %Y").to_string();
	let cells: Vec<(NaiveDate, &'static str, String)> = calendar::month_grid(month, first_day)
		.into_iter()
		.map(|day| {
			if day.month() != month.month() {
				return (day, "repeat-day blank", String::new());
			}
			let class = match (days.binary_search(&day).is_ok(), day == anchor) {
				(true, true) => "repeat-day on first",
				(true, false) => "repeat-day on",
				(false, true) => "repeat-day first",
				(false, false) => "repeat-day",
			};
			(day, class, day.day().to_string())
		})
		.collect();
	rsx! {
		div { key: "{month}", class: "repeat-month",
			div { class: "repeat-month-title", "{title}" }
			div { class: "repeat-month-grid",
				for (index, initial) in first_day.initials().into_iter().enumerate() {
					span { key: "i{index}", class: "repeat-initial", "{initial}" }
				}
				for (day, class, label) in cells {
					span { key: "{day}", class, "{label}" }
				}
			}
		}
	}
}

/// Two arrows chasing each other round, in the label color.
#[component]
fn RepeatIcon() -> Element {
	rsx! {
		svg {
			class: "chip-icon repeat-icon",
			view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			path { d: "M4 11V10Q4 6.5 7.5 6.5H19.5M20 13V14Q20 17.5 16.5 17.5H4.5" }
			path { d: "M16.5 3L20 6.5L16.5 10M7.5 14L4 17.5L7.5 21" }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[derive(Props, Clone, PartialEq)]
	struct HarnessProps {
		rule: Rule,
		#[props(default)]
		always_repeat: bool,
	}

	#[allow(non_snake_case)]
	fn Harness(props: HarnessProps) -> Element {
		rsx! {
			RepeatEditor {
				rule: props.rule,
				anchor: day(10, 29),
				first_day: FirstDayOfWeek::Sunday,
				busy: false,
				always_repeat: props.always_repeat,
				on_action: |_| {},
			}
		}
	}

	fn day(month: u32, day: u32) -> NaiveDate {
		NaiveDate::from_ymd_opt(2026, month, day).unwrap()
	}

	fn render(rule: Rule) -> String {
		render_with(rule, false)
	}

	fn render_with(rule: Rule, always_repeat: bool) -> String {
		let mut dom = VirtualDom::new_with_props(
			Harness,
			HarnessProps {
				rule,
				always_repeat,
			},
		);
		dom.rebuild_in_place();
		dioxus_ssr::render(&dom)
	}

	#[test]
	fn weekday_choices_start_on_the_first_day_and_keep_their_rule_index() {
		let choices: Vec<_> = weekday_choices(FirstDayOfWeek::Sunday).collect();
		assert_eq!(choices[0], (6, "Sun"));
		assert_eq!(choices[1], (0, "Mon"));
		let choices: Vec<_> = weekday_choices(FirstDayOfWeek::Saturday).collect();
		assert_eq!(choices[0], (5, "Sat"));
		assert_eq!(choices[6], (4, "Fri"));
		assert_eq!(
			weekday_choices(FirstDayOfWeek::Monday).next(),
			Some((0, "Mon"))
		);
	}

	#[test]
	fn the_switch_alone_shows_until_repeating_is_on() {
		let html = render(Rule::never(day(10, 29)));
		assert!(html.contains("role=\"switch\""));
		assert!(html.contains("aria-checked=\"false\""));
		for gone in ["When", "Finishes", "Preview"] {
			assert!(!html.contains(gone), "{gone}");
		}
	}

	#[test]
	fn a_weekly_repeat_reads_as_sentences_with_its_days_and_finish() {
		let html = render(Rule::weekly(day(10, 29)));
		let order: Vec<_> = [
			"Preview",
			"When",
			"Every",
			"aria-label=\"Repeat interval\"",
			">week<",
			">Sun<",
			">Sat<",
			"Finishes",
			"Forever",
			"Until",
			"aria-label=\"Repeat end date\"",
			"Inclusive",
			"Exclusive",
			"After",
			"aria-label=\"Number of occurrences\"",
			"occurrences",
		]
		.into_iter()
		.map(|text| html.find(text).unwrap_or_else(|| panic!("missing {text}")))
		.collect();
		assert!(order.windows(2).all(|pair| pair[0] < pair[1]));
		// Thursday the 29th is its one day.
		assert_eq!(html.matches("btn small primary").count(), 1);
		assert!(!html.contains("of the month"));
	}

	#[test]
	fn a_monthly_repeat_offers_a_date_or_a_weekday_of_the_month() {
		let mut rule = Rule::weekly(day(10, 29));
		rule.repeat = RepeatMode::Monthly;
		let html = render(rule);
		for text in [
			">Day<",
			"of the month",
			">The<",
			"aria-label=\"Week of the month\"",
			"Thursday",
		] {
			assert!(html.contains(text), "{text}");
		}
		assert!(!html.contains(">Sun<"));
	}

	#[test]
	fn a_custom_schedule_offers_to_become_a_simple_one() {
		let mut rule = Rule::weekly(day(10, 29));
		rule.repeat = RepeatMode::Custom;
		let html = render(rule);
		assert!(html.contains("Use a simple schedule"));
		assert!(!html.contains("Preview") && !html.contains("Finishes"));
	}

	#[test]
	fn always_repeat_keeps_the_switch_checked_and_disabled_while_schedule_stays_enabled() {
		let html = render_with(Rule::weekly(day(10, 29)), true);
		let switch = html
			.split("repeat-switch")
			.nth(1)
			.unwrap()
			.split("</button>")
			.next()
			.unwrap();
		assert!(switch.contains("aria-checked=\"true\""), "{switch}");
		assert!(switch.contains("disabled=true"), "{switch}");
		assert!(html.contains("When"));
		assert!(html.contains("Finishes"));
		assert!(
			html.contains(
				"<select class=\"client-input repeat-select\" aria-label=\"Repeat unit\""
			)
		);
		assert!(!html.contains("aria-label=\"Repeat unit\" disabled=true"));
	}

	#[derive(Props, Clone, PartialEq)]
	struct PreviewProps {
		month: NaiveDate,
	}

	#[allow(non_snake_case)]
	fn PreviewHarness(props: PreviewProps) -> Element {
		rsx! {
			RepeatPreview {
				rule: Rule::weekly(day(11, 3)),
				anchor: day(11, 3),
				month: props.month,
				first_day: FirstDayOfWeek::Sunday,
				on_month: |_| {},
			}
		}
	}

	#[test]
	fn the_preview_marks_the_days_from_the_first_and_steps_between_months() {
		let mut dom =
			VirtualDom::new_with_props(PreviewHarness, PreviewProps { month: day(11, 1) });
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		for text in ["Nov 2026", "Feb 2027", "Weekly on Tuesday", "Next ›"] {
			assert!(html.contains(text), "{text}");
		}
		assert!(!html.contains("Mar 2027"));
		// The first Tuesday is ringed, and the other three in November are
		// filled in.
		assert_eq!(html.matches("repeat-day on first").count(), 1);
		let november = html.split("Dec 2026").next().unwrap();
		assert_eq!(november.matches("repeat-day on").count(), 4);
		// Nothing comes before the first month, and later ones can be shown.
		assert!(html.contains("disabled=true>‹ Previous"));
		assert!(html.contains("<button class=\"btn small\">Next ›"));
	}
}
