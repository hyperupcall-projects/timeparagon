//! The repeat controls shared by events, time blocks and habits, and the
//! calendar that previews the days a repeat falls on.
//!
//! A switch turns repeating on. Under it, "When" says how often and on which
//! days, and "Finishes" says when the series stops, each choice reading as a
//! sentence. Every editor renders the same words and the same choices; only
//! the message that applies a change differs, so a schedule learned in one
//! place behaves exactly the same in the others.

use chrono::{Datelike, Months, NaiveDate, Weekday};
use iced::widget::{Space, button, canvas, column, container, mouse_area, radio, row, stack, text};
use iced::{
	Alignment, Border, Color, Element, Fill, Font, Point, Rectangle, Renderer, Theme,
	alignment::Horizontal, font::Weight, mouse,
};

use crate::app::Message;
use crate::calendar::first_day::FirstDayOfWeek;
use crate::recurrence::{self, EndKind, MonthlyMode, RepeatMode};

use super::controls;
use super::layout::Metrics;

/// The units "every" counts in, in the order the list offers them.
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

/// The diameter of a choice's circle, and the gap between it and its words.
const RADIO: f32 = 15.0;
const RADIO_SPACING: f32 = 6.0;

/// How many months the preview shows at once.
const PREVIEW_MONTHS: u32 = 4;

/// The pane width from which the labels sit beside what they head.
fn fits_inline(metrics: &Metrics) -> bool {
	metrics.size.width >= 320.0
}

/// "day" or "weeks", as the list after "Every" reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Unit {
	mode: RepeatMode,
	plural: bool,
}

impl std::fmt::Display for Unit {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		let name = match self.mode {
			RepeatMode::Daily => "day",
			RepeatMode::Weekly | RepeatMode::Weekdays => "week",
			RepeatMode::Monthly => "month",
			RepeatMode::Yearly => "year",
			RepeatMode::Never | RepeatMode::Custom => "",
		};
		write!(f, "{name}{}", if self.plural { "s" } else { "" })
	}
}

/// A day of the month, or the last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MonthDay {
	Day(u32),
	Last,
}

impl std::fmt::Display for MonthDay {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::Day(day) => write!(f, "{day}"),
			Self::Last => f.write_str("last"),
		}
	}
}

/// "first" to "fifth", or "last", weekday of the month.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Nth(i8);

impl std::fmt::Display for Nth {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		let name = NTH
			.iter()
			.find(|(nth, _)| *nth == self.0)
			.map_or("first", |(_, name)| *name);
		f.write_str(name)
	}
}

/// A weekday by its full name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Day(Weekday);

impl std::fmt::Display for Day {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(match self.0 {
			Weekday::Mon => "Monday",
			Weekday::Tue => "Tuesday",
			Weekday::Wed => "Wednesday",
			Weekday::Thu => "Thursday",
			Weekday::Fri => "Friday",
			Weekday::Sat => "Saturday",
			Weekday::Sun => "Sunday",
		})
	}
}

/// The two ways a monthly repeat picks its day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MonthlyPick {
	/// A day of the month, the last one included.
	Date,
	/// The nth weekday of the month.
	Weekday,
}

/// The full repeat editor: the switch, how often it repeats and when the
/// series finishes. `on_preview`, when given, is sent by the button that
/// opens the calendar preview. A `locked` switch stays on and greyed out, for
/// items such as habits that always repeat; how often can still change.
pub fn editor<'a, F>(
	rule: &'a recurrence::Rule,
	first_day: FirstDayOfWeek,
	metrics: &Metrics,
	busy: bool,
	locked: bool,
	on_preview: Option<Message>,
	map: F,
) -> Element<'a, Message>
where
	F: Fn(recurrence::Action) -> Message + Clone + Send + Sync + 'static,
{
	let size = metrics.label();
	let send = |action| map(action);
	let enabled = !busy;
	let repeating = rule.repeat != RepeatMode::Never;
	let custom = rule.repeat == RepeatMode::Custom;

	// The label is part of the switch, so the whole of it can be found and
	// pressed by its name. The switch only shows the state.
	let toggle = button(
		row![
			repeat_icon(size + 3.0),
			controls::field_label("Repeat", size),
			controls::toggler(repeating)
				.size(size + 5.0)
				.style(move |theme, status| {
					let style = controls::toggler_style(theme, status);
					if locked {
						greyed_toggler(theme, style)
					} else {
						style
					}
				}),
		]
		.spacing(8)
		.align_y(Alignment::Center),
	)
	.padding(0)
	.style(bare)
	.on_press_maybe((enabled && !locked).then(|| {
		send(recurrence::Action::Repeat(if repeating {
			RepeatMode::Never
		} else {
			RepeatMode::Weekly
		}))
	}));
	// A locked switch shows it cannot be pressed, as a disabled native one
	// does.
	let toggle: Element<'a, Message> = if locked {
		mouse_area(toggle)
			.interaction(mouse::Interaction::NotAllowed)
			.into()
	} else {
		toggle.into()
	};
	// As tall with the preview button as without, so turning the repeat on
	// does not move what follows.
	let mut header = row![toggle, Space::new().width(Fill)]
		.height(size * 2.0)
		.align_y(Alignment::Center);
	if repeating
		&& !custom
		&& let Some(on_preview) = on_preview
	{
		header = header.push(
			button(
				row![
					controls::calendar_icon(size + 2.0),
					text("Preview").size(size)
				]
				.spacing(6)
				.align_y(Alignment::Center),
			)
			.padding([4, 8])
			.style(controls::ghost)
			.on_press(on_preview),
		);
	}
	let body = column![header].spacing(10).width(Fill);
	if !repeating {
		return body.into();
	}
	if custom {
		return body
			.push(
				text("This item has a custom schedule that these controls cannot show. You can keep it as it is, or replace it with a simple schedule.")
					.size(size - 1.0)
					.style(text::secondary),
			)
			.push(
				button(text("Use a simple schedule").size(size).center())
					.padding([3, 7])
					.style(controls::secondary)
					.on_press_maybe(enabled.then(|| send(recurrence::Action::SimpleRepeat))),
			)
			.into();
	}

	let inline = fits_inline(metrics);
	let mut lines = Lines::new(inline, size);
	lines.push(Some("When"), every(rule, size, enabled, &map));
	match rule.repeat {
		RepeatMode::Weekly | RepeatMode::Weekdays => {
			let short = metrics.size.width >= 250.0;
			lines.push(None, weekdays(rule, first_day, short, size, &map));
		}
		RepeatMode::Monthly => {
			let picked = if rule.monthly == MonthlyMode::NthWeekday {
				MonthlyPick::Weekday
			} else {
				MonthlyPick::Date
			};
			let choice = |label: &'static str, pick: MonthlyPick| {
				choice(
					label,
					pick,
					picked,
					size,
					map(recurrence::Action::MonthlyMode(match pick {
						MonthlyPick::Date => MonthlyMode::Day,
						MonthlyPick::Weekday => MonthlyMode::NthWeekday,
					})),
				)
			};
			let day = match rule.monthly {
				MonthlyMode::LastDay => MonthDay::Last,
				_ => MonthDay::Day(rule.monthly_day.trim().parse().unwrap_or(1)),
			};
			let days: Vec<MonthDay> = (1..=31)
				.map(MonthDay::Day)
				.chain([MonthDay::Last])
				.collect();
			let on_day = map.clone();
			lines.push(
				None,
				sentence(vec![
					choice("Day", MonthlyPick::Date),
					select(days, day, size, move |day| {
						on_day(match day {
							MonthDay::Day(day) => recurrence::Action::MonthlyDay(day.to_string()),
							MonthDay::Last => recurrence::Action::MonthlyMode(MonthlyMode::LastDay),
						})
					}),
					text("of the month").size(size).into(),
				]),
			);
			let on_nth = map.clone();
			let on_weekday = map.clone();
			lines.push(
				None,
				sentence(vec![
					choice("The", MonthlyPick::Weekday),
					select(
						NTH.map(|(nth, _)| Nth(nth)).to_vec(),
						Nth(rule.monthly_nth),
						size,
						move |nth| on_nth(recurrence::Action::MonthlyNth(nth.0)),
					),
					select(
						first_day.weekdays().map(Day).to_vec(),
						Day(rule.monthly_weekday),
						size,
						move |day| on_weekday(recurrence::Action::MonthlyWeekday(day.0)),
					),
				]),
			);
		}
		_ => {}
	}

	lines.gap();
	let end = |label: &'static str, kind: EndKind| {
		choice(
			label,
			kind,
			rule.ends,
			size,
			send(recurrence::Action::Ends(kind)),
		)
	};
	lines.push(Some("Finishes"), end("Forever", EndKind::Never));
	let on_until = map.clone();
	lines.push(
		None,
		sentence(vec![
			end("Until", EndKind::OnDate),
			controls::date_chip(&rule.until, false, enabled, size, move |value| {
				on_until(recurrence::Action::Until(value))
			})
			.into(),
		]),
	);
	// Under the date, in line with the words beside the choices: there is
	// seldom room for it beside the date.
	lines.push(
		None,
		row![
			Space::new().width(RADIO + RADIO_SPACING),
			segmented(
				[("Inclusive", false), ("Exclusive", true)].map(|(label, exclusive)| {
					(
						label,
						rule.until_exclusive == exclusive,
						enabled.then(|| send(recurrence::Action::UntilExclusive(exclusive))),
					)
				}),
				size,
			),
		]
		.into(),
	);
	let on_count = map.clone();
	let on_count_step = map.clone();
	lines.push(
		None,
		sentence(vec![
			end("After", EndKind::After),
			number(
				&rule.count,
				size,
				enabled,
				move |value| on_count(recurrence::Action::Count(value)),
				move |value| on_count_step(recurrence::Action::Count(value)),
			),
			text("occurrences").size(size).into(),
		]),
	);

	body.push(lines.view()).into()
}

/// "Every [1] [week]".
fn every<'a, F>(rule: &recurrence::Rule, size: f32, enabled: bool, map: &F) -> Element<'a, Message>
where
	F: Fn(recurrence::Action) -> Message + Clone + 'static,
{
	// Every weekday is written as a weekly repeat on Monday to Friday.
	let interval = if rule.repeat == RepeatMode::Weekdays {
		"1"
	} else {
		rule.interval.as_str()
	};
	let plural = interval.trim().parse::<u32>().is_ok_and(|every| every > 1);
	let current = Unit {
		mode: match rule.repeat {
			RepeatMode::Weekdays => RepeatMode::Weekly,
			mode => mode,
		},
		plural,
	};
	let units = UNITS.map(|mode| Unit { mode, plural }).to_vec();
	let on_input = map.clone();
	let on_step = map.clone();
	let on_unit = map.clone();
	sentence(vec![
		text("Every").size(size).into(),
		number(
			interval,
			size,
			enabled,
			move |value| on_input(recurrence::Action::Interval(value)),
			move |value| on_step(recurrence::Action::Interval(value)),
		),
		select(units, current, size, move |unit| {
			on_unit(recurrence::Action::Repeat(unit.mode))
		}),
	])
}

/// One button per weekday, in the order the week is shown, the chosen ones
/// filled in.
fn weekdays<'a, F>(
	rule: &recurrence::Rule,
	first_day: FirstDayOfWeek,
	short: bool,
	size: f32,
	map: &F,
) -> Element<'a, Message>
where
	F: Fn(recurrence::Action) -> Message,
{
	let mut days = row![].spacing(4).width(Fill);
	for (weekday, label) in first_day
		.weekdays()
		.into_iter()
		.zip(first_day.short_labels())
	{
		// The rule keeps its flags Monday first whatever the order shown.
		let index = weekday.num_days_from_monday() as usize;
		let on = if rule.repeat == RepeatMode::Weekdays {
			index < 5
		} else {
			rule.weekdays.get(index).copied().unwrap_or(false)
		};
		// Two letters still tell the days apart where three do not fit.
		let label = if short { label } else { &label[..2] };
		days = days.push(
			button(text(label).size(size - 1.0).center().width(Fill))
				.padding([5, 0])
				.width(Fill)
				.style(if on {
					controls::primary
				} else {
					controls::secondary
				})
				.on_press(map(recurrence::Action::ToggleWeekday(index))),
		);
	}
	days.into()
}

/// A round choice and its words, chosen when it is `selected`. The words are
/// their own text, so the choice can be found and pressed by them.
fn choice<'a, V: Copy + Eq>(
	label: &'static str,
	value: V,
	selected: V,
	size: f32,
	on_press: Message,
) -> Element<'a, Message> {
	let circle = radio("", value, Some(selected), |_| on_press.clone())
		.size(RADIO)
		.spacing(0)
		.style(controls::radio_style);
	button(
		row![circle, text(label).size(size)]
			.spacing(RADIO_SPACING)
			.align_y(Alignment::Center),
	)
	.padding(0)
	.style(bare)
	.on_press(on_press)
	.into()
}

/// A button that is only its content.
/// A switch that cannot be changed, greyed as a disabled native one is:
/// still mostly its accent, but dulled towards grey.
fn greyed_toggler(
	theme: &Theme,
	style: iced::widget::toggler::Style,
) -> iced::widget::toggler::Style {
	let palette = theme.extended_palette();
	let toward_grey = |color: Color, grey: Color| Color {
		r: color.r * 0.6 + grey.r * 0.4,
		g: color.g * 0.6 + grey.g * 0.4,
		b: color.b * 0.6 + grey.b * 0.4,
		a: 1.0,
	};
	let edge = toward_grey(
		palette.primary.strong.color,
		palette.background.stronger.color,
	);
	iced::widget::toggler::Style {
		background: toward_grey(palette.primary.base.color, palette.background.strong.color).into(),
		background_border_color: edge,
		foreground_border_color: edge,
		..style
	}
}

fn bare(theme: &Theme, _status: button::Status) -> button::Style {
	button::Style {
		background: None,
		text_color: theme.extended_palette().background.base.text,
		..Default::default()
	}
}

/// Words and fields that read as one sentence, wrapping in a narrow pane.
fn sentence<'a>(parts: Vec<Element<'a, Message>>) -> Element<'a, Message> {
	row(parts)
		.spacing(6)
		.align_y(Alignment::Center)
		.wrap()
		.vertical_spacing(6)
		.into()
}

/// A dropdown of `options` showing `selected`.
fn select<'a, T>(
	options: Vec<T>,
	selected: T,
	size: f32,
	on_select: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message>
where
	T: std::fmt::Display + PartialEq + Clone + 'a,
{
	controls::pick_list(options, Some(selected), on_select)
		.text_size(size)
		.padding([5, 6])
		.into()
}

/// A whole number with `−` and `+` beside it, inside one outline. `on_step`
/// gets the number a step makes, which never drops below one.
fn number<'a>(
	value: &str,
	size: f32,
	enabled: bool,
	on_input: impl Fn(String) -> Message + 'a,
	on_step: impl Fn(String) -> Message,
) -> Element<'a, Message> {
	let current = value.trim().parse::<u32>().ok();
	let step = |glyph: &'static str, next: Option<u32>| {
		button(text(glyph).size(size + 1.0).center().width(Fill))
			.padding([3, 0])
			.width(24)
			.style(controls::ghost)
			.on_press_maybe(
				next.filter(|_| enabled)
					.map(|next| on_step(next.to_string())),
			)
	};
	let fewer = current
		.filter(|&number| number > 1)
		.map(|number| number - 1);
	let more = Some(current.map_or(1, |number| number.saturating_add(1)));
	let mut input = controls::text_input("1", value)
		.size(size)
		.width(size * 2.4)
		.padding([3, 0])
		.align_x(Horizontal::Center)
		.style(|theme: &Theme, status| {
			let mut style = controls::input_style(theme, status);
			style.background = Color::TRANSPARENT.into();
			style.border = Border::default();
			style
		});
	if enabled {
		input = input.on_input(on_input);
	}
	container(
		row![step("−", fewer), input, step("+", more)]
			.spacing(2)
			.align_y(Alignment::Center),
	)
	.padding(2)
	.style(frame)
	.into()
}

/// A row of choices inside one outline, the chosen one filled in.
fn segmented<'a, const N: usize>(
	options: [(&'static str, bool, Option<Message>); N],
	size: f32,
) -> Element<'a, Message> {
	let choices = options.map(|(label, chosen, on_press)| {
		button(text(label).size(size - 1.0))
			.padding([2, 8])
			.style(move |theme: &Theme, status| {
				let mut style = if chosen {
					controls::primary(theme, status)
				} else {
					controls::ghost(theme, status)
				};
				style.border.width = 0.0;
				style.border.radius = controls::RADIUS_SMALL.into();
				style.shadow = Default::default();
				if !chosen && status == button::Status::Active {
					style.text_color = theme.extended_palette().secondary.base.color;
				}
				style
			})
			.on_press_maybe(on_press)
			.into()
	});
	container(row(choices).spacing(2))
		.padding(2)
		.style(frame)
		.into()
}

/// The outline around a group of controls that read as one field.
fn frame(theme: &Theme) -> container::Style {
	container::Style {
		background: Some(controls::card_color(theme).color.into()),
		border: Border {
			color: controls::edge_color(theme),
			width: 1.0,
			radius: controls::RADIUS_CONTROL.into(),
		},
		..Default::default()
	}
}

/// The lines under the switch, each headed by its label in a column of its
/// own, or with the label above them in a narrow pane.
struct Lines<'a> {
	inline: bool,
	size: f32,
	label_width: f32,
	lines: Vec<Element<'a, Message>>,
}

impl<'a> Lines<'a> {
	fn new(inline: bool, size: f32) -> Self {
		Self {
			inline,
			size,
			// Wide enough for the longest label, "Finishes".
			label_width: 8.0 * size * 0.62,
			lines: Vec::new(),
		}
	}

	fn label(&self, name: &'static str) -> iced::widget::Text<'a> {
		text(name)
			.size(self.size)
			.font(Font {
				weight: Weight::Semibold,
				..Font::DEFAULT
			})
			.style(text::secondary)
	}

	fn push(&mut self, label: Option<&'static str>, content: Element<'a, Message>) {
		if self.inline {
			let label = self
				.label(label.unwrap_or(""))
				.width(self.label_width)
				.align_x(Horizontal::Right);
			self.lines.push(
				row![label, container(content).width(Fill)]
					.spacing(12)
					.align_y(Alignment::Center)
					.into(),
			);
		} else {
			if let Some(label) = label {
				self.lines.push(self.label(label).into());
			}
			self.lines.push(content);
		}
	}

	/// A little more room before the next group of lines.
	fn gap(&mut self) {
		self.lines.push(Space::new().height(2).into());
	}

	fn view(self) -> Element<'a, Message> {
		column(self.lines).spacing(8).width(Fill).into()
	}
}

/// The calendar preview of the days `rule` falls on, `PREVIEW_MONTHS`
/// months from `month`. `on_month` is sent with the month to show from, or
/// `None` to close it.
pub fn preview<'a>(
	rule: &recurrence::Rule,
	anchor: NaiveDate,
	month: NaiveDate,
	first_day: FirstDayOfWeek,
	metrics: &Metrics,
	on_month: impl Fn(Option<NaiveDate>) -> Message,
) -> Element<'a, Message> {
	let size = metrics.label();
	let first = crate::calendar::first_of_month(month);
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
	let earlier = (first > crate::calendar::first_of_month(anchor))
		.then(|| first.checked_sub_months(Months::new(1)))
		.flatten();
	let later = first.checked_add_months(Months::new(1));
	let step = |caption: &'static str, month: Option<NaiveDate>| {
		button(text(caption).size(size))
			.padding([4, 10])
			.style(controls::secondary)
			.on_press_maybe(month.map(|month| on_month(Some(month))))
	};
	let columns = if metrics.size.width >= 560.0 { 2 } else { 1 };
	let mut grid = column![].spacing(10);
	for pair in months.chunks(columns) {
		let mut line = row![].spacing(10);
		for &month in pair {
			line = line.push(month_card(month, &days, anchor, first_day, size));
		}
		grid = grid.push(line);
	}
	let body = column![
		row![
			column![
				text("Preview").size(size + 3.0),
				text(rule.summary(anchor)).size(size).style(text::secondary),
			]
			.spacing(2)
			.width(Fill),
			button(text("×"))
				.style(button::text)
				.on_press(on_month(None)),
		]
		.align_y(Alignment::Start),
		row![
			Space::new().width(Fill),
			step("‹ Previous", earlier),
			step("Next ›", later)
		]
		.spacing(6)
		.align_y(Alignment::Center),
		grid,
	]
	.spacing(10);
	let card = container(controls::scrollable(body))
		.padding(14)
		.width(columns as f32 * 230.0 + 28.0 + (columns - 1) as f32 * 10.0)
		.max_height((metrics.size.height - 32.0).max(100.0))
		.style(controls::surface);
	stack![
		mouse_area(
			container(Space::new())
				.width(Fill)
				.height(Fill)
				.style(|_| container::Style {
					background: Some(controls::SCRIM.into()),
					..Default::default()
				})
		)
		.on_press(on_month(None)),
		container(
			mouse_area(card)
				.on_press(Message::Ignored)
				.on_scroll(|_| Message::Ignored)
		)
		.padding(12)
		.center_x(Fill)
		.center_y(Fill)
	]
	.into()
}

/// One month of the preview: its days, those the series falls on filled in
/// and its first day ringed.
fn month_card<'a>(
	month: NaiveDate,
	days: &[NaiveDate],
	anchor: NaiveDate,
	first_day: FirstDayOfWeek,
	size: f32,
) -> Element<'a, Message> {
	const CELL: f32 = 24.0;
	let initials = row(first_day.initials().map(|initial| {
		text(initial)
			.size(size - 2.0)
			.style(text::secondary)
			.width(Fill)
			.center()
			.into()
	}))
	.spacing(2);
	let grid = crate::calendar::month_grid(month, first_day);
	let weeks = column(grid.chunks(7).map(|week| {
		row(week.iter().map(|&day| -> Element<'a, Message> {
			if day.month() != month.month() {
				return Space::new().width(Fill).height(CELL).into();
			}
			let on = days.binary_search(&day).is_ok();
			let first = day == anchor;
			container(
				text(day.day().to_string())
					.font(Font::MONOSPACE)
					.size(size - 1.0),
			)
			.center_x(Fill)
			.center_y(CELL)
			.style(move |theme: &Theme| {
				let palette = theme.extended_palette();
				let ink = palette.background.base.text;
				container::Style {
					background: on.then(|| palette.primary.base.color.into()),
					text_color: Some(if on {
						palette.primary.base.text
					} else {
						ink.scale_alpha(0.75)
					}),
					border: Border {
						color: if first { ink } else { Color::TRANSPARENT },
						width: if first { 2.0 } else { 0.0 },
						radius: controls::RADIUS_SMALL.into(),
					},
					..Default::default()
				}
			})
			.into()
		}))
		.spacing(2)
		.into()
	}))
	.spacing(2);
	container(
		column![
			text(month.format("%b %Y").to_string())
				.size(size)
				.font(Font {
					weight: Weight::Semibold,
					..Font::DEFAULT
				})
				.width(Fill)
				.center(),
			initials,
			weeks,
		]
		.spacing(6),
	)
	.padding(10)
	.width(230)
	.style(frame)
	.into()
}

/// Two arrows chasing each other round, `size` square, in the secondary text
/// color.
fn repeat_icon<'a>(size: f32) -> Element<'a, Message> {
	canvas(RepeatIcon).width(size).height(size).into()
}

struct RepeatIcon;

impl canvas::Program<Message> for RepeatIcon {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<canvas::Geometry> {
		use canvas::{Frame, LineCap, LineJoin, Path, Stroke};
		let mut frame = Frame::new(renderer, bounds.size());
		// Drawn on a 24-unit grid.
		let s = bounds.width.min(bounds.height) / 24.0;
		let p = |x: f32, y: f32| Point::new(x * s, y * s);
		let stroke = Stroke::default()
			.with_color(theme.extended_palette().secondary.base.color)
			.with_width((2.0 * s).max(1.2))
			.with_line_cap(LineCap::Round)
			.with_line_join(LineJoin::Round);
		// The upper arrow runs right along the top and the lower one left
		// along the bottom, each bending down or up into the other's start.
		let loop_path = Path::new(|b| {
			b.move_to(p(4.0, 11.0));
			b.line_to(p(4.0, 10.0));
			b.quadratic_curve_to(p(4.0, 6.5), p(7.5, 6.5));
			b.line_to(p(19.5, 6.5));
			b.move_to(p(20.0, 13.0));
			b.line_to(p(20.0, 14.0));
			b.quadratic_curve_to(p(20.0, 17.5), p(16.5, 17.5));
			b.line_to(p(4.5, 17.5));
		});
		frame.stroke(&loop_path, stroke);
		let heads = Path::new(|b| {
			b.move_to(p(16.5, 3.0));
			b.line_to(p(20.0, 6.5));
			b.line_to(p(16.5, 10.0));
			b.move_to(p(7.5, 14.0));
			b.line_to(p(4.0, 17.5));
			b.line_to(p(7.5, 21.0));
		});
		frame.stroke(&heads, stroke);
		vec![frame.into_geometry()]
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::app::EventEditMessage;
	use iced_test::{Simulator, core::Settings};

	fn edit(action: recurrence::Action) -> Message {
		Message::EventEdit(EventEditMessage::EventEditRecurrence(action))
	}

	fn sent(messages: impl Iterator<Item = Message>, action: recurrence::Action) -> bool {
		let wanted = edit(action);
		messages
			.into_iter()
			.any(|message| format!("{message:?}") == format!("{wanted:?}"))
	}

	#[test]
	fn weekday_choices_keep_their_day_whatever_the_order_shown() {
		let size = iced::Size::new(400.0, 600.0);
		let day = NaiveDate::from_ymd_opt(2026, 10, 29).unwrap();
		let mut rule = recurrence::Rule::weekly(day);
		rule.repeat = RepeatMode::Weekly;
		for first_day in FirstDayOfWeek::ALL {
			let mut ui = Simulator::with_size(
				Settings::default(),
				size,
				editor(
					&rule,
					first_day,
					&Metrics::of(size),
					false,
					false,
					None,
					edit,
				),
			);
			ui.click("Sun").unwrap();
			assert!(sent(
				ui.into_messages(),
				recurrence::Action::ToggleWeekday(6)
			));
		}
	}

	#[test]
	fn the_switch_turns_repeating_on_and_off() {
		let size = iced::Size::new(400.0, 600.0);
		let day = NaiveDate::from_ymd_opt(2026, 10, 29).unwrap();
		let metrics = Metrics::of(size);
		let never = recurrence::Rule::never(day);
		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			editor(
				&never,
				FirstDayOfWeek::Sunday,
				&metrics,
				false,
				false,
				None,
				edit,
			),
		);
		assert!(ui.find("When").is_err());
		ui.click("Repeat").unwrap();
		assert!(sent(
			ui.into_messages(),
			recurrence::Action::Repeat(RepeatMode::Weekly)
		));

		let weekly = recurrence::Rule::weekly(day);
		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			editor(
				&weekly,
				FirstDayOfWeek::Sunday,
				&metrics,
				false,
				false,
				None,
				edit,
			),
		);
		for label in ["When", "Every", "Finishes", "Forever", "Until", "After"] {
			assert!(ui.find(label).is_ok(), "{label}");
		}
		ui.click("Repeat").unwrap();
		assert!(sent(
			ui.into_messages(),
			recurrence::Action::Repeat(RepeatMode::Never)
		));
	}

	#[test]
	fn a_locked_repeat_stays_on_and_cannot_be_turned_off() {
		let size = iced::Size::new(400.0, 600.0);
		let weekly = recurrence::Rule::weekly(NaiveDate::from_ymd_opt(2026, 10, 29).unwrap());
		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			editor(
				&weekly,
				FirstDayOfWeek::Sunday,
				&Metrics::of(size),
				false,
				true,
				None,
				edit,
			),
		);
		assert!(ui.find("Every").is_ok());
		ui.click("Repeat").unwrap();
		assert!(!sent(
			ui.into_messages(),
			recurrence::Action::Repeat(RepeatMode::Never)
		));
	}

	#[test]
	fn a_monthly_repeat_offers_a_date_or_a_weekday_of_the_month() {
		let size = iced::Size::new(400.0, 600.0);
		let day = NaiveDate::from_ymd_opt(2026, 10, 29).unwrap();
		let mut rule = recurrence::Rule::weekly(day);
		rule.repeat = RepeatMode::Monthly;
		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			editor(
				&rule,
				FirstDayOfWeek::Sunday,
				&Metrics::of(size),
				false,
				false,
				None,
				edit,
			),
		);
		assert!(ui.find("of the month").is_ok());
		ui.click("The").unwrap();
		ui.click("Exclusive").unwrap();
		ui.click("Forever").unwrap();
		let messages: Vec<_> = ui.into_messages().collect();
		for action in [
			recurrence::Action::MonthlyMode(MonthlyMode::NthWeekday),
			recurrence::Action::UntilExclusive(true),
			recurrence::Action::Ends(EndKind::Never),
		] {
			assert!(sent(messages.iter().cloned(), action.clone()), "{action:?}");
		}
	}

	#[test]
	fn the_preview_marks_the_days_and_steps_between_months() {
		let size = iced::Size::new(400.0, 900.0);
		let day = NaiveDate::from_ymd_opt(2026, 11, 3).unwrap();
		let rule = recurrence::Rule::weekly(day);
		let month = |m| NaiveDate::from_ymd_opt(2026, m, 1).unwrap();
		let open = |month: Option<NaiveDate>| {
			Message::EventEdit(EventEditMessage::EventEditRepeatPreview(month))
		};
		let mut ui = Simulator::with_size(
			Settings::default(),
			size,
			preview(
				&rule,
				day,
				month(11),
				FirstDayOfWeek::Sunday,
				&Metrics::of(size),
				open,
			),
		);
		assert!(ui.find("Nov 2026").is_ok());
		assert!(ui.find("Feb 2027").is_ok());
		assert!(ui.find("Weekly on Tuesday").is_ok());
		ui.click("Next ›").unwrap();
		ui.click("×").unwrap();
		let messages: Vec<_> = ui.into_messages().map(|m| format!("{m:?}")).collect();
		assert!(messages.contains(&format!("{:?}", open(Some(month(12))))));
		assert!(messages.contains(&format!("{:?}", open(None))));
	}
}
