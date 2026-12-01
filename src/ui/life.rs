//! The Life tab. The main window shows one of three pages (Areas, Timeline,
//! Review) and the side panel shows whatever was picked
//! from them: a life area, goal, objective or project, each linking on to the
//! others. A goal or project picked from an area's page opens in a second
//! panel to its right.

use chrono::{Datelike, NaiveDate};
use iced::font::Weight;
use iced::widget::{Space, button, column, container, mouse_area, progress_bar, row, text};
use iced::{Alignment, Border, Color, Element, Fill, Font, Length, Theme, mouse};
use timeparagon_core::notes::Pastel;

use crate::app::{Message, State};
use crate::config::{LifeArea, Measure, Objective, Pace, ProjectsSettings, Status};
use crate::life::{Action, Horizon, Open, Page, Selection, VisionMode, habit_score, project_tasks};

use super::calendar::{color_chip, color_circle, item_color_picker, kind_chip};
use super::controls;
use super::layout::Metrics;

/// What an area or project without a color of its own is drawn with.
const NO_COLOR: Color = Color::from_rgb(0.62, 0.62, 0.64);

/// Room for an area's, goal's or objective's page in the side window.
pub const PANEL_WIDTH: f32 = 560.0;

fn msg(action: Action) -> Message {
	Message::Life(action)
}

fn open_msg(selection: Selection) -> Message {
	msg(Action::Open(selection))
}

fn open_beside_msg(selection: Selection) -> Message {
	msg(Action::OpenBeside(selection))
}

/// A goal or project card on an area's page, outlined in the accent while
/// it is open in the panel beside.
fn picked_card(picked: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
	move |theme, status| {
		if !picked {
			return controls::secondary(theme, status);
		}
		let mut style = controls::subtle_primary(theme, status);
		style.border.color = theme.extended_palette().primary.base.color;
		style.border.width = 2.0;
		style
	}
}

fn area_color(area: &LifeArea) -> Color {
	area.color().unwrap_or(NO_COLOR)
}

fn plural(count: usize, one: &str, many: &str) -> String {
	format!("{count} {}", if count == 1 { one } else { many })
}

fn percent(value: f64) -> String {
	format!("{:.0}%", value * 100.0)
}

// ---------------------------------------------------------------------------
// Small pieces shared by the pages and the panel.

fn label<'a>(caption: impl text::IntoFragment<'a>, metrics: &Metrics) -> text::Text<'a, Theme> {
	text(caption)
		.size(metrics.label() - 1.0)
		.style(text::secondary)
		.wrapping(text::Wrapping::WordOrGlyph)
}

fn heading<'a>(
	caption: impl Into<String>,
	count: Option<usize>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	controls::section_heading(caption, count, metrics.label() + 2.0).into()
}

fn gap<'a>() -> Element<'a, Message> {
	Space::new().height(Length::Fixed(6.0)).into()
}

/// A progress bar in `color`; empty when progress cannot be told.
fn bar<'a>(value: Option<f64>, color: Color, girth: f32) -> Element<'a, Message> {
	progress_bar(0.0..=1.0, value.unwrap_or(0.0).clamp(0.0, 1.0) as f32)
		.girth(girth)
		.style(move |theme: &Theme| progress_bar::Style {
			background: controls::edge_color(theme).into(),
			bar: color.into(),
			border: Border {
				radius: (girth / 2.0).into(),
				..Border::default()
			},
		})
		.into()
}

/// A bar with its percentage beside it.
fn progress_line<'a>(value: Option<f64>, color: Color, metrics: &Metrics) -> Element<'a, Message> {
	row![
		container(bar(value, color, 6.0)).width(Fill),
		text(value.map(percent).unwrap_or_else(|| "–".into()))
			.size(metrics.label() - 1.0)
			.width(Length::Fixed(38.0))
			.align_x(iced::alignment::Horizontal::Right),
	]
	.spacing(8)
	.align_y(Alignment::Center)
	.into()
}

/// A rounded tag in one of the theme's tones.
fn chip<'a>(caption: impl Into<String>, tone: Tone, size: f32) -> Element<'a, Message> {
	container(text(caption.into()).size(size - 2.0))
		.padding([1, 7])
		.style(move |theme: &Theme| {
			let p = theme.extended_palette();
			let pair = match tone {
				Tone::Good => p.success.weak,
				Tone::Warn => p.warning.weak,
				Tone::Bad => p.danger.weak,
				Tone::Accent => p.primary.weak,
				Tone::Quiet => p.background.strong,
			};
			container::Style {
				background: Some(pair.color.into()),
				text_color: Some(pair.text),
				border: Border {
					radius: 8.0.into(),
					..Border::default()
				},
				..container::Style::default()
			}
		})
		.into()
}

#[derive(Debug, Clone, Copy)]
enum Tone {
	Good,
	Warn,
	Bad,
	Accent,
	Quiet,
}

fn pace_tone(pace: Pace) -> Tone {
	match pace {
		Pace::Done | Pace::OnTrack => Tone::Good,
		Pace::Behind => Tone::Warn,
		Pace::Overdue => Tone::Bad,
		Pace::Open => Tone::Accent,
		Pace::Paused | Pace::Dropped => Tone::Quiet,
	}
}

fn pace_chip<'a>(pace: Pace, size: f32) -> Element<'a, Message> {
	chip(pace.label(), pace_tone(pace), size)
}

fn status_tone(status: Status) -> Tone {
	match status {
		Status::Active => Tone::Accent,
		Status::Done => Tone::Good,
		Status::Paused | Status::Dropped => Tone::Quiet,
	}
}

/// When something is due, relative to today.
fn due_label(due: NaiveDate, today: NaiveDate) -> String {
	let days = (due - today).num_days();
	match days {
		d if d < 0 => format!("{} overdue", plural((-d) as usize, "day", "days")),
		0 => "Due today".into(),
		1 => "Due tomorrow".into(),
		2..=6 => format!("Due in {days} days"),
		_ if due.year() == today.year() => format!("Due {}", due.format("%b %-d")),
		_ => format!("Due {}", due.format("%b %-d, %Y")),
	}
}

/// What an objective's measure reads right now.
fn measure_detail(state: &State, objective: &Objective) -> Option<String> {
	let unit = |value: f64| {
		let number = crate::life::format_number(value);
		if objective.unit.trim().is_empty() {
			number
		} else {
			format!("{number} {}", objective.unit.trim())
		}
	};
	match objective.measure {
		Measure::None => None,
		Measure::Number => match (objective.current(), objective.target) {
			(Some(current), Some(target)) => Some(format!("{} of {}", unit(current), unit(target))),
			(None, Some(target)) => Some(format!("Target {}", unit(target))),
			_ => Some("Set a start and a target".into()),
		},
		Measure::Milestones => {
			let done = objective.milestones.iter().filter(|m| m.done).count();
			Some(format!(
				"{done} of {}",
				plural(objective.milestones.len(), "milestone", "milestones")
			))
		}
		Measure::Habits => {
			let score =
				crate::life::mean_habit_score(state, objective.habits.iter().map(String::as_str));
			Some(match score {
				Some(score) => format!(
					"{} · {} strength",
					plural(objective.habits.len(), "habit", "habits"),
					percent(score)
				),
				None => "No habits yet".into(),
			})
		}
	}
}

fn score_of(state: &State) -> impl Fn(&str) -> Option<f64> + '_ {
	move |habit| habit_score(state, habit)
}

/// Where an objective sits: its goal and area.
fn objective_context(area: &LifeArea, objective: &Objective) -> String {
	match area.goal(objective.goal) {
		Some(goal) => format!("{} · {}", goal.name, area.name),
		None => area.name.clone(),
	}
}

/// An objective as a card: what it serves, how far along it is, and when
/// it is due. Opens it in the panel.
fn objective_card<'a>(
	state: &'a State,
	area: &'a LifeArea,
	objective: &'a Objective,
	note: Option<String>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let today = crate::life::today();
	let score = score_of(state);
	let progress = objective.progress(&score);
	let pace = objective.pace(today, &score);

	let mut footer = row![].spacing(8).align_y(Alignment::Center);
	if let Some(detail) = measure_detail(state, objective) {
		footer = footer.push(label(detail, metrics).width(Fill));
	} else {
		footer = footer.push(Space::new().width(Fill));
	}
	if let Some(due) = objective.due {
		footer = footer.push(label(due_label(due, today), metrics));
	}

	let mut content = column![
		row![
			color_circle(area_color(area)),
			text(&objective.name)
				.size(size + 1.0)
				.wrapping(text::Wrapping::WordOrGlyph)
				.width(Fill),
			pace_chip(pace, size),
		]
		.spacing(8)
		.align_y(Alignment::Center),
		label(objective_context(area, objective), metrics),
	]
	.spacing(4)
	.width(Fill);
	if objective.measure != Measure::None || objective.status == Status::Done {
		content = content.push(progress_line(progress, area_color(area), metrics));
	}
	content = content.push(footer);
	if let Some(note) = note {
		content = content.push(
			text(note)
				.size(size - 1.0)
				.style(|theme: &Theme| text::Style {
					color: Some(theme.extended_palette().warning.strong.color),
				}),
		);
	}

	button(content)
		.on_press(open_msg(Selection::Objective(objective.id)))
		.padding([10, 12])
		.width(Fill)
		.style(controls::secondary)
		.into()
}

/// A compact row for an objective inside a goal or area.
fn objective_row<'a>(
	state: &'a State,
	area: &'a LifeArea,
	objective: &'a Objective,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let today = crate::life::today();
	let score = score_of(state);
	let progress = objective.progress(&score);
	let pace = objective.pace(today, &score);
	let mut right = row![].spacing(6).align_y(Alignment::Center);
	if objective.focus {
		right = right.push(chip("Focus", Tone::Accent, size));
	}
	right = right.push(pace_chip(pace, size));

	let mut words = column![
		row![
			text(&objective.name)
				.size(size)
				.wrapping(text::Wrapping::WordOrGlyph)
				.width(Fill),
			right,
		]
		.spacing(6)
		.align_y(Alignment::Center)
	]
	.spacing(4)
	.width(Fill);
	if objective.measure != Measure::None || objective.status == Status::Done {
		words = words.push(progress_line(progress, area_color(area), metrics));
	}
	let mut details = Vec::new();
	if let Some(detail) = measure_detail(state, objective) {
		details.push(detail);
	}
	if let Some(due) = objective.due {
		details.push(due_label(due, today));
	}
	if !details.is_empty() {
		words = words.push(label(details.join(" · "), metrics));
	}

	button(words)
		.on_press(open_msg(Selection::Objective(objective.id)))
		.padding([6, 10])
		.width(Fill)
		.style(controls::secondary)
		.into()
}

fn empty_state<'a>(title: &'a str, hint: &'a str, metrics: &Metrics) -> Element<'a, Message> {
	container(
		column![
			text(title).size(metrics.label() + 1.0),
			label(hint, metrics),
		]
		.spacing(4),
	)
	.padding([12, 14])
	.width(Fill)
	.style(controls::row_surface)
	.into()
}

fn habit_dot<'a>(index: u8) -> Element<'a, Message> {
	dot(index, true, 10.0)
}

fn dot<'a>(index: u8, filled: bool, size: f32) -> Element<'a, Message> {
	container(Space::new().width(size).height(size))
		.style(move |theme: &Theme| container::Style {
			background: Some(if filled {
				timeparagon_core::habits::palette_color(index, theme.extended_palette().is_dark)
					.into()
			} else {
				controls::edge_color(theme).into()
			}),
			border: Border {
				radius: controls::RADIUS_ROW.into(),
				..Border::default()
			},
			..container::Style::default()
		})
		.into()
}

/// The last seven days of a habit, oldest first.
fn week_dots<'a>(state: &'a State, habit: &'a crate::habits::Habit) -> Element<'a, Message> {
	let today = state.habits.today();
	let computed = state.habits.computed(&habit.id);
	let mut dots = row![].spacing(3).align_y(Alignment::Center);
	for back in (0..7).rev() {
		let day = today - chrono::Days::new(back);
		let done = computed.is_some_and(|c| c.status(day).completed());
		dots = dots.push(dot(habit.color, done, 9.0));
	}
	dots.into()
}

/// A row of choices where the chosen one is highlighted.
fn segmented<'a, T: Copy + PartialEq + 'a>(
	options: &[T],
	current: T,
	caption: impl Fn(T) -> &'static str,
	on_press: impl Fn(T) -> Message,
	size: f32,
) -> Element<'a, Message> {
	let mut line = row![].spacing(4);
	for &option in options {
		line = line.push(
			button(text(caption(option)).size(size - 1.0))
				.on_press(on_press(option))
				.style(controls::nav(option == current)),
		);
	}
	line.wrap().into()
}

/// Remove, and then the yes or no that removing waits for.
fn remove_control<'a>(
	open: &'a Open,
	what: &'static str,
	consequence: &'static str,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	if open.confirm_remove {
		column![
			text(format!("Remove this {what}? {consequence}")).size(size),
			row![
				button(text("Remove").size(size))
					.on_press(msg(Action::ConfirmRemove))
					.style(controls::danger),
				button(text("Keep").size(size))
					.on_press(msg(Action::CancelRemove))
					.style(controls::secondary),
			]
			.spacing(6),
		]
		.spacing(4)
		.into()
	} else {
		button(text(format!("Remove {what}")).size(size))
			.on_press(msg(Action::Remove))
			.style(controls::danger)
			.into()
	}
}

/// A text box and an add button beside it, in `style`.
fn add_row<'a>(
	placeholder: &str,
	value: &str,
	caption: &'static str,
	on_input: impl Fn(String) -> Message + 'a,
	on_submit: Message,
	style: fn(&Theme, button::Status) -> button::Style,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let input = controls::text_input(placeholder, value)
		.on_input(on_input)
		.on_submit(on_submit.clone())
		.size(size)
		.width(Fill);
	let add = button(text(caption).size(size).center())
		.on_press(on_submit)
		.style(style);
	row![input, add]
		.spacing(6)
		.align_y(Alignment::Center)
		.into()
}

/// An item offered in a picker.
#[derive(Debug, Clone, PartialEq)]
struct Choice<T> {
	id: T,
	name: String,
}

impl<T> std::fmt::Display for Choice<T> {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.name)
	}
}

fn area_choices(projects: &ProjectsSettings) -> Vec<Choice<u64>> {
	projects
		.areas
		.iter()
		.map(|area| Choice {
			id: area.id,
			name: area.name.clone(),
		})
		.collect()
}

// ---------------------------------------------------------------------------
// The main window.

pub fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	// Keep the pages visible when the panel has its own side window. Embedded
	// hosts without a main window still need somewhere to show the details.
	if state.editor_window.is_none() && state.life_panel_open() {
		// With no room for both, what was picked from the area takes its
		// place until it is closed.
		if state.life_beside_open() {
			return beside_panel(state, metrics);
		}
		return panel(state, metrics);
	}

	let page = state.life.page;
	let tabs = segmented(
		&Page::ALL,
		page,
		Page::label,
		|page| msg(Action::ShowPage(page)),
		metrics.label() + 1.0,
	);

	let body = match page {
		Page::Areas => areas_page(state, metrics),
		Page::Timeline => timeline_page(state, metrics),
		Page::Review => review_page(state, metrics),
	};

	let view = container(
		column![
			controls::page_title("Life", None, metrics),
			tabs,
			controls::scrollable(body).width(Fill).height(Fill),
		]
		.spacing(metrics.spacing)
		.height(Fill),
	)
	.padding(metrics.padding)
	.width(Fill)
	.height(Fill);
	// A card in the air keeps the closed hand wherever the pointer goes.
	if state.life.dragging.is_some_and(|drag| drag.moved) {
		mouse_area(view)
			.interaction(mouse::Interaction::Grabbing)
			.into()
	} else {
		view.into()
	}
}

fn areas_page<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let projects = &state.config.projects;
	let size = metrics.label();

	let input = controls::text_input("New life area, e.g. Health", &state.life.new_name)
		.on_input(|name| msg(Action::NewName(name)))
		.on_submit(msg(Action::Add))
		.size(size)
		.width(Fill);
	let add = button(text("Add area").size(size).center())
		.on_press(msg(Action::Add))
		.style(controls::primary);
	// The gap a dragged card would be dropped into, counted from the gap
	// above the first card: below the card it is over when moving down,
	// above it when moving up.
	let drop_gap = state.life.dragging.and_then(|drag| {
		let index = |id| projects.areas.iter().position(|area| area.id == id);
		let (from, to) = (index(drag.id)?, index(drag.over?)?);
		Some(if from < to { to + 1 } else { to })
	});
	let count = projects.areas.len();
	// The gaps between the cards hold the line showing where a drop lands, so
	// it appears without moving anything.
	let slot = |index: usize| {
		let height = if index == 0 || index == count {
			4.0
		} else {
			metrics.spacing
		};
		let mut slot = container(Space::new())
			.width(Fill)
			.height(Length::Fixed(height))
			.center_y(Length::Fixed(height));
		if drop_gap == Some(index) {
			slot = container(
				container(Space::new())
					.width(Fill)
					.height(Length::Fixed(3.0))
					.style(|theme: &Theme| container::Style {
						background: Some(theme.extended_palette().primary.base.color.into()),
						border: Border {
							radius: 2.0.into(),
							..Border::default()
						},
						..container::Style::default()
					}),
			)
			.width(Fill)
			.height(Length::Fixed(height))
			.center_y(Length::Fixed(height));
		}
		slot
	};
	let mut list = column![].width(Fill);
	for (index, area) in projects.areas.iter().enumerate() {
		list = list.push(slot(index));
		list = list.push(area_card(state, area, metrics));
	}
	list = list.push(slot(count));

	let mut page = column![
		mouse_area(list).on_exit(msg(Action::AreasExited)),
		row![input, add].spacing(6).align_y(Alignment::Center),
	]
	.spacing(metrics.spacing)
	.width(Fill);
	if let Some(error) = &state.life.add_error {
		page = page.push(text(error).size(size).style(text::danger));
	}

	page.into()
}

fn area_card<'a>(state: &'a State, area: &'a LifeArea, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let projects = &state.config.projects;
	let selected = state
		.life
		.open
		.as_ref()
		.is_some_and(|open| open.selection == Selection::Area(area.id));
	let drag = state.life.dragging;
	let lifted = drag.is_some_and(|drag| drag.id == area.id);
	// Pressed and not yet moved, it is still a click.
	let pressing = lifted && drag.is_some_and(|drag| !drag.moved);
	let hovered = drag.is_none() && state.life.hovered == Some(area.id);
	let project_count = projects
		.items
		.iter()
		.filter(|project| projects.resolve_area(project.area) == area.id)
		.count();
	let habit_count = state
		.habits
		.library
		.habits
		.iter()
		.filter(|habit| !habit.archived && projects.resolve_area(habit.area) == area.id)
		.count();
	let active_goals = area.goals.iter().filter(|g| g.status.is_open()).count();
	let active_objectives = area
		.objectives
		.iter()
		.filter(|o| o.status.is_open())
		.count();

	let top = row![
		color_circle(area_color(area)),
		text(&area.name)
			.wrapping(text::Wrapping::WordOrGlyph)
			.size(size + 2.0)
			.width(Fill),
	]
	.spacing(8)
	.align_y(Alignment::Center);

	let mut content = column![top].spacing(5).width(Fill);
	if !area.summary.trim().is_empty() {
		content = content.push(label(area.summary.trim(), metrics));
	}
	let progress = area.progress(&score_of(state));
	if progress.is_some() {
		content = content.push(progress_line(progress, area_color(area), metrics));
	}
	content = content.push(
		label(
			[
				plural(active_goals, "goal", "goals"),
				plural(active_objectives, "objective", "objectives"),
				plural(project_count, "project", "projects"),
				plural(habit_count, "habit", "habits"),
			]
			.join(" · "),
			metrics,
		)
		.size(size - 2.0),
	);

	// The card is pressed, dragged and clicked through the area around it, so
	// it is a button only for its looks.
	let card = button(content)
		.padding([10, 12])
		.width(Fill)
		.style(move |theme: &Theme, _| {
			let status = if pressing {
				button::Status::Pressed
			} else if hovered {
				button::Status::Hovered
			} else {
				button::Status::Active
			};
			let mut style = if selected {
				controls::subtle_primary(theme, status)
			} else {
				controls::secondary(theme, status)
			};
			if lifted && !pressing {
				style.border.color = theme.extended_palette().primary.base.color;
				style.border.width = 1.5;
				style.background = style
					.background
					.map(|background| background.scale_alpha(0.6));
				style.text_color = style.text_color.scale_alpha(0.6);
			}
			style
		});
	mouse_area(card)
		.on_press(msg(Action::AreaPressed(area.id)))
		.on_release(msg(Action::AreaReleased(area.id)))
		.on_enter(msg(Action::AreaEntered(area.id)))
		.on_exit(msg(Action::AreaExited(area.id)))
		.interaction(if drag.is_some_and(|drag| drag.moved) {
			mouse::Interaction::Grabbing
		} else {
			mouse::Interaction::Pointer
		})
		.into()
}

fn timeline_page<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let projects = &state.config.projects;
	let today = crate::life::today();
	let week_end = Horizon::Week.end(today, crate::life::week_start(state, today));
	let month_end = Horizon::Month.end(today, today);
	let quarter_out = today + chrono::Days::new(92);

	let mut objectives: Vec<_> = projects
		.all_objectives()
		.filter(|(_, o)| o.status.is_open() || o.status == Status::Paused)
		.collect();
	objectives.sort_by_key(|(_, o)| (o.due.is_none(), o.due));

	// Which group a due date falls in, by its index in `titles`.
	let titles = [
		"Overdue",
		"This week",
		"This month",
		"Next three months",
		"Later",
		"No due date",
	];
	let bucket = |due: Option<NaiveDate>| match due {
		None => 5,
		Some(d) if d < today => 0,
		Some(d) if d <= week_end => 1,
		Some(d) if d <= month_end => 2,
		Some(d) if d <= quarter_out => 3,
		Some(_) => 4,
	};

	let mut page = column![].spacing(metrics.spacing).width(Fill);
	for (index, title) in titles.into_iter().enumerate() {
		let items: Vec<_> = objectives
			.iter()
			.filter(|(_, o)| bucket(o.due) == index)
			.collect();
		if items.is_empty() {
			continue;
		}
		page = page.push(heading(title, Some(items.len()), metrics));
		for (area, objective) in items {
			let date: Element<'a, Message> = match objective.due {
				Some(due) => column![
					text(due.format("%b").to_string()).size(metrics.label() - 2.0),
					text(due.format("%-d").to_string()).size(metrics.label() + 6.0),
				]
				.align_x(Alignment::Center)
				.width(Length::Fixed(40.0))
				.into(),
				None => Space::new().width(Length::Fixed(40.0)).into(),
			};
			page = page.push(
				row![date, objective_card(state, area, objective, None, metrics)]
					.spacing(8)
					.align_y(Alignment::Center),
			);
		}
		page = page.push(gap());
	}
	if objectives.is_empty() {
		page = page.push(empty_state(
			"Nothing scheduled",
			"Give objectives a due date to see them laid out here.",
			metrics,
		));
	}
	page.into()
}

fn review_page<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let projects = &state.config.projects;
	let size = metrics.label();
	let week = state
		.life
		.review
		.week
		.unwrap_or_else(|| crate::life::review_week(state));
	let review = projects.review(week);
	let finished = review.is_some_and(|r| r.done);
	let today = crate::life::today();

	let title = format!(
		"Week of {} – {}",
		week.format("%b %-d"),
		(week + chrono::Days::new(6)).format("%b %-d")
	);
	let finish = button(
		text(if finished {
			"Review done ✓"
		} else {
			"Finish review"
		})
		.size(size),
	)
	.on_press(msg(Action::FinishReview))
	.style(if finished {
		controls::secondary
	} else {
		controls::primary
	});
	let mut page = column![
		row![
			text(title).size(size + 3.0).width(Fill),
			finish
		]
		.spacing(8)
		.align_y(Alignment::Center),
		label(
			"Take ten minutes: check in on what you are working towards, pick next week's focus, and write down what you learned.",
			metrics,
		),
	]
	.spacing(metrics.spacing)
	.width(Fill);

	// 1. Check in on what is open.
	let open: Vec<_> = projects
		.all_objectives()
		.filter(|(_, o)| o.status.is_open())
		.collect();
	page = page.push(gap());
	page = page.push(heading(
		"1. Check in on your objectives",
		Some(open.len()),
		metrics,
	));
	if open.is_empty() {
		page = page.push(label("No active objectives.", metrics));
	}
	for (area, objective) in &open {
		page = page.push(review_check_in(state, area, objective, today, metrics));
	}

	// 2. Next week's focus.
	page = page.push(gap());
	page = page.push(heading("2. Choose what to focus on", None, metrics));
	page = page.push(label("Three to five objectives is plenty.", metrics));
	let mut picks = column![].spacing(4);
	for (area, objective) in &open {
		let id = objective.id;
		picks = picks.push(
			controls::checkbox(objective.focus)
				.label(format!("{}  ·  {}", objective.name, area.name))
				.text_size(size)
				.on_toggle(move |on| msg(Action::Focus(id, on))),
		);
	}
	page = page.push(picks);

	// 3. Reflection.
	page = page.push(gap());
	page = page.push(heading("3. Reflect", None, metrics));
	page = page.push(
		controls::text_editor(&state.life.review.reflection)
			.placeholder("What went well? What didn't? What will you do differently next week?")
			.on_action(|action| msg(Action::ReviewEdited(action)))
			.size(size + 1.0)
			.height(Length::Fixed((metrics.size.height * 0.25).max(120.0))),
	);

	// Earlier reviews.
	let earlier: Vec<_> = projects
		.reviews
		.iter()
		.rev()
		.filter(|r| r.date < week && !r.reflection.trim().is_empty())
		.take(6)
		.collect();
	if !earlier.is_empty() {
		page = page.push(gap());
		page = page.push(heading("Earlier reviews", Some(earlier.len()), metrics));
		for review in earlier {
			page = page.push(
				column![
					label(
						format!("Week of {}", review.date.format("%b %-d, %Y")),
						metrics
					),
					container(super::notes::rendered(&review.reflection, size))
						.padding(10.0)
						.width(Fill)
						.style(super::notes::note_surface(Pastel::default())),
				]
				.spacing(4),
			);
		}
	}

	page.into()
}

/// One objective in the review, with what checking in on it takes.
fn review_check_in<'a>(
	state: &'a State,
	area: &'a LifeArea,
	objective: &'a Objective,
	today: NaiveDate,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = objective.id;
	let score = score_of(state);
	let progress = objective.progress(&score);
	let pace = objective.pace(today, &score);

	let mut content = column![
		row![
			color_circle(area_color(area)),
			button(
				text(&objective.name)
					.size(size)
					.wrapping(text::Wrapping::WordOrGlyph)
			)
			.padding(0)
			.on_press(open_msg(Selection::Objective(id)))
			.style(controls::ghost)
			.width(Fill),
			pace_chip(pace, size),
		]
		.spacing(8)
		.align_y(Alignment::Center),
	]
	.spacing(6)
	.width(Fill);
	if objective.measure != Measure::None {
		content = content.push(progress_line(progress, area_color(area), metrics));
	}

	let control: Element<'a, Message> = match objective.measure {
		Measure::Number => {
			let typed = state
				.life
				.review
				.check_ins
				.get(&id)
				.map(String::as_str)
				.unwrap_or_default();
			let placeholder = match objective.current() {
				Some(current) => format!(
					"Now {} {}",
					crate::life::format_number(current),
					objective.unit
				),
				None => "Current value".into(),
			};
			add_row(
				placeholder.trim(),
				typed,
				"Check in",
				move |value| msg(Action::ReviewCheckInValue(id, value)),
				msg(Action::ReviewCheckIn(id)),
				controls::secondary,
				metrics,
			)
		}
		Measure::Milestones => {
			let mut list = column![].spacing(3);
			for milestone in &objective.milestones {
				let m = milestone.id;
				list = list.push(
					controls::checkbox(milestone.done)
						.label(milestone.name.as_str())
						.text_size(size)
						.on_toggle(move |_| msg(Action::ToggleMilestone(id, m))),
				);
			}
			if objective.milestones.is_empty() {
				list = list.push(label("No milestones yet. Open it to add some.", metrics));
			}
			list.into()
		}
		Measure::Habits => label(
			measure_detail(state, objective).unwrap_or_default(),
			metrics,
		)
		.into(),
		Measure::None => button(text("Mark done").size(size - 1.0))
			.on_press(msg(Action::ObjectiveStatus(id, Status::Done)))
			.style(controls::secondary)
			.into(),
	};
	content = content.push(control);

	container(content)
		.padding([8, 10])
		.width(Fill)
		.style(controls::row_surface)
		.into()
}

// ---------------------------------------------------------------------------
// The side panel.

pub fn panel<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	match &state.life.open {
		Some(open) => open_panel(state, open, metrics),
		None => Space::new().into(),
	}
}

/// The goal or project opened to the right of an area's page. What it sends
/// is done to it rather than to the area's page.
pub fn beside_panel<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(open) = &state.life.beside else {
		return Space::new().into();
	};
	open_panel(state, open, metrics).map(|message| match message {
		Message::Life(action) => msg(Action::Beside(Box::new(action))),
		message => message,
	})
}

fn open_panel<'a>(state: &'a State, open: &'a Open, metrics: &Metrics) -> Element<'a, Message> {
	let size = metrics.label();
	let projects = &state.config.projects;

	// Where it sits, each step of which can be opened.
	let mut crumbs = row![].spacing(2).align_y(Alignment::Center);
	let crumb = |caption: String, to: Selection| {
		button(text(caption).size(size - 1.0).style(text::secondary))
			.padding([2, 4])
			.on_press(open_msg(to))
			.style(controls::ghost)
	};
	let separator = || text("›").size(size - 1.0).style(text::secondary);
	match open.selection {
		Selection::Goal(id) => {
			if let Some((area, _)) = projects.find_goal(id) {
				crumbs = crumbs.push(crumb(area.name.clone(), Selection::Area(area.id)));
			}
		}
		Selection::Objective(id) => {
			if let Some((area, objective)) = projects.find_objective(id) {
				crumbs = crumbs.push(crumb(area.name.clone(), Selection::Area(area.id)));
				if let Some(goal) = area.goal(objective.goal) {
					crumbs = crumbs.push(separator());
					crumbs = crumbs.push(crumb(goal.name.clone(), Selection::Goal(goal.id)));
				}
			}
		}
		// A project's area leads its title instead.
		Selection::Project(_) | Selection::Area(_) => {}
	}

	let mut top = row![].spacing(6).align_y(Alignment::Center);
	if !open.back.is_empty() {
		top = top.push(
			button(text("‹ Back").size(size))
				.on_press(msg(Action::Back))
				.style(controls::ghost),
		);
	}
	top = top.push(container(crumbs.wrap()).width(Fill));
	top = top.push(
		button(text("Close").size(size))
			.on_press(msg(Action::Close))
			.style(controls::ghost),
	);

	let body = match open.selection {
		Selection::Area(id) => projects
			.area(id)
			.map(|area| area_panel(state, area, open, metrics)),
		Selection::Goal(id) => projects
			.find_goal(id)
			.map(|(area, goal)| goal_panel(state, area, goal, open, metrics)),
		Selection::Objective(id) => projects
			.find_objective(id)
			.map(|(area, objective)| objective_panel(state, area, objective, open, metrics)),
		Selection::Project(id) => projects
			.get(id)
			.map(|project| project_panel(state, project, open, metrics)),
	}
	.unwrap_or_else(|| Space::new().into());

	container(
		column![top, controls::scrollable(body).width(Fill).height(Fill),]
			.spacing(metrics.spacing)
			.width(Fill)
			.height(Fill),
	)
	.padding(metrics.padding)
	.width(Fill)
	.height(Fill)
	.into()
}

/// How the title of what is open is edited.
struct TitleEdit<'a> {
	/// The saved name, shown until the title is clicked.
	name: &'a str,
	/// What is typed into the box once it is.
	typed: &'a str,
	placeholder: &'static str,
	on_input: Box<dyn Fn(String) -> Message + 'a>,
	/// The area a project's name is shown under, as `Area/Project`, which
	/// opens the area. Only the project's part is typed into.
	area: Option<&'a LifeArea>,
}

/// The name of what is open with its kind in a chip pinned to the top-right,
/// as on an event's page. Pointing at the name outlines it, and clicking it
/// turns it into a box to type a new one into. With `color_menu`, the chip
/// opens it for choosing the color.
fn panel_title<'a>(
	open: &'a Open,
	kind: &'static str,
	color: Color,
	title: TitleEdit<'a>,
	color_menu: Option<Element<'a, Message>>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let area_prefix = |area: &LifeArea| {
		text(format!("{}/", area.name))
			.size(size + 6.0)
			.wrapping(text::Wrapping::WordOrGlyph)
	};
	let title: Element<'a, Message> = if open.editing_title {
		let input = controls::text_input(title.placeholder, title.typed)
			.id(iced::widget::Id::new(open.title_id))
			.on_input(title.on_input)
			.on_submit(msg(Action::FinishTitle))
			.size(size + 6.0)
			.width(Fill);
		let line: Element<'a, Message> = match title.area {
			Some(area) => row![area_prefix(area).style(text::secondary), input]
				.spacing(4)
				.align_y(Alignment::Center)
				.into(),
			None => input.into(),
		};
		let mut field = column![line].spacing(4);
		match &open.name_error {
			Some(error) => field = field.push(text(error).size(size).style(text::danger)),
			None => {
				field = field.push(
					text("Press Enter when done")
						.size(size - 2.0)
						.style(text::secondary),
				)
			}
		}
		field.into()
	} else {
		let untitled = title.name.trim().is_empty();
		let shown = if untitled {
			title.placeholder
		} else {
			title.name
		};
		let mut caption = text(shown)
			.size(size + 6.0)
			.font(Font {
				weight: Weight::Bold,
				..Font::DEFAULT
			})
			.wrapping(text::Wrapping::WordOrGlyph);
		if untitled {
			caption = caption.style(text::secondary);
		}
		let name = button(caption)
			.padding(0)
			.style(controls::ghost)
			.on_press(msg(Action::EditTitle));
		match title.area {
			Some(area) => row![
				button(area_prefix(area))
					.padding(0)
					.style(controls::ghost)
					.on_press(open_msg(Selection::Area(area.id))),
				name,
			]
			.wrap()
			.into(),
			None => name.width(Fill).into(),
		}
	};
	let chip = match color_menu {
		Some(menu) => color_chip(
			kind.to_owned(),
			color,
			open.color_menu,
			msg(Action::ColorMenu),
			msg(Action::CloseColorMenu),
			menu,
			metrics,
		),
		None => kind_chip(kind.to_owned(), color, metrics),
	};
	row![container(title).width(Fill), chip]
		.spacing(8)
		.align_y(Alignment::Start)
		.width(Fill)
		.into()
}

/// The color controls under an area's or project's kind chip.
fn color_menu<'a>(open: &'a Open, metrics: &Metrics) -> Element<'a, Message> {
	item_color_picker(
		&open.color_input,
		metrics,
		|input| msg(Action::ColorInput(input)),
		|input| msg(Action::ColorInput(input)),
	)
}

fn area_panel<'a>(
	state: &'a State,
	area: &'a LifeArea,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let projects = &state.config.projects;
	let score = score_of(state);
	// The goal or project open in the panel beside, marked in the lists.
	let picked = state
		.life_beside_open()
		.then(|| state.life.beside.as_ref().map(|beside| beside.selection))
		.flatten();

	let mut page = column![panel_title(
		open,
		"Area",
		area_color(area),
		TitleEdit {
			name: &area.name,
			typed: &open.name,
			placeholder: "Life area name",
			on_input: Box::new(|name| msg(Action::Rename(name))),
			area: None,
		},
		Some(color_menu(open, metrics)),
		metrics,
	)]
	.spacing(metrics.spacing)
	.width(Fill);

	if let Some(progress) = area.progress(&score) {
		page = page.push(
			column![
				label("Objective progress", metrics),
				progress_line(Some(progress), area_color(area), metrics)
			]
			.spacing(4),
		);
	}

	page = page.push(gap());
	page = page.push(heading("Summary", None, metrics));
	page = page.push(
		controls::text_input("Briefly describe this part of your life", &area.summary)
			.on_input(|summary| msg(Action::Summary(summary)))
			.size(size + 1.0)
			.width(Fill),
	);

	// Vision.
	let mode = |caption: &'static str, which: VisionMode| {
		button(text(caption).size(size - 1.0))
			.on_press(msg(Action::VisionMode(which)))
			.style(controls::nav(open.vision_mode == which))
	};
	let vision: Element<'a, Message> = match open.vision_mode {
		VisionMode::Edit => controls::text_editor(&open.vision)
			.placeholder(
				"Picture this part of your life a few years from now. Markdown works: # headings, - bullets, **bold**",
			)
			.on_action(|action| msg(Action::VisionEdited(action)))
			.size(size + 1.0)
			.height(Length::Fixed((metrics.size.height * 0.3).max(140.0)))
			.into(),
		VisionMode::View if area.vision.trim().is_empty() => {
			label("No vision written yet. Choose Edit to write one.", metrics).into()
		}
		VisionMode::View => container(super::notes::rendered(&area.vision, size + 1.0))
			.padding(10.0)
			.width(Fill)
			.style(super::notes::note_surface(Pastel::default()))
			.into(),
	};
	page = page.push(gap());
	page = page.push(
		row![
			container(heading("Vision", None, metrics)).width(Fill),
			mode("Edit", VisionMode::Edit),
			mode("View", VisionMode::View),
		]
		.spacing(4)
		.align_y(Alignment::Center),
	);
	page = page.push(vision);

	// Goals.
	page = page.push(gap());
	page = page.push(heading("Goals", None, metrics));
	for goal in &area.goals {
		let progress = area.goal_progress(goal, &score);
		let count = area.objectives_of(goal.id).count();
		let mut words = column![
			row![
				text(&goal.name)
					.size(size + 1.0)
					.wrapping(text::Wrapping::WordOrGlyph)
					.width(Fill),
				chip(goal.status.label(), status_tone(goal.status), size),
			]
			.spacing(8)
			.align_y(Alignment::Center),
		]
		.spacing(4)
		.width(Fill);
		if !goal.why.trim().is_empty() {
			words = words.push(label(goal.why.as_str(), metrics));
		}
		if progress.is_some() {
			words = words.push(progress_line(progress, area_color(area), metrics));
		}
		words = words.push(label(plural(count, "objective", "objectives"), metrics));
		page = page.push(
			button(words)
				.on_press(open_beside_msg(Selection::Goal(goal.id)))
				.padding([8, 10])
				.width(Fill)
				.style(picked_card(picked == Some(Selection::Goal(goal.id)))),
		);
	}
	if area.goals.is_empty() {
		page = page.push(label(
			"What do you want in this part of your life? Goals can be big and open-ended.",
			metrics,
		));
	}
	page = page.push(add_row(
		"New goal",
		&open.new_goal,
		"Add goal",
		|name| msg(Action::NewGoal(name)),
		msg(Action::AddGoal),
		controls::primary,
		metrics,
	));

	// Projects.
	page = page.push(gap());
	let in_area: Vec<_> = projects
		.sorted()
		.into_iter()
		.filter(|project| projects.resolve_area(project.area) == area.id)
		.collect();
	page = page.push(heading("Projects", None, metrics));
	for project in in_area {
		let tasks = project_tasks(state, project.id).len();
		let serves = projects.objectives_of_project(project.id).count();
		let mut detail = vec![plural(tasks, "open task", "open tasks")];
		if serves > 0 {
			detail.push(format!(
				"serves {}",
				plural(serves, "objective", "objectives")
			));
		}
		page = page.push(
			button(
				row![
					color_circle(project.color().unwrap_or(NO_COLOR)),
					column![
						text(&project.name)
							.size(size)
							.wrapping(text::Wrapping::WordOrGlyph),
						label(detail.join(" · "), metrics),
					]
					.spacing(2)
					.width(Fill),
					text("›").size(size + 2.0),
				]
				.spacing(8)
				.align_y(Alignment::Center),
			)
			.on_press(open_beside_msg(Selection::Project(project.id)))
			.padding([6, 10])
			.width(Fill)
			.style(picked_card(picked == Some(Selection::Project(project.id)))),
		);
	}
	page = page.push(add_row(
		"New project, e.g. School/Physics",
		&open.new_project,
		"Add project",
		|name| msg(Action::NewProject(name)),
		msg(Action::AddProject),
		controls::primary,
		metrics,
	));
	if let Some(error) = &open.new_project_error {
		page = page.push(text(error).size(size).style(text::danger));
	}

	// Personal is where a removed area's projects and habits go, so it stays.
	if area.id != crate::config::PERSONAL_AREA {
		page = page.push(gap());
		page = page.push(remove_control(
			open,
			"life area",
			"Its projects and habits move to Personal, and its goals and objectives are removed.",
			metrics,
		));
	}

	page.into()
}

fn goal_panel<'a>(
	state: &'a State,
	area: &'a LifeArea,
	goal: &'a crate::config::Goal,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = goal.id;
	let score = score_of(state);

	// Each box is at least three lines tall, and grows with what is written.
	let three_lines = 3.0 * size * 1.3 + 10.0;
	let summary = controls::text_editor(&open.goal_summary)
		.placeholder("What reaching it looks like")
		.on_action(|action| msg(Action::GoalSummaryEdited(action)))
		.size(size)
		.min_height(three_lines);
	let why = controls::text_editor(&open.goal_why)
		.placeholder("Why does this matter to you?")
		.on_action(|action| msg(Action::GoalWhyEdited(action)))
		.size(size)
		.min_height(three_lines);

	let statuses: Vec<_> = Status::ALL
		.into_iter()
		.map(|status| Choice {
			id: status,
			name: status.label().to_owned(),
		})
		.collect();
	let current = statuses.iter().find(|c| c.id == goal.status).cloned();
	let status_picker = controls::pick_list(statuses, current, move |to: Choice<Status>| {
		msg(Action::GoalStatus(id, to.id))
	})
	.text_size(size - 1.0);

	let mut page = column![
		panel_title(
			open,
			"Goal",
			area_color(area),
			TitleEdit {
				name: &goal.name,
				typed: &goal.name,
				placeholder: "Untitled goal",
				on_input: Box::new(move |name| msg(Action::GoalName(id, name))),
				area: None,
			},
			None,
			metrics,
		),
		label("Summary", metrics),
		summary,
		label("Why it matters", metrics),
		why,
		gap(),
		heading("Progress", None, metrics),
		row![
			status_picker,
			container(progress_line(
				area.goal_progress(goal, &score),
				area_color(area),
				metrics
			))
			.width(Fill),
		]
		.spacing(10)
		.align_y(Alignment::Center),
		label("Worked out from its objectives.", metrics),
	]
	.spacing(metrics.spacing)
	.width(Fill);

	let objectives: Vec<_> = area.objectives_of(id).collect();
	let has_objectives = !objectives.is_empty();
	page = page.push(gap());
	page = page.push(heading("Objectives", None, metrics));
	page = page.push(label(
		"How will you reach it? Make each objective specific and measurable, with a date.",
		metrics,
	));
	for objective in objectives {
		page = page.push(objective_row(state, area, objective, metrics));
	}
	page = page.push(add_row(
		"New objective, e.g. Run 30 km a week by March",
		&open.new_objective,
		"Add objective",
		|name| msg(Action::NewObjective(name)),
		msg(Action::AddObjective),
		controls::secondary,
		metrics,
	));

	page = page.push(gap());
	if has_objectives {
		page = page.push(label(
			"Move or remove this goal's objectives before removing the goal.",
			metrics,
		));
	} else {
		page = page.push(remove_control(open, "goal", "", metrics));
	}
	page.into()
}

fn objective_panel<'a>(
	state: &'a State,
	area: &'a LifeArea,
	objective: &'a Objective,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = objective.id;
	let today = crate::life::today();
	let score = score_of(state);
	let progress = objective.progress(&score);
	let pace = objective.pace(today, &score);
	let time_format = state.config.appearance.time_format;

	let description =
		controls::text_input("Details: what, how much, by when", &objective.description)
			.on_input(move |description| msg(Action::ObjectiveDescription(id, description)))
			.size(size)
			.width(Fill);

	// The goal it serves.
	let goal_options: Vec<_> = area
		.goals
		.iter()
		.map(|goal| Choice {
			id: goal.id,
			name: goal.name.clone(),
		})
		.collect();
	let selected_goal = goal_options
		.iter()
		.find(|c| c.id == objective.goal)
		.cloned();
	let goal_picker = controls::pick_list(goal_options, selected_goal, move |to: Choice<u64>| {
		msg(Action::ObjectiveGoal(id, to.id))
	})
	.text_size(size - 1.0);

	let focus = controls::toggler(objective.focus)
		.label("Focus this week")
		.text_size(size)
		.on_toggle_maybe(
			objective
				.status
				.is_open()
				.then_some(move |on| msg(Action::Focus(id, on))),
		);

	let mut summary = row![
		container(progress_line(progress, area_color(area), metrics)).width(Fill),
		pace_chip(pace, size),
	]
	.spacing(8)
	.align_y(Alignment::Center);
	if objective.measure == Measure::None && objective.status != Status::Done {
		summary = row![
			label("Not measured: it is done when you say so.", metrics).width(Fill),
			pace_chip(pace, size),
		]
		.spacing(8)
		.align_y(Alignment::Center);
	}

	let mut page = column![
		panel_title(
			open,
			"Objective",
			area_color(area),
			TitleEdit {
				name: &objective.name,
				typed: &objective.name,
				placeholder: "Untitled objective",
				on_input: Box::new(move |name| msg(Action::ObjectiveName(id, name))),
				area: None,
			},
			None,
			metrics,
		),
		description,
		summary,
		row![label("Goal", metrics), goal_picker]
			.spacing(8)
			.align_y(Alignment::Center),
		segmented(
			&Status::ALL,
			objective.status,
			Status::label,
			move |status| msg(Action::ObjectiveStatus(id, status)),
			size,
		),
		focus,
	]
	.spacing(metrics.spacing)
	.width(Fill);

	// Time frame.
	let date_value = |date: Option<NaiveDate>| date.map(|d| d.to_string()).unwrap_or_default();
	let start = controls::date(
		time_format,
		&date_value(objective.start),
		true,
		false,
		true,
		size,
		move |value| msg(Action::Start(id, value)),
	);
	let due = controls::date(
		time_format,
		&date_value(objective.due),
		true,
		false,
		true,
		size,
		move |value| msg(Action::Due(id, value)),
	);
	let mut horizons = row![label("Due by end of", metrics)]
		.spacing(4)
		.align_y(Alignment::Center);
	for horizon in Horizon::ALL {
		horizons = horizons.push(
			button(text(horizon.label().trim_start_matches("This ").to_owned()).size(size - 1.0))
				.on_press(msg(Action::DueBy(id, horizon)))
				.style(controls::secondary),
		);
	}
	page = page.push(gap());
	page = page.push(heading("Time frame", None, metrics));
	page = page.push(
		row![
			column![label("Start", metrics), start]
				.spacing(4)
				.width(Fill),
			column![label("Due", metrics), due].spacing(4).width(Fill),
		]
		.spacing(8),
	);
	page = page.push(horizons.wrap().vertical_spacing(4.0));
	if let Some(due) = objective.due {
		page = page.push(label(due_label(due, today), metrics));
	}

	// How progress is measured.
	page = page.push(gap());
	page = page.push(heading("Measure", None, metrics));
	page = page.push(segmented(
		&Measure::ALL,
		objective.measure,
		Measure::label,
		move |measure| msg(Action::Measure(id, measure)),
		size,
	));
	match objective.measure {
		Measure::None => {}
		Measure::Number => page = page.push(number_editor(objective, open, metrics)),
		Measure::Milestones => page = page.push(milestone_editor(objective, open, metrics)),
		Measure::Habits => {
			page = page.push(label(
				"Progress is the average strength of the habits below.",
				metrics,
			));
		}
	}

	// Habits.
	page = page.push(gap());
	page = page.push(objective_habits(state, objective, metrics));

	// Projects.
	page = page.push(gap());
	page = page.push(objective_projects(state, objective, metrics));

	page = page.push(gap());
	page = page.push(remove_control(
		open,
		"objective",
		"Its check-ins and milestones go with it.",
		metrics,
	));
	page.into()
}

fn number_editor<'a>(
	objective: &'a Objective,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = objective.id;
	let field = |placeholder: &str, value: &str, on_input: fn(String) -> Action| {
		controls::text_input(placeholder, value)
			.on_input(move |text| msg(on_input(text)))
			.size(size)
			.width(Fill)
	};
	let unit = controls::text_input("kg, km/week, …", &objective.unit)
		.on_input(move |unit| msg(Action::Unit(id, unit)))
		.size(size)
		.width(Fill);

	let mut content = column![
		row![
			column![
				label("Start", metrics),
				field("e.g. 90", &open.baseline, Action::Baseline)
			]
			.spacing(4)
			.width(Fill),
			column![
				label("Target", metrics),
				field("e.g. 80", &open.target, Action::Target)
			]
			.spacing(4)
			.width(Fill),
			column![label("Unit", metrics), unit].spacing(4).width(Fill),
		]
		.spacing(8),
		label("Check in", metrics),
		row![
			controls::text_input("Value today", &open.check_in)
				.on_input(|value| msg(Action::CheckInValue(value)))
				.on_submit(msg(Action::CheckIn))
				.size(size)
				.width(Length::FillPortion(2)),
			controls::text_input("Note (optional)", &open.check_in_note)
				.on_input(|note| msg(Action::CheckInNote(note)))
				.on_submit(msg(Action::CheckIn))
				.size(size)
				.width(Length::FillPortion(3)),
			button(text("Log").size(size).center())
				.on_press(msg(Action::CheckIn))
				.style(controls::primary),
		]
		.spacing(6)
		.align_y(Alignment::Center),
	]
	.spacing(6)
	.width(Fill);

	if !objective.check_ins.is_empty() {
		content = content.push(label("History", metrics));
		let mut history = column![].spacing(2);
		for check_in in objective.check_ins.iter().rev().take(12) {
			let date = check_in.date;
			let mut line = row![
				text(date.format("%b %-d, %Y").to_string())
					.size(size - 1.0)
					.width(Length::Fixed(100.0)),
				text(format!(
					"{} {}",
					crate::life::format_number(check_in.value),
					objective.unit
				))
				.size(size - 1.0)
				.width(Length::Fixed(90.0)),
			]
			.spacing(6)
			.align_y(Alignment::Center);
			line = line.push(label(check_in.note.as_str(), metrics).width(Fill));
			line = line.push(
				button(text("×").size(size))
					.padding([0, 6])
					.on_press(msg(Action::RemoveCheckIn(id, date)))
					.style(controls::ghost),
			);
			history = history.push(line);
		}
		content = content.push(
			container(history)
				.padding([6, 10])
				.width(Fill)
				.style(controls::row_surface),
		);
	}
	content.into()
}

fn milestone_editor<'a>(
	objective: &'a Objective,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = objective.id;
	let mut list = column![].spacing(4).width(Fill);
	for milestone in &objective.milestones {
		let m = milestone.id;
		list = list.push(
			row![
				container(
					controls::checkbox(milestone.done)
						.label(milestone.name.as_str())
						.text_size(size)
						.on_toggle(move |_| msg(Action::ToggleMilestone(id, m)))
				)
				.width(Fill),
				button(text("×").size(size))
					.padding([0, 6])
					.on_press(msg(Action::RemoveMilestone(id, m)))
					.style(controls::ghost),
			]
			.spacing(6)
			.align_y(Alignment::Center),
		);
	}
	if objective.milestones.is_empty() {
		list = list.push(label("Break it into steps you can tick off.", metrics));
	}
	list.push(add_row(
		"New milestone",
		&open.new_milestone,
		"Add",
		|name| msg(Action::NewMilestone(name)),
		msg(Action::AddMilestone),
		controls::secondary,
		metrics,
	))
	.into()
}

fn objective_habits<'a>(
	state: &'a State,
	objective: &'a Objective,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = objective.id;
	let mut list = column![heading("Habits", Some(objective.habits.len()), metrics)]
		.spacing(6)
		.width(Fill);

	for habit_id in &objective.habits {
		let Some(habit) = state.habits.library.habit(habit_id) else {
			continue;
		};
		let mut caption = habit.name.clone();
		if habit.archived {
			caption.push_str(" · Archived");
		}
		let strength = habit_score(state, habit_id)
			.map(percent)
			.unwrap_or_default();
		let habit_id = habit_id.clone();
		list = list.push(
			container(
				row![
					habit_dot(habit.color),
					text(caption)
						.size(size)
						.wrapping(text::Wrapping::WordOrGlyph)
						.width(Fill),
					week_dots(state, habit),
					label(strength, metrics).width(Length::Fixed(40.0)),
					button(text("×").size(size))
						.padding([0, 6])
						.on_press(msg(Action::RemoveHabit(id, habit_id)))
						.style(controls::ghost),
				]
				.spacing(8)
				.align_y(Alignment::Center),
			)
			.padding([6, 10])
			.width(Fill)
			.style(controls::row_surface),
		);
	}

	// Any existing habit not already here can be added; it moves out of
	// whatever objective it served before.
	let options: Vec<Choice<String>> = state
		.habits
		.library
		.habits
		.iter()
		.filter(|habit| !habit.archived && !objective.habits.contains(&habit.id))
		.map(|habit| Choice {
			id: habit.id.clone(),
			name: habit.name.clone(),
		})
		.collect();
	if options.is_empty() {
		list = list.push(label(
			if state.habits.library.habits.is_empty() {
				"No habits yet. Create them in Habits."
			} else {
				"Every habit is already here."
			},
			metrics,
		));
	} else {
		list = list.push(
			controls::pick_list(options, None::<Choice<String>>, move |habit| {
				msg(Action::AddHabit(id, habit.id))
			})
			.placeholder("Add a habit that carries it out…")
			.text_size(size - 1.0),
		);
	}
	list.into()
}

fn objective_projects<'a>(
	state: &'a State,
	objective: &'a Objective,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = objective.id;
	let projects = &state.config.projects;
	let mut list = column![heading("Projects", Some(objective.projects.len()), metrics)]
		.spacing(6)
		.width(Fill);
	for &project_id in &objective.projects {
		let Some(project) = projects.get(project_id) else {
			continue;
		};
		let tasks = project_tasks(state, project_id).len();
		list = list.push(
			row![
				button(
					row![
						color_circle(project.color().unwrap_or(NO_COLOR)),
						text(projects.project_path(project))
							.size(size)
							.wrapping(text::Wrapping::WordOrGlyph)
							.width(Fill),
						label(plural(tasks, "open task", "open tasks"), metrics),
					]
					.spacing(8)
					.align_y(Alignment::Center),
				)
				.on_press(open_msg(Selection::Project(project_id)))
				.padding([6, 10])
				.width(Fill)
				.style(controls::secondary),
				button(text("×").size(size))
					.padding([0, 6])
					.on_press(msg(Action::UnlinkProject(id, project_id)))
					.style(controls::ghost),
			]
			.spacing(4)
			.align_y(Alignment::Center),
		);
	}
	let options: Vec<Choice<u64>> = projects
		.sorted_paths()
		.into_iter()
		.filter(|(project, _)| !objective.projects.contains(&project.id))
		.map(|(project, name)| Choice {
			id: project.id,
			name,
		})
		.collect();
	if !options.is_empty() {
		list = list.push(
			controls::pick_list(options, None::<Choice<u64>>, move |project| {
				msg(Action::LinkProject(id, project.id))
			})
			.placeholder("Link a project that carries it out…")
			.text_size(size - 1.0),
		);
	}
	list.into()
}

fn project_panel<'a>(
	state: &'a State,
	project: &'a crate::config::Project,
	open: &'a Open,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let id = project.id;
	let projects = &state.config.projects;

	let mut page = column![panel_title(
		open,
		"Project",
		project.color().unwrap_or(NO_COLOR),
		TitleEdit {
			name: &project.name,
			typed: &open.name,
			placeholder: "Project name",
			on_input: Box::new(|name| msg(Action::Rename(name))),
			area: projects.area(projects.resolve_area(project.area)),
		},
		Some(color_menu(open, metrics)),
		metrics,
	)]
	.spacing(metrics.spacing)
	.width(Fill);

	// What it is for.
	let serves: Vec<_> = projects.objectives_of_project(id).collect();
	page = page.push(gap());
	page = page.push(heading("Objectives it serves", None, metrics));
	if serves.is_empty() {
		page = page.push(label(
			"Link it from an objective's page to see how it moves your goals.",
			metrics,
		));
	}
	for (area, objective) in serves {
		page = page.push(objective_row(state, area, objective, metrics));
	}

	// Its open tasks.
	let tasks = project_tasks(state, id);
	page = page.push(gap());
	page = page.push(heading("Open tasks", None, metrics));
	if tasks.is_empty() {
		page = page.push(label("No open tasks filed under it.", metrics));
	}
	let mut list = column![].spacing(2);
	for task in tasks.iter().take(15) {
		list = list.push(
			row![
				text("○").size(size - 1.0).style(text::secondary),
				text(task.title.as_str())
					.size(size)
					.wrapping(text::Wrapping::WordOrGlyph)
					.width(Fill),
			]
			.spacing(8),
		);
	}
	if tasks.len() > 15 {
		list = list.push(label(format!("and {} more", tasks.len() - 15), metrics));
	}
	page = page.push(list);

	// Details.
	let options = area_choices(projects);
	let current = options
		.iter()
		.find(|choice| choice.id == projects.resolve_area(project.area))
		.cloned();
	let area_picker = controls::pick_list(options, current, move |to: Choice<u64>| {
		msg(Action::MoveProject(id, to.id))
	})
	.text_size(size - 1.0);
	let directory = controls::text_input("Directory, e.g. ~/Projects/site", &open.directory)
		.on_input(|directory| msg(Action::ProjectDirectory(directory)))
		.size(size)
		.width(Fill);
	page = page.push(gap());
	page = page.push(heading("Details", None, metrics));
	page = page.push(
		column![
			label("Life area", metrics),
			area_picker,
			label("Directory", metrics),
			directory,
		]
		.spacing(4),
	);
	page = page.push(gap());
	page = page.push(remove_control(
		open,
		"project",
		"Tasks filed under it lose their project.",
		metrics,
	));
	page.into()
}
