//! One time block as a page: a Pomodoro that runs with work, its tasks with
//! their timers, and a timeline that fits the window.
use super::layout::Metrics;
use crate::app::{EventMessage, TaskMessage};
use crate::calendar::time_format::TimeFormat;
use crate::{
	app::{Message, State},
	calendar::Event,
	task_work,
	timeblocking::{self as tb, Action, DistractionCause},
};
use chrono::{DateTime, Local, Utc};
use iced::widget::canvas::{Frame, Geometry, Path, Stroke, Text};
use iced::widget::{
	Space, button, canvas, column, container, mouse_area, progress_bar, responsive, rich_text, row,
	span, stack, text,
};
use iced::{Color, Element, Fill, Length, Point, Rectangle, Size, Theme, mouse};

/// Below this width a task's timers move under its title.
const NARROW_BELOW: f32 = 380.0;
/// Below this height the page scrolls instead of crushing the timeline.
const SHORT_BELOW: f32 = 480.0;
const SHORT_TIMELINE: f32 = 240.0;
/// The columns of a task line, which the card's headings line up with.
const ACTUAL_WIDTH: f32 = 62.0;
const PLANNED_WIDTH: f32 = 56.0;
const ACTION_WIDTH: f32 = 54.0;
const LINE_SPACING: f32 = 6.0;
/// Room above and below the timeline for the outermost time labels.
const TIMELINE_INSET: f32 = 10.0;
/// The closest two time labels can be without overlapping.
const MARK_SPACING: f32 = 13.0;

fn msg(action: impl Into<Message>) -> Message {
	action.into()
}

pub fn view<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let block = state
		.timeblocking
		.focus
		.as_deref()
		.and_then(|id| state.calendar.event(id));
	let narrow = metrics.size.width < NARROW_BELOW;
	let short = metrics.size.height < SHORT_BELOW;
	let body: Element<'a, Message> = if let Some(block) = block {
		let header = column![
			row![
				text(block.title.clone())
					.size(if narrow { 18 } else { 22 })
					.width(Fill),
				button(text("Close").size(13))
					.on_press(msg(Action::CloseView))
					.style(crate::ui::controls::ghost)
			]
			.align_y(iced::Center),
			row![
				text(format!(
					"{} · {}",
					block.start.format("%a, %b %-d"),
					crate::calendar::time_format::range(
						block.start,
						block.end,
						state.config.appearance.time_format
					)
				))
				.size(13)
				.style(text::secondary)
				.width(Fill),
				distraction_summary(state, block),
			]
			.spacing(4)
			.align_y(iced::Center),
		]
		.spacing(2);
		let mut body = column![header, toolbar(state, block, narrow)].spacing(8);
		body = body.push(task_list(state, block, metrics, narrow, short));
		let block_id = block.id.clone();
		let schedule = responsive(move |size| {
			let block = state
				.calendar
				.event(&block_id)
				.expect("block exists while view is rendered");
			timeline(state, block, size)
		});
		if short {
			// Too little room for everything: only now does the page scroll,
			// and the timeline inside it still fits its own height.
			crate::ui::controls::scrollable(
				body.push(schedule.height(Length::Fixed(SHORT_TIMELINE))),
			)
			.height(Fill)
			.into()
		} else {
			body.push(schedule.height(Fill)).into()
		}
	} else {
		column![
			text("This time block is no longer available"),
			crate::ui::controls::quiet_button("Close").on_press(msg(Action::CloseView))
		]
		.into()
	};
	// The whole window, like every other page: nothing behind it is reachable,
	// so the press and scroll handlers stop input from falling through. An idle
	// interaction also keeps covered controls from reacting to hover.
	mouse_area(
		container(body)
			.padding(8)
			.width(Fill)
			.height(Fill)
			.style(|theme: &Theme| {
				let p = theme.extended_palette();
				container::Style {
					background: Some(p.background.weakest.color.into()),
					text_color: Some(p.background.base.text),
					..Default::default()
				}
			}),
	)
	.on_press(Message::Ignored)
	.on_scroll(|_| Message::Ignored)
	.interaction(mouse::Interaction::Idle)
	.into()
}

/// The Pomodoro, with the block's two quick notes beside it: what distracted
/// you, and the day's brain dump.
fn toolbar<'a>(state: &'a State, block: &'a Event, narrow: bool) -> Element<'a, Message> {
	let dump_day = block.start.date_naive();
	let dump_label = if state.config.brain_dump.get(dump_day).is_some() {
		"Brain dump"
	} else {
		"Add brain dump"
	};
	let actions = row![
		button(text("I got distracted").size(13))
			.on_press(msg(crate::focus::Action::OpenDistraction))
			.style(crate::ui::controls::secondary),
		button(text(dump_label).size(13))
			.on_press(Message::BrainDump(crate::brain_dump::Action::Open(
				dump_day
			)))
			.style(crate::ui::controls::secondary),
	]
	.spacing(6);
	if narrow {
		column![pomodoro(state), actions.wrap().vertical_spacing(6)]
			.spacing(6)
			.into()
	} else {
		row![pomodoro(state), actions]
			.spacing(8)
			.align_y(iced::Center)
			.into()
	}
}

/// One app-wide clock that runs with work: starting any task starts a work
/// interval, stopping it pauses, and breaks come round by themselves. Its
/// lengths live behind the gear.
fn pomodoro(state: &State) -> Element<'_, Message> {
	use crate::pomodoro::Phase;
	let timer = &state.config.pomodoro;
	let now = state
		.work_tracking
		.work_now
		.unwrap_or_else(crate::clock::utc_now);
	let working = state.config.task_work.active().is_some();
	let on_break = timer.running() && timer.phase == Phase::Break;
	// Work that has started but not yet been seen by the clock still counts.
	let fresh = !working && timer.resumes_fresh(now);
	let (label, remaining, total) = if on_break {
		("Break", timer.remaining, timer.duration())
	} else if working || timer.running() {
		let total = u64::from(timer.work_minutes.clamp(1, 180)) * 60;
		if timer.resumes_fresh(now) {
			("Work", total, total)
		} else {
			("Work", timer.remaining, total)
		}
	} else if fresh {
		let total = u64::from(timer.work_minutes.clamp(1, 180)) * 60;
		("Pomodoro", total, total)
	} else {
		("Paused", timer.remaining, timer.duration())
	};
	let active = on_break || working || timer.running();
	let phase = text(label)
		.size(12)
		.font(iced::Font {
			weight: iced::font::Weight::Bold,
			..iced::Font::default()
		})
		.style(if on_break {
			text::success
		} else if active {
			text::primary
		} else {
			text::secondary
		});
	let clock = text(format!("{}:{:02}", remaining / 60, remaining % 60))
		.size(16)
		.style(if active {
			text::default
		} else {
			text::secondary
		});
	let progress: Element<'_, Message> = if active || !fresh {
		let spent = 1.0 - remaining as f32 / total.max(1) as f32;
		progress_bar(0.0..=1.0, spent.clamp(0.0, 1.0))
			.girth(4)
			.length(Fill)
			.style(move |theme: &Theme| {
				let p = theme.extended_palette();
				progress_bar::Style {
					background: crate::ui::controls::edge_color(theme).into(),
					bar: if on_break {
						p.success.base.color
					} else if active {
						p.primary.base.color
					} else {
						p.background.strong.color
					}
					.into(),
					border: iced::Border {
						radius: 2.0.into(),
						..Default::default()
					},
				}
			})
			.into()
	} else {
		text("Starts with your next task")
			.size(11)
			.style(text::secondary)
			.width(Fill)
			.wrapping(text::Wrapping::None)
			.into()
	};
	let mut line = row![phase, clock, container(progress).width(Fill).center_y(Fill)]
		.spacing(8)
		.height(24)
		.align_y(iced::Center);
	if on_break {
		line = line.push(
			button(text("Skip break").size(12))
				.padding([2, 6])
				.on_press(msg(crate::focus::Action::SkipBreak))
				.style(crate::ui::controls::ghost),
		);
	}
	let open = state.work_tracking.pomodoro_menu;
	line = line.push(iced::widget::tooltip(
		button(canvas(Gear).width(14).height(14))
			.padding(4)
			.on_press(msg(crate::focus::Action::PomodoroMenu(!open)))
			.style(crate::ui::controls::ghost),
		text("Pomodoro settings").size(12),
		iced::widget::tooltip::Position::Bottom,
	));
	let card = container(line)
		.padding(iced::Padding {
			top: 3.0,
			right: 4.0,
			bottom: 3.0,
			left: 10.0,
		})
		.width(Fill)
		.style(crate::ui::controls::card_surface);
	super::anchored_menu::anchored_menu(
		card,
		pomodoro_settings(timer),
		open,
		msg(crate::focus::Action::PomodoroMenu(false)),
	)
}

/// How long work and breaks last, and a way to start over.
fn pomodoro_settings(timer: &crate::pomodoro::Pomodoro) -> Element<'_, Message> {
	let length = |label: &'static str, minutes: u32, work: bool| {
		let step = |sign: &'static str, delta: i32| {
			button(text(sign).size(14).center())
				.width(28)
				.padding([1, 0])
				.style(crate::ui::controls::secondary)
				.on_press(msg(crate::focus::Action::PomodoroMinutes(work, delta)))
		};
		row![
			text(label).size(13).width(Fill),
			step("−", -1),
			text(format!("{minutes} min"))
				.size(13)
				.width(56)
				.align_x(iced::Center),
			step("+", 1),
		]
		.spacing(4)
		.align_y(iced::Center)
	};
	let mut body = column![
		text("POMODORO").size(10).style(text::secondary),
		length("Work", timer.work_minutes, true),
		length("Break", timer.break_minutes, false),
	]
	.spacing(8);
	if !timer.fresh() {
		body = body.push(
			button(text("Restart work interval").size(12))
				.padding([2, 6])
				.on_press(msg(crate::focus::Action::PomodoroReset))
				.style(crate::ui::controls::ghost),
		);
	}
	container(body)
		.padding(10)
		.width(Fill)
		.style(crate::ui::controls::surface)
		.into()
}

/// A gear, drawn so it does not depend on the installed fonts.
struct Gear;

impl canvas::Program<Message> for Gear {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let size = bounds.width.min(bounds.height);
		let center = Point::new(bounds.width / 2.0, bounds.height / 2.0);
		let outer = size * 0.5;
		let inner = size * 0.36;
		let teeth = Path::new(|builder| {
			for i in 0..32 {
				let angle = (i as f32 - 0.5) * std::f32::consts::TAU / 32.0;
				let radius = if i % 4 < 2 { outer } else { inner };
				let point = Point::new(
					center.x + radius * angle.cos(),
					center.y + radius * angle.sin(),
				);
				if i == 0 {
					builder.move_to(point);
				} else {
					builder.line_to(point);
				}
			}
			builder.close();
		});
		let color = theme
			.extended_palette()
			.background
			.base
			.text
			.scale_alpha(0.7);
		frame.fill(&teeth, color);
		frame.fill(
			&Path::circle(center, size * 0.16),
			theme.extended_palette().background.weak.color,
		);
		vec![frame.into_geometry()]
	}
}

/// The block's tasks at a glance: tick one off, see actual against planned
/// time, and start or stop it, with the current task standing out.
fn task_list<'a>(
	state: &'a State,
	block: &'a Event,
	metrics: &Metrics,
	narrow: bool,
	short: bool,
) -> Element<'a, Message> {
	let tasks = tb::assigned_all(state, block);
	if tasks.is_empty() {
		return container(
			text("No tasks assigned. Open this block to plan your work.")
				.size(14)
				.style(text::secondary),
		)
		.padding(10)
		.width(Fill)
		.style(crate::ui::controls::card_surface)
		.into();
	}
	let now = state
		.work_tracking
		.work_now
		.unwrap_or_else(crate::clock::utc_now);
	let current = tb::current_task(state, block).map(|task| task.id.as_str());
	let mut lines = column![].spacing(2);
	for task in tasks {
		lines = lines.push(crate::ui::controls::locked(
			task_line(state, task, now, current == Some(task.id.as_str()), narrow),
			task.details.sending,
		));
	}
	let mut card = column![].spacing(2);
	if !narrow {
		card = card.push(
			row![
				Space::new().width(Fill),
				text("ACTUAL")
					.size(10)
					.style(text::secondary)
					.width(ACTUAL_WIDTH)
					.align_x(iced::Right),
				text("PLANNED")
					.size(10)
					.style(text::secondary)
					.width(PLANNED_WIDTH)
					.align_x(iced::Right),
				Space::new().width(ACTION_WIDTH),
			]
			.spacing(LINE_SPACING)
			.padding([0, 8]),
		);
	}
	// A long list scrolls by itself so the timeline below keeps its share.
	let list: Element<'a, Message> = if short {
		lines.into()
	} else {
		container(crate::ui::controls::scrollable(lines))
			.max_height((metrics.size.height * 0.4).max(160.0))
			.into()
	};
	container(card.push(list))
		.padding(6)
		.width(Fill)
		.style(crate::ui::controls::card_surface)
		.into()
}

fn task_line<'a>(
	state: &'a State,
	task: &'a Event,
	now: DateTime<Utc>,
	current: bool,
	narrow: bool,
) -> Element<'a, Message> {
	let key = tb::task_key(task);
	let log = &state.config.task_work;
	let running = log.running(&key);
	let seconds = log.seconds(&key, now);
	let minutes = tb::metadata(task).minutes;
	let overtime = minutes > 0 && seconds > u64::from(minutes) * 60;
	let done = tb::task_status(task) == tb::TaskStatus::Completed;
	let mut check = button(text(if done { "✓" } else { "" }).size(13).center())
		.width(22)
		.height(22)
		.padding(0)
		.style(move |theme: &Theme, status| {
			let p = theme.extended_palette();
			let edge = match status {
				button::Status::Hovered | button::Status::Pressed => p.success.base.color,
				_ => p.background.strong.color,
			};
			button::Style {
				background: done.then(|| p.success.base.color.into()),
				text_color: p.success.base.text,
				border: iced::Border {
					color: if done { p.success.base.color } else { edge },
					width: 1.5,
					radius: 11.0.into(),
				},
				..Default::default()
			}
		});
	if state.task_operations.busy.is_empty() {
		check = check.on_press(Message::Task(TaskMessage::TaskToggled(task.id.clone())));
	}
	let title = button(title_text(
		task,
		if current { 15.0 } else { 14.0 },
		current,
		text::Wrapping::Word,
	))
	.width(Fill)
	.padding([2, 4])
	.style(crate::ui::controls::ghost)
	.on_press(Message::Event(EventMessage::EventOpened(task.id.clone())));
	let actual = text(if seconds == 0 && !running {
		"--:--".to_owned()
	} else {
		task_work::clock(seconds)
	})
	.size(if current { 14 } else { 13 })
	.style(if overtime && !task.completed {
		text::danger
	} else if running {
		text::success
	} else if seconds == 0 || task.completed {
		text::secondary
	} else {
		text::default
	});
	let planned_label = match (minutes, narrow) {
		(0, false) => "--:--".to_owned(),
		(0, true) => "/ --:--".to_owned(),
		(minutes, false) => super::inbox::format_duration(minutes),
		(minutes, true) => format!("/ {}", super::inbox::format_duration(minutes)),
	};
	let mut planned = button(text(planned_label).size(13).style(text::secondary))
		.padding([2, 2])
		.style(crate::ui::controls::ghost);
	if !state.task_operations.busy.contains_task(&task.id) {
		planned = planned.on_press(msg(crate::task_editor::Action::EditEstimate(
			task.id.clone(),
		)));
	}
	let action: Element<'a, Message> = if task.completed {
		Space::new().width(ACTION_WIDTH).into()
	} else {
		let timer = &state.config.pomodoro;
		let on_break = timer.running() && timer.phase == crate::pomodoro::Phase::Break;
		// On a break, the task the break interrupted is still the one under
		// way: stopping it keeps the break from going back to it.
		let queued = on_break
			&& timer
				.target
				.as_ref()
				.is_some_and(|target| target.task_key == key);
		let running = running || queued;
		let mut control = button(
			text(if running {
				"Stop"
			} else if on_break {
				"Next"
			} else {
				"Start"
			})
			.size(13)
			.center()
			.width(Fill),
		)
		.width(ACTION_WIDTH)
		.padding([3, 4])
		.style(if running {
			crate::ui::controls::danger
		} else {
			crate::ui::controls::primary
		});
		if running || !state.task_operations.busy.contains_task(&task.id) {
			control = control.on_press(msg(if running {
				crate::focus::Action::StopWork(task.id.clone())
			} else {
				crate::focus::Action::StartWork(task.id.clone())
			}));
		}
		control.into()
	};
	let content: Element<'a, Message> = if narrow {
		column![
			row![check, title].spacing(4).align_y(iced::Center),
			row![actual, planned, Space::new().width(Fill), action]
				.spacing(4)
				.align_y(iced::Center),
		]
		.spacing(2)
		.into()
	} else {
		row![
			check,
			title,
			container(actual)
				.width(ACTUAL_WIDTH)
				.align_right(ACTUAL_WIDTH),
			container(planned)
				.width(PLANNED_WIDTH)
				.align_right(PLANNED_WIDTH),
			action,
		]
		.spacing(LINE_SPACING)
		.align_y(iced::Center)
		.into()
	};
	container(content)
		.padding([3, 8])
		.width(Fill)
		.style(move |theme: &Theme| container::Style {
			background: current.then(|| theme.extended_palette().background.weak.color.into()),
			border: iced::Border {
				radius: crate::ui::controls::RADIUS_ROW.into(),
				..Default::default()
			},
			..Default::default()
		})
		.into()
}

/// A task's title in the focus view. Ignored tasks are struck through and
/// finished ones fade, wherever the title is drawn.
fn title_text<'a>(
	task: &'a Event,
	size: f32,
	bold: bool,
	wrapping: text::Wrapping,
) -> Element<'a, Message> {
	let font = iced::Font {
		weight: if bold {
			iced::font::Weight::Bold
		} else {
			iced::font::Weight::Normal
		},
		..iced::Font::default()
	};
	let font = crate::ui::controls::pending_font(font, task.details.sending);
	if tb::task_status(task) == tb::TaskStatus::Ignored {
		rich_text::<(), _, _, _>([span(task.title.as_str()).strikethrough(true).font(font)])
			.size(size)
			.width(Fill)
			.wrapping(wrapping)
			.style(text::secondary)
			.into()
	} else {
		text(&task.title)
			.size(size)
			.font(font)
			.width(Fill)
			.wrapping(wrapping)
			.style(if task.completed {
				text::secondary
			} else {
				text::default
			})
			.into()
	}
}

/// What the block has lost to distractions, with a way to take the last back.
fn distraction_summary<'a>(state: &'a State, block: &'a Event) -> Element<'a, Message> {
	let (count, minutes) = state.config.task_work.distracted(&tb::block_key(block));
	let summary = match count {
		0 => return Space::new().width(0.0).height(0.0).into(),
		1 => format!("Distracted {minutes}m · once"),
		count => format!("Distracted {minutes}m · {count} times"),
	};
	row![
		text(summary).size(12).style(text::secondary),
		button(text("Undo").size(12))
			.padding([1, 6])
			.on_press(msg(crate::focus::Action::UndoDistraction))
			.style(crate::ui::controls::ghost),
	]
	.spacing(2)
	.align_y(iced::Center)
	.into()
}

/// What the distraction was, when there are habits to choose from.
fn distraction_causes<'a>(habits: Vec<&'a crate::habits::Habit>) -> Element<'a, Message> {
	let choice = |label: &'a str, cause| {
		button(text(label).size(13).width(Fill))
			.width(Fill)
			.on_press(msg(crate::focus::Action::ChooseDistraction(cause)))
	};
	let mut choices = column![].spacing(4);
	for habit in habits {
		choices = choices.push(
			choice(&habit.name, DistractionCause::Habit(habit.id.clone()))
				.style(crate::ui::controls::secondary),
		);
	}
	choices = choices
		.push(choice("Something else", DistractionCause::Other).style(crate::ui::controls::ghost));
	crate::ui::controls::scrollable(choices).spacing(6).into()
}

/// How long the distraction lasted. One press records it and closes.
fn distraction_lengths<'a>() -> Element<'a, Message> {
	let mut choices = row![].spacing(6);
	for minutes in task_work::DISTRACTION_MINUTES {
		choices = choices.push(
			button(text(format!("+{minutes}m")).size(13))
				.on_press(msg(crate::focus::Action::AddDistraction(minutes)))
				.style(crate::ui::controls::primary),
		);
	}
	choices.wrap().vertical_spacing(6).into()
}

/// Ask what a distraction was, if any distraction habits are set up, and then
/// how long it lasted.
pub fn distraction_overlay<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let library = &state.habits.library;
	let cause = state.work_tracking.distraction_cause.as_ref();
	let habits = library.distraction_habits();
	let choosing = cause.is_none() && !habits.is_empty();
	let chosen = match cause {
		Some(DistractionCause::Habit(id)) => library.habit(id),
		_ => None,
	};
	let mut body = column![
		row![
			text(if choosing {
				"What distracted you?"
			} else {
				"How long were you distracted?"
			})
			.size(16)
			.width(Fill),
			button(text("Cancel").size(13))
				.on_press(msg(crate::focus::Action::CloseDistraction))
				.style(crate::ui::controls::ghost),
		]
		.spacing(8)
		.align_y(iced::Center),
	]
	.spacing(10);
	if let Some(habit) = chosen {
		body = body.push(text(&habit.name).size(13).style(text::secondary));
	}
	let card = container(body.push(if choosing {
		distraction_causes(habits)
	} else {
		distraction_lengths()
	}))
	.padding(16)
	.width(Fill)
	.max_width(420)
	.max_height((metrics.size.height - 32.0).max(80.0))
	.style(crate::ui::controls::surface);
	let backdrop =
		mouse_area(
			container(Space::new())
				.width(Fill)
				.height(Fill)
				.style(|_| container::Style {
					background: Some(crate::ui::controls::SCRIM.into()),
					..Default::default()
				}),
		)
		.on_press(msg(crate::focus::Action::CloseDistraction))
		.on_scroll(|_| Message::Ignored);
	let foreground = container(
		mouse_area(card)
			.on_press(Message::Ignored)
			.on_scroll(|_| Message::Ignored),
	)
	.padding(16)
	.center_x(Fill)
	.center_y(Fill);
	stack![backdrop, foreground].into()
}

/// Edit the exact start and end of a work session. A blank end keeps the
/// session running, which is what the red "now" line shows.
pub fn session_editor<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(index) = state.work_tracking.session_edit else {
		return Space::new().width(0.0).height(0.0).into();
	};
	let Some(session) = state.config.task_work.sessions.get(index) else {
		return Space::new().width(0.0).height(0.0).into();
	};
	let clock = |end: &str, value: &str, change: fn(String) -> crate::focus::Action| {
		let key = format!("work-session:{index}:{end}");
		let open = super::controls::clock_state(state, &key);
		super::controls::clock(
			state.config.appearance.time_format,
			value,
			key,
			open,
			true,
			metrics.label(),
			move |value| msg(change(value)),
		)
	};
	let width = metrics.size.width * 0.9;
	let date = state
		.work_tracking
		.session_date
		.map(|date| date.format("%A, %B %-d, %Y").to_string())
		.unwrap_or_default();
	let mut body = column![
		row![
			text("WORK SESSION")
				.size(11)
				.style(text::secondary)
				.width(Fill),
			button("Close")
				.on_press(msg(crate::focus::Action::CloseSession))
				.style(crate::ui::controls::ghost),
		],
		text(session.task_title.clone()).size(if width < 360.0 { 18 } else { 23 }),
		text(date).size(13).style(text::secondary),
		row![
			column![
				text("Start").size(12).style(text::secondary),
				clock(
					"start",
					&state.work_tracking.session_start,
					crate::focus::Action::SessionStart,
				),
			]
			.spacing(3)
			.width(Fill),
			column![
				text("End").size(12).style(text::secondary),
				clock(
					"end",
					&state.work_tracking.session_end,
					crate::focus::Action::SessionEnd,
				),
			]
			.spacing(3)
			.width(Fill),
		]
		.spacing(8),
		button(text("Still working — clear end time").size(11))
			.style(crate::ui::controls::ghost)
			.on_press(msg(crate::focus::Action::SessionEnd(String::new()))),
	]
	.spacing(10);
	if let Some(error) = &state.work_tracking.session_error {
		body = body.push(text(error).size(12).style(text::danger));
	}
	body = body.push(
		row![
			button("Save")
				.on_press(msg(crate::focus::Action::SaveSession))
				.style(crate::ui::controls::primary)
				.width(Fill),
			button("Delete")
				.on_press(msg(crate::focus::Action::DeleteSession))
				.style(crate::ui::controls::danger)
				.width(Fill),
		]
		.spacing(8),
	);

	let card = container(body)
		.padding(if width < 320.0 { 12 } else { 20 })
		.width(Length::Fixed(width))
		.style(|theme: &Theme| {
			let palette = theme.extended_palette();
			container::Style {
				background: Some(palette.background.weakest.color.into()),
				text_color: Some(palette.background.base.text),
				border: iced::Border {
					radius: crate::ui::controls::RADIUS_CARD.into(),
					color: palette.background.strong.color,
					width: 1.0,
				},
				shadow: iced::Shadow {
					color: Color::BLACK.scale_alpha(0.4),
					offset: iced::Vector::new(0.0, 10.0),
					blur_radius: 30.0,
				},
				..Default::default()
			}
		});
	let backdrop =
		mouse_area(
			container(Space::new())
				.width(Fill)
				.height(Fill)
				.style(|_| container::Style {
					background: Some(crate::ui::controls::SCRIM.into()),
					..Default::default()
				}),
		)
		.on_press(msg(crate::focus::Action::CloseSession));
	let foreground = container(mouse_area(card).on_press(Message::Ignored))
		.center_x(Fill)
		.center_y(Fill);
	stack![backdrop, foreground].into()
}

/// The room a task takes on the timeline: its estimate, or a short default.
fn slot_seconds(task: &Event) -> f32 {
	match tb::metadata(task).minutes {
		0 => 15.0 * 60.0,
		minutes => minutes as f32 * 60.0,
	}
}

/// Pixels per second that fit the block and every task into `height`. Tasks
/// estimated past the block's end shrink the scale rather than overflowing.
fn fit_scale(height: f32, duration: f32, slots: &[f32]) -> f32 {
	let span = duration.max(slots.iter().sum());
	(height - 2.0 * TIMELINE_INSET).max(1.0) / span.max(1.0)
}

/// The block's tasks in order against the clock, fitted to the height it is
/// given. It never scrolls, so a card holds nothing but the task's title; the
/// gutter names the time each task starts and ends.
fn timeline<'a>(state: &'a State, block: &'a Event, size: Size) -> Element<'a, Message> {
	if size.height < 48.0 {
		return Space::new().width(0.0).height(0.0).into();
	}
	let tasks = tb::assigned_all(state, block);
	let duration = (block.end - block.start).num_seconds().max(60) as f32;
	let slots: Vec<f32> = tasks.iter().map(|task| slot_seconds(task)).collect();
	let scale = fit_scale(size.height, duration, &slots);
	let height = Length::Fixed(size.height);
	let now = state
		.work_tracking
		.work_now
		.unwrap_or_else(crate::clock::utc_now);
	let bars = session_bars(state, block, now);
	let lane = if bars.is_empty() {
		0.0
	} else {
		SESSION_LANE + SESSION_GAP
	};
	let mut marks = vec![0.0, duration];
	let mut elapsed = 0.0;
	for seconds in &slots {
		elapsed += seconds;
		marks.push(elapsed);
	}
	marks.sort_by(f32::total_cmp);
	marks.dedup();
	let lines = Timeline {
		time_format: state.config.appearance.time_format,
		start: block.start,
		end: block.end,
		now,
		scale,
		marks,
		needle: false,
	};
	let mut layers: Vec<Element<'a, Message>> =
		vec![canvas(lines).width(Fill).height(height).into()];
	if !bars.is_empty() {
		layers.push(
			canvas(WorkLane {
				start: block.start,
				end: block.end,
				scale,
				bars: bars.clone(),
			})
			.width(Fill)
			.height(height)
			.into(),
		);
	}
	let gutter = if size.width < 280.0 { 47 } else { 67 };
	let mut offset = TIMELINE_INSET;
	for (task, seconds) in tasks.iter().zip(slots.iter()) {
		layers.push(
			column![
				Space::new().height(Length::Fixed(offset)),
				row![
					Space::new().width(gutter),
					crate::ui::controls::locked(
						timeline_card(state, task, (seconds * scale - 2.0).max(1.0)),
						task.details.sending,
					),
					Space::new().width(8.0 + lane)
				]
			]
			.into(),
		);
		offset += seconds * scale;
	}
	layers.push(
		canvas(Timeline {
			time_format: state.config.appearance.time_format,
			start: block.start,
			end: block.end,
			now,
			scale,
			marks: Vec::new(),
			needle: true,
		})
		.width(Fill)
		.height(height)
		.into(),
	);
	stack(layers).width(Fill).height(height).into()
}

/// How wide the lane of worked-time boxes is, and the gap between it and the
/// task cards. The lane is only reserved while the block has work sessions.
const SESSION_LANE: f32 = 34.0;
const SESSION_GAP: f32 = 8.0;

/// One saved work session, placed on the block's timeline. The index points
/// back into the work log so a click can open the same session for editing.
#[derive(Debug, Clone)]
struct SessionBar {
	index: usize,
	start: DateTime<Local>,
	end: DateTime<Local>,
	running: bool,
}

fn session_bars(state: &State, block: &Event, now: DateTime<Utc>) -> Vec<SessionBar> {
	let key = tb::block_key(block);
	state
		.config
		.task_work
		.sessions
		.iter()
		.enumerate()
		.filter(|(_, session)| session.block_key.as_deref() == Some(key.as_str()))
		.filter_map(|(index, session)| {
			let end = session.stopped_at.unwrap_or(now);
			// A session that does not overlap this block would be drawn in the
			// margin and has no place on its timeline.
			if end <= block.start.with_timezone(&Utc)
				|| session.started_at >= block.end.with_timezone(&Utc)
			{
				return None;
			}
			Some(SessionBar {
				index,
				start: session.started_at.with_timezone(&Local),
				end: end.with_timezone(&Local),
				running: session.stopped_at.is_none(),
			})
		})
		.collect()
}

/// The worked-time boxes themselves. They live in their own lane beside the
/// task cards so a click on one cannot land on a card's controls.
struct WorkLane {
	start: DateTime<Local>,
	end: DateTime<Local>,
	scale: f32,
	bars: Vec<SessionBar>,
}

impl WorkLane {
	fn rect(&self, bounds: Rectangle, bar: &SessionBar) -> Rectangle {
		let duration = (self.end - self.start).num_seconds().max(60) as f32;
		let start = ((bar.start - self.start).num_seconds() as f32).clamp(0.0, duration);
		let end = ((bar.end - self.start).num_seconds() as f32).clamp(0.0, duration);
		let top = TIMELINE_INSET + start * self.scale;
		let bottom = TIMELINE_INSET + end * self.scale;
		Rectangle {
			x: (bounds.width - SESSION_LANE - 4.0).max(0.0),
			y: top,
			width: SESSION_LANE,
			height: (bottom - top).max(6.0),
		}
		.intersection(&Rectangle {
			x: 0.0,
			y: 0.0,
			width: bounds.width,
			height: bounds.height,
		})
		.unwrap_or(Rectangle {
			x: 0.0,
			y: 0.0,
			width: 0.0,
			height: 0.0,
		})
	}
}

impl canvas::Program<Message> for WorkLane {
	type State = ();

	fn update(
		&self,
		_state: &mut Self::State,
		event: &iced::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		if !matches!(
			event,
			iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
		) {
			return None;
		}
		let point = cursor.position_in(bounds)?;
		for bar in &self.bars {
			if self.rect(bounds, bar).contains(point) {
				return Some(
					canvas::Action::publish(Message::WorkTracking(
						crate::focus::Action::EditSession(bar.index),
					))
					.and_capture(),
				);
			}
		}
		None
	}

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		theme: &Theme,
		bounds: Rectangle,
		_cursor: mouse::Cursor,
	) -> Vec<iced::widget::canvas::Geometry> {
		let palette = theme.extended_palette();
		let mut frame = Frame::new(renderer, bounds.size());
		for bar in &self.bars {
			let rect = self.rect(bounds, bar);
			if rect.width <= 0.0 || rect.height <= 0.0 {
				continue;
			}
			let fill = if bar.running {
				palette.primary.base.color
			} else {
				palette.primary.weak.color
			};
			frame.fill(
				&Path::rounded_rectangle(rect.position(), rect.size(), 4.0.into()),
				fill,
			);
			frame.stroke(
				&Path::rounded_rectangle(rect.position(), rect.size(), 4.0.into()),
				Stroke {
					style: canvas::Style::Solid(palette.primary.strong.color),
					width: 1.0,
					..Default::default()
				},
			);
			if rect.height >= 14.0 {
				let minutes = (bar.end - bar.start).num_minutes().max(1);
				frame.fill_text(Text {
					content: format!("{minutes}m"),
					position: Point::new(rect.center_x(), rect.center_y()),
					color: if bar.running {
						Color::WHITE
					} else {
						palette.background.base.text
					},
					size: iced::Pixels(9.0),
					align_x: iced::alignment::Horizontal::Center.into(),
					align_y: iced::alignment::Vertical::Center,
					..Default::default()
				});
			}
		}
		vec![frame.into_geometry()]
	}

	fn mouse_interaction(
		&self,
		_state: &Self::State,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> mouse::Interaction {
		if let Some(point) = cursor.position_in(bounds)
			&& self
				.bars
				.iter()
				.any(|bar| self.rect(bounds, bar).contains(point))
		{
			return mouse::Interaction::Pointer;
		}
		mouse::Interaction::default()
	}
}

/// One task on the timeline: its title, and a click away from its editor.
fn timeline_card<'a>(state: &'a State, task: &'a Event, height: f32) -> Element<'a, Message> {
	let running = state.config.task_work.running(&tb::task_key(task));
	let completed = task.completed;
	// A card too short for a second line keeps one, cut off, over a wrapped
	// first line that would hide half the title.
	let title = title_text(
		task,
		if height < 20.0 { 11.0 } else { 13.0 },
		false,
		if height < 36.0 {
			text::Wrapping::None
		} else {
			text::Wrapping::Word
		},
	);
	// A tall card's title sits by the time it starts, as on the calendar.
	let title = container(title)
		.align_y(if height < 36.0 {
			iced::Alignment::Center
		} else {
			iced::Alignment::Start
		})
		.padding(if height < 36.0 { [0, 0] } else { [4, 0] })
		.width(Fill)
		.height(Fill)
		.clip(true);
	button(title)
		.padding([0, 8])
		.width(Fill)
		.height(Length::Fixed(height))
		.on_press(Message::Event(EventMessage::EventOpened(task.id.clone())))
		.style(move |theme: &Theme, status| {
			let p = theme.extended_palette();
			let card = crate::ui::controls::card_color(theme);
			let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
			button::Style {
				background: Some(
					if running {
						p.primary.weak.color
					} else if completed || hovered {
						p.background.weak.color
					} else {
						card.color
					}
					.into(),
				),
				text_color: if running {
					p.primary.weak.text
				} else {
					card.text
				},
				border: iced::Border {
					color: if running {
						p.primary.strong.color
					} else {
						crate::ui::controls::edge_color(theme)
					},
					width: 1.0,
					radius: crate::ui::controls::RADIUS_SMALL.into(),
				},
				..Default::default()
			}
		})
		.into()
}
struct Timeline {
	time_format: TimeFormat,
	start: DateTime<Local>,
	end: DateTime<Local>,
	now: DateTime<Utc>,
	scale: f32,
	/// Seconds into the block worth naming: where each task starts and ends.
	marks: Vec<f32>,
	needle: bool,
}
impl canvas::Program<Message> for Timeline {
	type State = ();
	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		theme: &Theme,
		bounds: iced::Rectangle,
		_cursor: iced::mouse::Cursor,
	) -> Vec<Geometry> {
		let mut frame = Frame::new(renderer, bounds.size());
		let gutter = if bounds.width < 280.0 { 45.0 } else { 64.0 };
		let duration = (self.end - self.start).num_seconds().max(60) as f32;
		let line = |frame: &mut Frame, y: f32, color: Color, width: f32| {
			frame.stroke(
				&Path::line(Point::new(gutter, y), Point::new(bounds.width, y)),
				Stroke {
					style: canvas::Style::Solid(color),
					width,
					..Default::default()
				},
			);
		};
		if self.needle {
			let elapsed = (self.now - self.start.with_timezone(&Utc)).num_seconds() as f32;
			let y = TIMELINE_INSET + elapsed.clamp(0.0, duration) * self.scale;
			let red = Color::from_rgb8(231, 66, 57);
			line(&mut frame, y, red, 1.5);
			frame.fill(&Path::circle(Point::new(gutter, y), 4.5), red);
			let suffix = if elapsed < 0.0 {
				" · before block"
			} else if elapsed > duration {
				" · block ended"
			} else {
				""
			};
			let content = format!(
				"Now {}{}",
				crate::calendar::time_format::clock(
					self.now.with_timezone(&Local),
					self.time_format
				),
				suffix
			);
			// A pill at the far end, where it is least likely to sit on a title.
			let size = Size::new(content.chars().count() as f32 * 6.0 + 10.0, 16.0);
			let corner = Point::new(
				(bounds.width - size.width).max(gutter),
				(y - size.height / 2.0).clamp(0.0, (bounds.height - size.height).max(0.0)),
			);
			frame.fill(&Path::rounded_rectangle(corner, size, 8.0.into()), red);
			frame.fill_text(Text {
				content,
				position: Point::new(corner.x + size.width / 2.0, corner.y + size.height / 2.0),
				color: Color::WHITE,
				size: iced::Pixels(10.0),
				align_x: iced::alignment::Horizontal::Center.into(),
				align_y: iced::alignment::Vertical::Center,
				..Default::default()
			});
		} else {
			let palette = theme.extended_palette();
			let mut labelled = f32::NEG_INFINITY;
			for &seconds in &self.marks {
				let y = TIMELINE_INSET + seconds * self.scale;
				if seconds == duration {
					line(
						&mut frame,
						y,
						palette.background.base.text.scale_alpha(0.5),
						1.5,
					);
				} else {
					line(&mut frame, y, palette.background.strong.color, 1.0);
				}
				// Short tasks can start too close together to name each one.
				if y - labelled < MARK_SPACING {
					continue;
				}
				labelled = y;
				let when = self.start + chrono::Duration::seconds(seconds as i64);
				frame.fill_text(Text {
					content: crate::calendar::time_format::clock(when, self.time_format),
					position: Point::new(2.0, y),
					color: palette.background.base.text.scale_alpha(0.6),
					size: iced::Pixels(11.0),
					align_y: iced::alignment::Vertical::Center,
					..Default::default()
				});
			}
		}
		vec![frame.into_geometry()]
	}
}
