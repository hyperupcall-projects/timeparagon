//! The interface.
//!
//! The root is wrapped in `responsive`, so the layout is chosen from the
//! space the window actually has rather than from a guess made at startup.
//! That is what lets the same code look deliberate at 180px and at 900px.

mod about;
pub mod alarms;
mod anchored_menu;
pub mod brain_dump;
pub mod calendar;
mod clock_dial;
mod color_picker;
pub mod controls;
mod description;
mod drop_preview;
pub(crate) mod error_dialog;
pub mod flash;
pub mod habits;
mod habits_charts;
pub mod inbox;
pub mod layout;
pub mod life;
pub mod links;
pub(crate) mod meetings;
mod more_menu;
mod nav_icon;
pub mod notepad;
pub mod notes;
pub mod people;
pub mod recurrence;
pub mod reminders;
mod resize_handle;
mod rounded_clip;
pub mod routines;
mod section_icon;
pub mod settings;
pub mod sleep;
pub mod sleep_alarms;
pub mod source_icon;
mod step_icon;
mod task_drag;
pub(crate) mod task_drop;
mod task_input;
pub mod time_span;
pub mod timeblocking;
mod timeblocking_focus;
pub mod travel;
mod weekly_task_list;

use iced::widget::{Space, button, column, container, mouse_area, responsive, row, text, tooltip};
use iced::{Alignment, Center, Element, Fill, Length, Padding, Size};

use crate::app::{
	CalendarMessage, CalendarView, NavigationMessage, Pane, PlanTab, ResizeEdge, SystemMessage,
};
use crate::app::{Message, Popup, Screen, State};
use timeparagon_core::footer;

use layout::Metrics;

/// Align the floating editor with the panel's visible top edge.
pub fn editor_window_top(state: &State) -> f32 {
	state.screen_margin()
}

pub fn editor_window(state: &State) -> Element<'_, Message> {
	let content = responsive(move |size| {
		if state.travel.map.active {
			return crate::travel::map::view(state);
		}
		// Checked before the range views: a contact opened while the week is
		// on show takes this window over until it is closed.
		if state.people_panel_open() {
			let metrics = Metrics::of(size);
			return container(people::panel(state, &metrics))
				.width(Fill)
				.height(Fill)
				.style(controls::surface)
				.into();
		}
		if state.life_panel_open() {
			// A goal or project picked from an area's page goes beside it.
			let page = if state.life_beside_open() {
				let width = state.pane_width(Pane::Life).min(size.width);
				let area = Metrics::of(Size::new(width, size.height));
				let rest = Metrics::of(Size::new((size.width - width).max(1.0), size.height));
				row![
					container(life::panel(state, &area)).width(width),
					iced::widget::rule::vertical(1),
					container(life::beside_panel(state, &rest)).width(Fill),
				]
				.height(Fill)
				.into()
			} else {
				life::panel(state, &Metrics::of(size))
			};
			let metrics = Metrics::of(size);
			// Date pickers opened from the panel belong to this window.
			let mut layers = vec![page];
			push_editor_dialogs(&mut layers, state, &metrics);
			return container(iced::widget::stack(layers))
				.width(Fill)
				.height(Fill)
				.style(controls::surface)
				.into();
		}
		// Checked before the range views for the same reason. An event opened
		// from the habit's page goes beside it.
		if state.habit_panel_open() {
			let width = state.pane_width(Pane::Habit).min(size.width);
			let metrics = Metrics::of(Size::new(width, size.height));
			let mut panes = row![container(habits::panel(state, &metrics)).width(width)];
			if state.calendar_details_open() {
				let width = state
					.config
					.views
					.detail_width()
					.min((size.width - width).max(1.0));
				let metrics = Metrics::of(Size::new(width, size.height));
				panes = panes.push(container(calendar::details_pane(state, &metrics)).width(width));
			}
			let metrics = Metrics::of(size);
			let mut layers = vec![panes.height(Fill).into()];
			push_editor_dialogs(&mut layers, state, &metrics);
			return container(iced::widget::stack(layers))
				.width(Fill)
				.height(Fill)
				.style(controls::surface)
				.into();
		}
		if state.range_view_active() {
			let metrics = Metrics::of(size);
			let (content, name) = if state.view == CalendarView::Schedule {
				(calendar::schedule_view(state, &metrics), "Schedule")
			} else if state.monthly() {
				(calendar::monthly_view(state, &metrics), "Month")
			} else if state.two_weekly() {
				(calendar::two_week_view(state, &metrics), "2 Weeks")
			} else {
				(calendar::weekly_view(state, &metrics), "Week")
			};
			let mut view_header = row![text(name).size(metrics.label()),]
				.spacing(12)
				.align_y(Alignment::Center);
			if state.weekly() && !state.monthly() {
				view_header = view_header.push(
					crate::ui::controls::toggler(state.config.calendar.weekly_task_list)
						.label("Show task list")
						.text_size(metrics.label())
						.on_toggle(|v0| {
							Message::Calendar(CalendarMessage::CalendarTaskListToggled(v0))
						}),
				);
			}
			let body: Element<'_, Message> =
				if state.weekly() && state.config.calendar.weekly_task_list {
					content
				} else {
					column![view_header.padding([4, 8]), content]
						.height(Fill)
						.into()
				};
			let mut layers = vec![body];
			if state.timeblocking.focus.is_some() && !state.calendar_details_open() {
				layers.push(timeblocking::focus_page(state, &metrics));
			}
			push_editor_dialogs(&mut layers, state, &metrics);
			if let Some((task, pointer)) = range_drag_ghost(state) {
				layers.push(drag_ghost(state, task, &metrics, pointer, size));
			}
			return container(iced::widget::stack(layers))
				.width(Fill)
				.height(Fill)
				.style(controls::surface)
				.into();
		}
		let mut panes = row![];
		let plan_width = if state.day_plan_active() {
			state.pane_width(Pane::PlanCalendar)
		} else {
			0.0
		};
		if state.day_plan_active() {
			let width = plan_width.min(size.width);
			let metrics = Metrics::of(Size::new(width, size.height));
			// Focus replaces the day timeline; Plan gets its own pane beside it.
			let pane = if state.timeblocking.focus.is_some() {
				timeblocking::focus_page(state, &metrics)
			} else {
				calendar::view(state, &metrics)
			};
			panes = panes.push(container(pane).width(width));
		}
		if state.timeblocking.block.is_some() {
			let width = state.config.views.time_block_width().min(size.width);
			let metrics = Metrics::of(Size::new(width, size.height));
			panes = panes.push(container(timeblocking::panel(state, &metrics)).width(width));
		}
		if state.calendar_details_open() {
			let block = if state.timeblocking.block.is_some() {
				state.config.views.time_block_width()
			} else {
				0.0
			};
			let width = state
				.config
				.views
				.detail_width()
				.min((size.width - block - plan_width).max(1.0));
			let metrics = Metrics::of(Size::new(width, size.height));
			panes = panes.push(container(calendar::details_pane(state, &metrics)).width(width));
		}
		let metrics = Metrics::of(size);
		let mut layers = vec![panes.height(Fill).into()];
		push_editor_dialogs(&mut layers, state, &metrics);
		if let Some((task, pointer)) = range_drag_ghost(state) {
			layers.push(drag_ghost(state, task, &metrics, pointer, size));
		}
		container(iced::widget::stack(layers))
			.width(Fill)
			.height(Fill)
			.style(controls::surface)
			.into()
	});
	let framed = window_frame(state, content.into(), "editor-body", state.editor_window);
	let Some(sidebar) = &state.sidebar else {
		return task_drop::host(framed);
	};
	task_drop::host(iced::widget::stack![
		framed,
		resize_handle::handle(
			ResizeEdge::Overlay,
			sidebar.side,
			resize_handle::Place::FromFar(0.0),
		)
	])
}

/// Add task dialogs belong to the main sidebar even while a planning window
/// is open. Keep the form's auxiliary dialogs (pickers, estimates, etc.) with it.
fn push_editor_dialogs<'a>(
	layers: &mut Vec<Element<'a, Message>>,
	state: &'a State,
	metrics: &Metrics,
) {
	if state.inbox.draft.is_none() {
		push_dialogs(layers, state, metrics);
	}
}

/// The calendar preview of the edited item's repeat, while it is open.
fn repeat_preview<'a>(state: &'a State, metrics: &Metrics) -> Option<Element<'a, Message>> {
	let draft = state.calendar.edit_draft.as_ref()?;
	Some(recurrence::preview(
		&draft.rule,
		draft.start.date_naive(),
		draft.repeat_preview?,
		state.config.calendar.first_day_of_week,
		metrics,
		|month| Message::EventEdit(crate::app::EventEditMessage::EventEditRepeatPreview(month)),
	))
}

/// Keep the dialog list shared so each host renders the same supporting dialogs.
fn push_dialogs<'a>(layers: &mut Vec<Element<'a, Message>>, state: &'a State, metrics: &Metrics) {
	if state.screen == Screen::Settings && state.reminders.editor.is_some() {
		layers.push(reminders::editor_overlay(state, metrics));
	}
	if state.screen == Screen::Settings && state.sleep_alarm_editor.is_some() {
		layers.push(sleep_alarms::editor_overlay(state, metrics));
	}
	if state.timeblocking.pending_recurring.is_some() {
		layers.push(timeblocking::recurring_confirmation(state, metrics));
	}
	if state.timeblocking.pending_join.is_some() {
		layers.push(timeblocking::join_confirmation(state, metrics));
	}
	if state.timeblocking.pending_into.is_some() {
		layers.push(timeblocking::into_confirmation(state, metrics));
	}
	if state.work_tracking.session_edit.is_some() {
		layers.push(timeblocking::session_editor(state, metrics));
	}
	if state.work_tracking.distraction_open {
		layers.push(timeblocking::distraction_overlay(state, metrics));
	}
	if state.brain_dump.open.is_some() {
		layers.push(brain_dump::editor_overlay(state, metrics));
	}
	if state.inbox.draft.is_some() {
		layers.push(inbox::add_something_overlay(state, metrics));
	}
	if state.task_editor().estimate_task.is_some() {
		layers.push(timeblocking::estimate_overlay(state, metrics));
	}
	if state.calendar.pending_delete.is_some() {
		layers.push(calendar::delete_confirmation(state, metrics));
	}
	if state.calendar.pending_move.is_some() {
		layers.push(calendar::move_confirmation(state, metrics));
	}
	if state.description_popup.is_some() {
		layers.push(description::overlay(state, metrics));
	}
	if state.habits.confirm_delete.is_some() {
		layers.push(habits::delete_confirmation(state, metrics));
	}
	if state.habits.day_dialog.is_some() {
		layers.push(habits::day_dialog(state, metrics));
	}
	layers.extend(repeat_preview(state, metrics));
	if let Some(picker) = &state.picker {
		layers.push(controls::overlay(
			picker,
			metrics,
			state.config.appearance.time_format,
			state.config.calendar.first_day_of_week,
			controls::clock_state(state, "date-picker:time"),
		));
	}
	if state.inbox.voice.debug_open {
		layers.push(crate::voice::debug_overlay(state, metrics));
	}
}

pub fn view(state: &State) -> Element<'_, Message> {
	let content = responsive(move |size| {
		// When the map belongs to the floating window the panel keeps showing
		// what it was: drawing the map in both would make the windows fight
		// over the browser's size and show each other's frames.
		if state.travel.map.active && !state.map_in_editor_window() {
			let map = crate::travel::map::view(state);
			if state.task_creation_window {
				// The dock normally accepts input only over its bottom-aligned
				// task card. The map replaces it and fills the entire surface.
				let bounds = |size: Size| {
					Message::System(SystemMessage::TaskPopoverBounds(
						iced::Rectangle::with_size(size),
					))
				};
				return iced::widget::sensor(map)
					.on_show(bounds)
					.on_resize(bounds)
					.into();
			}
			return map;
		}
		let metrics = Metrics::of(size);

		if state.task_creation_window {
			// The dock's plus offers the ways to add before any form opens.
			if state.inbox.draft.is_none() && state.popup == Some(Popup::NewMenu) {
				return inbox::dock_add_menu(state, &metrics);
			}
			let mut layers = vec![inbox::add_something_overlay(state, &metrics)];
			if state.task_editor().estimate_task.is_some() {
				layers.push(timeblocking::estimate_overlay(state, &metrics));
			}
			if state.description_popup.is_some() {
				layers.push(description::overlay(state, &metrics));
			}
			layers.extend(repeat_preview(state, &metrics));
			if let Some(picker) = &state.picker {
				layers.push(controls::overlay(
					picker,
					&metrics,
					state.config.appearance.time_format,
					state.config.calendar.first_day_of_week,
					controls::clock_state(state, "date-picker:time"),
				));
			}
			if state.inbox.voice.debug_open {
				layers.push(crate::voice::debug_overlay(state, &metrics));
			}
			return iced::widget::stack(layers).into();
		}

		if state.sidebar.is_some() && state.inbox.draft.is_some() {
			// Task creation replaces the whole sidebar, including navigation
			// and the add-task footer. Supporting dialogs stay above the form.
			let mut layers = Vec::new();
			push_dialogs(&mut layers, state, &metrics);
			return iced::widget::stack(layers).into();
		}

		let main_metrics = metrics;
		let nav_width = size.width;
		let nav_metrics = Metrics::of(size);

		let content: Element<'_, Message> = match (state.screen, metrics.breakpoint) {
			(Screen::Settings, _) => settings::view(state, &metrics),
			// The notepad takes the whole window for the same reason: it is
			// somewhere to write, not somewhere to watch the clock from.
			(Screen::Notes, _) => notes::view(state, &metrics),
			(Screen::People, _) => people::view(state, &metrics),
			(Screen::Alarms, _) => alarms::view(state, &metrics),
			(Screen::About, _) => about::view(&metrics),
			(Screen::Notepad, _) => notepad::view(state, &metrics),
			(Screen::BrainDump, _) => brain_dump::view(state, &metrics),
			(Screen::Overdue, _) => inbox::overdue(state, &main_metrics),
			(Screen::Inbox, _) => inbox::view(state, &main_metrics),
			(Screen::Today, _) => inbox::today(state, &main_metrics),
			(Screen::Triaged, _) => inbox::triaged(state, &main_metrics),
			(Screen::Backlog, _) => timeblocking::backlog(state, &main_metrics),
			(Screen::Routines, _) => routines::view(state, &main_metrics),
			(Screen::Life, _) => life::view(state, &metrics),
			(Screen::Travel, _) => travel::view(state, &main_metrics),
			(Screen::Habits, _) => habits::view(state, &main_metrics),
			(Screen::Calendar, _) => {
				row![container(calendar::view(state, &main_metrics)).width(Fill)].into()
			}
		};

		// The sleep strip, when sleep is being timed, sits under the
		// navigation as on the phone. Its slot is always there, so the
		// content below keeps its state when the strip comes and goes.
		let mut base = column![
			container(tabs(state, &nav_metrics)).width(Length::Fixed(nav_width)),
			sleep::strip(state).unwrap_or_else(|| Space::new().into()),
			content
		]
		.width(Fill)
		.height(Fill);
		// The bottom bar belongs to the main panel; floating editors never
		// participate in its layout.
		let footer_width = if state.sidebar.is_some() {
			let borders = 2.0 * state.frame_border_width(state.main_window);
			(state.calendar_width() - borders).max(1.0).min(size.width)
		} else {
			size.width
		};
		if state.sidebar.is_some() {
			base = base.push(panel_footer(
				state,
				Length::Fixed(footer_width),
				footer_width,
			));
		} else {
			base = base.push(panel_footer(state, Fill, size.width));
		}
		// Adding/removing a wrapper resets the state of all its descendants.
		// Keep one stack with the calendar first, and append active dialogs.
		let mut layers = vec![base.into()];
		let nav_folded = nav_fit(state, &nav_metrics).folded;
		match state.popup {
			// The menu hangs off the Plan button. On a narrow bar that button
			// lives in the Do/Plan popup, so the popup stays up underneath it.
			Some(Popup::ViewMenu) if nav_folded => {
				layers.push(do_plan_menu(state, &nav_metrics));
				layers.push(view_menu(state, &nav_metrics));
			}
			Some(Popup::ViewMenu) => layers.push(view_menu(state, &nav_metrics)),
			// The bar may have widened enough to show Do and Plan itself.
			Some(Popup::DoPlanMenu) if nav_folded => {
				layers.push(do_plan_menu(state, &nav_metrics));
			}
			Some(Popup::MoreMenu) => layers.push(more_menu::view(state, &nav_metrics)),
			Some(Popup::NewMenu) => layers.push(inbox::new_menu(&nav_metrics, footer_width)),
			_ => {}
		}
		if state.activity.open {
			layers.push(activity_log(state, &nav_metrics));
		}
		layers.extend(sleep::details(state, &metrics));
		// The day timeline lives in the main panel unless planning puts it
		// in the editor. Keep Focus in that same pane when a task opens beside it.
		if state.timeblocking.focus.is_some()
			&& (state.editor_window.is_none()
				|| (!state.day_plan_active() && !state.range_view_active()))
		{
			layers.push(timeblocking::focus_page(state, &metrics));
		}
		// Shared state is visible to both windows, but dialogs have one owner.
		// Add task creation stays in the sidebar, including its supporting dialogs.
		if state.editor_window.is_none() || state.inbox.draft.is_some() {
			push_dialogs(&mut layers, state, &metrics);
		}
		// The floating task card is drawn last so it is never hidden, and it is
		// only added while a task is actually in the air.
		if let Some(task) = state
			.timeblocking
			.dragging
			.as_deref()
			.and_then(|id| state.calendar.event(id))
			.filter(|_| {
				state.timeblocking.drag_pointer.is_some_and(|point| {
					state.timeblocking.drag_window.or(state.main_window) == state.main_window
						&& iced::Rectangle::with_size(state.main_size).contains(point)
				})
			}) {
			let pointer = state.timeblocking.drag_pointer.unwrap_or_default();
			// The sidebar body is inset from the window, and the pointer is in
			// window coordinates, so shift it into the view's own space.
			let inset = if state.sidebar.is_some() {
				let margin = state.screen_margin();
				iced::Point::new(margin, margin)
			} else {
				iced::Point::ORIGIN
			};
			layers.push(drag_ghost(
				state,
				task,
				&metrics,
				iced::Point::new(pointer.x - inset.x, pointer.y - inset.y),
				size,
			));
		}
		iced::widget::stack(layers).into()
	});
	if state.task_creation_window {
		return content.into();
	}
	let content = content.into();
	let body = window_frame(
		state,
		content,
		if state.sidebar.is_some() {
			"sidebar-body"
		} else {
			"application-body"
		},
		state.main_window,
	);
	if let Some(sidebar) = &state.sidebar {
		let margin = state.screen_margin();
		let framed = container(body).padding(margin).width(Fill).height(Fill);
		// The handle straddles the panel's inner edge, without spilling past
		// the window when the margin is too thin to hold half of it.
		let edge = margin + state.calendar_width();
		let grab = (edge - resize_handle::WIDTH / 2.0).min(edge + margin - resize_handle::WIDTH);
		iced::widget::stack![
			framed,
			resize_handle::handle(
				state.panel_edge(),
				sidebar.side,
				resize_handle::Place::FromAnchor(grab),
			)
		]
		.into()
	} else {
		body
	}
}

/// The shared border keeps the panel and every floating editor in sync.
fn window_frame<'a>(
	state: &State,
	content: Element<'a, Message>,
	id: &'static str,
	window: Option<iced::window::Id>,
) -> Element<'a, Message> {
	let radius = if state.sidebar.is_some() {
		state.config.views.panel_border_radius()
	} else {
		state.config.views.border_radius()
	};
	let content = container(content).width(Fill).height(Fill).clip(true);
	let body: Element<'_, Message> = {
		let border_width = state.frame_border_width(window);
		let border_color = state.config.views.border_color.0;
		let body_radius = (radius - border_width).max(0.0);

		let body = container(rounded_clip::rounded_clip(content, body_radius))
			.width(Fill)
			.height(Fill)
			.clip(true)
			.style(move |theme: &iced::Theme| container::Style {
				background: Some(theme.palette().background.into()),
				border: iced::Border {
					radius: body_radius.into(),
					..Default::default()
				},
				..Default::default()
			});
		container(body)
			.id(id)
			.width(Fill)
			.height(Fill)
			.clip(true)
			.padding(border_width)
			.style(move |_: &iced::Theme| container::Style {
				background: Some(border_color.into()),
				border: iced::Border {
					radius: radius.into(),
					..Default::default()
				},
				..Default::default()
			})
			.into()
	};
	body
}

fn range_drag_ghost(state: &State) -> Option<(&crate::calendar::Event, iced::Point)> {
	if drop_preview::hides_ghost(state) {
		return None;
	}
	let task = state
		.calendar
		.event(state.timeblocking.dragging.as_deref()?)?;
	let point = task_drop::range_position(
		state,
		state.timeblocking.drag_window.or(state.main_window)?,
		state.timeblocking.drag_pointer?,
	)?;
	Some((task, point))
}

/// Places the floating task card just under the pointer, clamped to the window
/// so it stays fully on screen.
fn drag_ghost<'a>(
	state: &'a State,
	task: &'a crate::calendar::Event,
	metrics: &Metrics,
	pointer: iced::Point,
	size: Size,
) -> Element<'a, Message> {
	/// How far the card trails the pointer, so the pointer reads as holding it.
	const OFFSET: f32 = 12.0;
	let width = (size.width - 24.0).clamp(160.0, 320.0);
	let left = (pointer.x + OFFSET)
		.min((size.width - width - 4.0).max(0.0))
		.max(0.0);
	let top = (pointer.y + OFFSET)
		.min((size.height - 80.0).max(0.0))
		.max(0.0);
	container(timeblocking::drag_ghost(state, task, metrics, width))
		.width(Fill)
		.height(Fill)
		.padding(Padding {
			top,
			left,
			..Padding::default()
		})
		.into()
}

/// Height of the bottom footer bar.
const PANEL_ACTION_HEIGHT: f32 = 26.0;

/// The Schedule destination opens the day panel.
pub fn calendar_view_label(_state: &State) -> &'static str {
	"Schedule"
}

/// The Plan button names the overview currently selected.
pub fn plan_view_label(state: &State) -> &'static str {
	planning_period_label(state.plan_view)
}

/// Button and menu wording for a planning period.
fn planning_period_label(view: CalendarView) -> &'static str {
	match view {
		CalendarView::Day => "Multi-day view",
		CalendarView::Week => "Week view",
		CalendarView::TwoWeek => "2 Weeks view",
		CalendarView::Month => "Month view",
		CalendarView::Schedule => "Schedule view",
	}
}

/// Task lists available beneath each planning period.
pub const TASKS_LABELS: [&str; 4] = ["Unfinished", "Inbox", "Today", "Backlog"];

/// The destinations kept inside the More menu.
pub const MORE_LABELS: [&str; 9] = [
	"Notepad",
	"Habits",
	"Notes",
	"People",
	"Travel",
	"Brain dump",
	"Routines",
	"Alarms",
	"About",
];

/// A little breathing room between the menu and the top of the window.
const TAB_TOP_MARGIN: f32 = 6.0;
/// The gap between the top menu and the planning submenus.
const TASKS_ROW_GAP: f32 = 2.0;

/// The least space between the left and right groups of the bar.
const TAB_GROUP_GAP: f32 = 8.0;

/// The navigation keeps one size at every width, so folding Do and Plan is
/// its only layout change. These match the Normal breakpoint's sizes.
const NAV_LABEL: f32 = 13.0;
const NAV_TAB_HEIGHT: f32 = 30.0;

/// How the navigation fits its width. Text, tabs and margins keep their
/// size; when Do and Plan do not fit they fold behind a calendar icon, and
/// the planning submenus take more rows.
#[derive(Debug, Clone, Copy, PartialEq)]
struct NavFit {
	folded: bool,
	/// Left and right margins, shared by the bar and its submenus so they
	/// line up.
	margin: f32,
}

fn nav_fit(state: &State, metrics: &Metrics) -> NavFit {
	let side = tab_height(metrics);
	// More, Life and Settings.
	let right = 3.0 * side + 2.0 * tab_gap(metrics);
	let margin = metrics.padding;
	let unfolded = do_plan_width(state, metrics) + TAB_GROUP_GAP + right + 2.0 * margin;
	NavFit {
		folded: unfolded > metrics.size.width,
		margin,
	}
}

/// Space to each side of a tab's label.
fn tab_pad(_metrics: &Metrics) -> f32 {
	6.0
}

/// Space between neighbouring tabs.
fn tab_gap(_metrics: &Metrics) -> f32 {
	4.0
}

/// The width a tab labelled `label` takes.
fn tab_width(label: &str, metrics: &Metrics) -> f32 {
	calendar::text_width_of(label, NAV_LABEL) + 2.0 * tab_pad(metrics)
}

/// The width Do and Plan take side by side.
fn do_plan_width(state: &State, metrics: &Metrics) -> f32 {
	// The arrow may come from a fallback font, which the measurement does not
	// look in, so it gets at least a generous glyph's width.
	let size = NAV_LABEL;
	let arrow = calendar::text_width_of("▾", size).max(size * 0.6) + 2.0 * (tab_pad(metrics) + 2.0);
	tab_width(calendar_view_label(state), metrics)
		+ tab_gap(metrics)
		+ tab_width(plan_view_label(state), metrics)
		+ 1.0
		+ arrow
}

fn is_task_screen(screen: Screen) -> bool {
	matches!(
		screen,
		Screen::Overdue | Screen::Inbox | Screen::Today | Screen::Triaged | Screen::Backlog
	)
}

/// The planning submenus on show beneath the bar, if any.
fn plan_subtabs(state: &State) -> Vec<(&'static str, PlanTab, Screen)> {
	let planning = state.range_view_active();
	if !planning && !is_task_screen(state.screen) {
		return Vec::new();
	}
	[
		("Schedule", PlanTab::Schedule, Screen::Calendar),
		("Unfinished", PlanTab::Overdue, Screen::Overdue),
		("Inbox", PlanTab::Inbox, Screen::Inbox),
		("Today", PlanTab::Today, Screen::Today),
		("Backlog", PlanTab::Backlog, Screen::Backlog),
	]
	.into_iter()
	.filter(|(_, target, _)| planning || *target != PlanTab::Schedule)
	.collect()
}

fn subtab_labels(state: &State) -> Vec<&'static str> {
	plan_subtabs(state)
		.into_iter()
		.map(|(label, _, _)| label)
		.collect()
}

/// How many submenus go on each row, so none runs past the window.
fn subtab_rows(labels: &[&str], metrics: &Metrics, margin: f32) -> Vec<usize> {
	let available = metrics.size.width - 2.0 * margin;
	let gap = tab_gap(metrics);
	let mut rows: Vec<usize> = Vec::new();
	let mut used = f32::INFINITY;
	for label in labels {
		let width = tab_width(label, metrics);
		match rows.last_mut() {
			Some(count) if used + gap + width <= available => {
				*count += 1;
				used += gap + width;
			}
			_ => {
				rows.push(1);
				used = width;
			}
		}
	}
	rows
}

/// A single row of navigation: Do and Plan on the left, then More, Life and
/// Settings as icons on the right. Text never shrinks; when Do and Plan do not
/// fit they fold behind a calendar icon that shows them in a popup.
///
/// Planning destinations show their submenus beneath the main row.
pub(crate) fn tabs<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let fit = nav_fit(state, metrics);
	let gap = tab_gap(metrics);
	let more_active = state.popup == Some(Popup::MoreMenu)
		|| matches!(
			state.screen,
			Screen::Notepad
				| Screen::Travel
				| Screen::Habits
				| Screen::Notes
				| Screen::People
				| Screen::BrainDump
				| Screen::Routines
				| Screen::Alarms
				| Screen::About
		);

	let left: Element<'a, Message> = if fit.folded {
		let planning = state.range_view_active();
		let active = state.popup == Some(Popup::DoPlanMenu)
			|| (!planning && state.screen == Screen::Calendar)
			|| plan_active(state);
		icon_tab(
			nav_icon::Icon::Calendar,
			"Calendars and tasks",
			"nav-do-plan",
			active,
			Message::Navigation(NavigationMessage::DoPlanMenuToggled),
			metrics,
		)
	} else {
		do_and_plan(state, metrics, false)
	};
	let more = icon_tab(
		nav_icon::Icon::Masonry,
		"More",
		"nav-more",
		more_active,
		Message::Navigation(NavigationMessage::MoreMenuToggled),
		metrics,
	);
	let life = icon_tab(
		nav_icon::Icon::Tree,
		"Life",
		"nav-life",
		state.screen == Screen::Life,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Life)),
		metrics,
	);
	let settings = icon_tab(
		nav_icon::Icon::Settings,
		"Settings",
		"nav-settings",
		state.screen == Screen::Settings,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Settings)),
		metrics,
	);

	let bar = container(
		row![
			container(left).width(Fill),
			row![more, life, settings].spacing(gap),
		]
		.spacing(TAB_GROUP_GAP)
		.align_y(Center),
	)
	.padding(Padding {
		left: fit.margin,
		right: fit.margin,
		top: TAB_TOP_MARGIN,
		bottom: 0.0,
	})
	.width(Fill);

	// The whole navigation is one card pinned to the top of the window.
	let bar_card = |content: Element<'a, Message>| -> Element<'a, Message> {
		container(content)
			.padding(Padding {
				bottom: TAB_TOP_MARGIN,
				..Padding::ZERO
			})
			.width(Fill)
			.style(|theme: &iced::Theme| container::Style {
				border: iced::Border {
					radius: 0.0.into(),
					..controls::card_surface(theme).border
				},
				..controls::card_surface(theme)
			})
			.into()
	};
	let subtabs = plan_subtabs(state);
	if subtabs.is_empty() {
		return bar_card(bar.into());
	}

	let labels: Vec<&str> = subtabs.iter().map(|(label, _, _)| *label).collect();
	let mut rows = column![].spacing(TASKS_ROW_GAP);
	let mut items = subtabs.into_iter();
	for count in subtab_rows(&labels, metrics, fit.margin) {
		rows = rows.push(
			row(items.by_ref().take(count).map(|(label, target, screen)| {
				tab(
					label,
					state.screen == screen,
					Message::Navigation(NavigationMessage::PlanTabSelected(target)),
					metrics,
				)
			}))
			.spacing(gap),
		);
	}

	bar_card(
		column![
			bar,
			container(rows).id("plan-tabs").padding(Padding {
				left: fit.margin,
				right: fit.margin,
				top: TASKS_ROW_GAP,
				bottom: 0.0,
			}),
		]
		.width(Fill)
		.into(),
	)
}

/// Whether Plan is lit: its menu is open, or a planning view is on show.
fn plan_active(state: &State) -> bool {
	state.popup == Some(Popup::ViewMenu)
		|| state.range_view_active()
		|| is_task_screen(state.screen)
}

/// Do, then Plan with the arrow that opens its menu. `stacked` puts Plan
/// beneath Do, so the pair fits the calendar icon's popup in a narrow window.
fn do_and_plan<'a>(state: &'a State, metrics: &Metrics, stacked: bool) -> Element<'a, Message> {
	let do_tab = tab(
		calendar_view_label(state),
		!state.range_view_active() && state.screen == Screen::Calendar,
		Message::Navigation(NavigationMessage::ScreenSelected(Screen::Calendar)),
		metrics,
	);
	let active = plan_active(state);
	let size = NAV_LABEL;
	let pad = tab_pad(metrics);
	let plan = container(
		row![
			button(
				text(plan_view_label(state))
					.size(size)
					.wrapping(text::Wrapping::None)
					.center()
			)
			.height(tab_height(metrics))
			.padding(Padding::from([0.0, pad]))
			.on_press(plan_view_message(state.plan_view))
			.style(view_half_style(active)),
			iced::widget::rule::vertical(1),
			container(
				button(text("▾").size(size).center())
					.height(tab_height(metrics))
					.padding(Padding::from([0.0, pad + 2.0]))
					.on_press(Message::Navigation(NavigationMessage::ViewMenuToggled))
					.style(view_half_style(active)),
			)
			.id("plan-menu-toggle"),
		]
		.height(tab_height(metrics))
		.align_y(Center),
	)
	.id("plan-switch")
	.style(view_button_style(active));
	if stacked {
		column![do_tab, plan].spacing(tab_gap(metrics)).into()
	} else {
		row![do_tab, plan]
			.spacing(tab_gap(metrics))
			.align_y(Center)
			.into()
	}
}

/// The height `tabs` takes, including planning submenus when shown.
fn tabs_height(state: &State, metrics: &Metrics) -> f32 {
	let margin = nav_fit(state, metrics).margin;
	let rows = subtab_rows(&subtab_labels(state), metrics, margin).len() as f32;
	TAB_TOP_MARGIN
		+ tab_height(metrics)
		+ rows * (TASKS_ROW_GAP + tab_height(metrics))
		+ TAB_TOP_MARGIN
}

fn tab_height(_metrics: &Metrics) -> f32 {
	NAV_TAB_HEIGHT
}

/// An icon destination with the same hit area and active style as the tabs.
fn icon_tab<'a>(
	icon: nav_icon::Icon,
	label: &'static str,
	id: &'static str,
	active: bool,
	message: Message,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let side = tab_height(metrics);
	let size = (side - 4.0).clamp(12.0, 18.0);
	container(
		tooltip(
			button(
				container(nav_icon::view(icon, size, active))
					.center_x(side)
					.center_y(side),
			)
			.padding(0)
			.on_press(message)
			.style(controls::nav(active)),
			text(label).size(12),
			tooltip::Position::Bottom,
		)
		.style(controls::surface),
	)
	.id(id)
	.into()
}

/// One tab, lit when it is the page on show.
fn tab<'a>(
	label: &'a str,
	active: bool,
	message: Message,
	metrics: &Metrics,
) -> Element<'a, Message> {
	button(
		text(label)
			.size(NAV_LABEL)
			.wrapping(text::Wrapping::None)
			.center(),
	)
	.height(tab_height(metrics))
	.padding(Padding::from([0.0, tab_pad(metrics)]))
	.on_press(message)
	.style(controls::nav(active))
	.into()
}

/// The shared background, border and shadow behind both halves of the switcher.
fn view_button_style(active: bool) -> impl Fn(&iced::Theme) -> container::Style {
	move |theme: &iced::Theme| {
		let palette = theme.extended_palette();
		let base = if active {
			palette.primary.base
		} else {
			palette.background.weakest
		};

		container::Style {
			background: Some(base.color.into()),
			text_color: Some(base.text),
			border: iced::Border {
				color: palette.background.strong.color.scale_alpha(0.65),
				width: 1.0,
				radius: controls::RADIUS_CONTROL.into(),
			},
			shadow: controls::shadow(theme, 0.1, 1.0, 3.0),
			..Default::default()
		}
	}
}

/// A transparent button half that tints when hovered or pressed, so each side
/// of the switcher responds on its own without breaking the shared shape.
fn view_half_style(active: bool) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
	move |theme: &iced::Theme, status: button::Status| {
		let palette = theme.extended_palette();
		let base = if active {
			palette.primary.base
		} else {
			palette.background.weakest
		};
		let background = match status {
			button::Status::Hovered if active => Some(iced::Color::WHITE.scale_alpha(0.08).into()),
			button::Status::Hovered => Some(iced::Color::BLACK.scale_alpha(0.05).into()),
			button::Status::Pressed => Some(iced::Color::BLACK.scale_alpha(0.10).into()),
			_ => None,
		};

		button::Style {
			background,
			text_color: base.text,
			..Default::default()
		}
	}
}

/// Both halves use the same action for the remembered planning period.
fn plan_view_message(view: CalendarView) -> Message {
	match view {
		CalendarView::Day => Message::Navigation(NavigationMessage::PlanDaySelected),
		CalendarView::Week => Message::Calendar(CalendarMessage::CalendarModeSelected(true)),
		CalendarView::TwoWeek => Message::Calendar(CalendarMessage::CalendarTwoWeekViewSelected),
		CalendarView::Month => Message::Calendar(CalendarMessage::CalendarMonthViewSelected),
		CalendarView::Schedule => Message::Calendar(CalendarMessage::CalendarScheduleViewSelected),
	}
}

/// The Plan menu selects a planning range without toggling it off.
fn view_menu<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill))
		.on_press(Message::Navigation(NavigationMessage::ViewMenuToggled));

	let mut panel = column![].spacing(2.0).width(Fill);
	for view in [
		CalendarView::Day,
		CalendarView::Week,
		CalendarView::TwoWeek,
		CalendarView::Month,
		CalendarView::Schedule,
	] {
		let selected = state.plan_view == view;
		let message = plan_view_message(view);
		panel = panel.push(
			button(
				text(planning_period_label(view))
					.size(metrics.label())
					.align_x(Alignment::Start)
					.width(Fill),
			)
			.width(Fill)
			.on_press(message)
			.style(crate::ui::controls::nav(selected)),
		);
	}

	let width = plan_menu_width(metrics);
	let card = container(panel)
		.id("plan-menu")
		.width(Length::Fixed(width))
		.padding(POPUP_PAD)
		.style(crate::ui::controls::surface);

	let folded = nav_fit(state, metrics).folded;
	let mut left = plan_button_x(state, metrics);
	let room = (metrics.size.width - width).max(0.0);
	if left > room {
		left = room;
	}
	// Under the Do/Plan popup when that popup is what holds the button.
	let top = tabs_height(state, metrics)
		+ metrics.spacing
		+ if folded {
			2.0 * tab_height(metrics) + tab_gap(metrics) + 2.0 * POPUP_PAD + metrics.spacing
		} else {
			0.0
		};
	let layers: Vec<Element<'a, Message>> = vec![dismiss.into(), below_nav(top, left, card.into())];
	iced::widget::stack(layers).into()
}

/// Width of the Plan menu: wide enough for the longest "… view" label, and
/// never wider than the window.
fn plan_menu_width(metrics: &Metrics) -> f32 {
	let longest = [
		CalendarView::Day,
		CalendarView::Week,
		CalendarView::TwoWeek,
		CalendarView::Month,
		CalendarView::Schedule,
	]
	.into_iter()
	.map(|view| calendar::text_width_of(planning_period_label(view), metrics.label()))
	.fold(0.0_f32, f32::max);
	// The row's own padding, plus the card padding on either side.
	let wanted = longest + 20.0 + 2.0 * POPUP_PAD;
	let limit = (metrics.size.width - 8.0).max(1.0);
	wanted.min(limit)
}

/// Do and Plan, shown from the calendar icon when the bar has no room for them.
fn do_plan_menu<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill))
		.on_press(Message::Navigation(NavigationMessage::DoPlanMenuToggled));
	let card = container(do_and_plan(state, metrics, true))
		.id("do-plan-menu")
		.padding(POPUP_PAD)
		.style(crate::ui::controls::surface);
	let layers: Vec<Element<'a, Message>> = vec![
		dismiss.into(),
		below_nav(
			tabs_height(state, metrics) + metrics.spacing,
			nav_fit(state, metrics).margin,
			card.into(),
		),
	];
	iced::widget::stack(layers).into()
}

/// Padding inside a navigation popup card.
const POPUP_PAD: f32 = 6.0;

/// The Plan button's left edge: after Schedule in the bar, or beneath
/// Schedule inside the Do/Plan popup when the bar is folded.
fn plan_button_x(state: &State, metrics: &Metrics) -> f32 {
	let fit = nav_fit(state, metrics);
	if fit.folded {
		fit.margin + POPUP_PAD
	} else {
		fit.margin + tab_width(calendar_view_label(state), metrics) + tab_gap(metrics)
	}
}

/// Places a popup card `left` pixels from the window edge, `top` pixels down.
fn below_nav<'a>(top: f32, left: f32, card: Element<'a, Message>) -> Element<'a, Message> {
	column![
		Space::new().height(top),
		container(row![iced::widget::opaque(card), Space::new().width(Fill)])
			.padding(Padding {
				left,
				..Default::default()
			})
			.width(Fill),
	]
	.width(Fill)
	.align_x(Alignment::Start)
	.into()
}

/// The footer's pictures, each in its own ink. The hand is filled in, the
/// way an emoji's is.
#[derive(Clone, Copy)]
enum FooterIcon {
	Logs,
	Multimedia,
	Manual,
}

impl iced::widget::canvas::Program<Message> for FooterIcon {
	type State = ();

	fn draw(
		&self,
		_state: &(),
		renderer: &iced::Renderer,
		theme: &iced::Theme,
		bounds: iced::Rectangle,
		_cursor: iced::mouse::Cursor,
	) -> Vec<iced::widget::canvas::Geometry> {
		use iced::widget::canvas::{self, Frame, LineCap, LineJoin, Path, Stroke};
		let mut frame = Frame::new(renderer, bounds.size());
		let scale = bounds.width.min(bounds.height) / 24.0;
		let dark = theme.extended_palette().is_dark;
		let (picture, color) = match self {
			FooterIcon::Logs => (footer::LOGS, footer::logs_color(dark)),
			FooterIcon::Multimedia => (footer::MULTIMEDIA, footer::multimedia_color(dark)),
			FooterIcon::Manual => (footer::MANUAL, footer::manual_color(dark)),
		};
		if let FooterIcon::Manual = self {
			let palm = Path::new(|builder| {
				for (index, (x, y)) in footer::outline(footer::MANUAL_PALM).into_iter().enumerate()
				{
					let point = iced::Point::new(x * scale, y * scale);
					if index == 0 {
						builder.move_to(point);
					} else {
						builder.line_to(point);
					}
				}
				builder.close();
			});
			frame.fill(&palm, footer::MANUAL_FILL);
		}
		let stroke = Stroke {
			style: canvas::Style::Solid(color),
			width: 2.0 * scale,
			line_cap: LineCap::Round,
			line_join: LineJoin::Round,
			..Default::default()
		};
		for shape in picture {
			frame.stroke(&more_menu::path(*shape, scale), stroke);
		}
		vec![frame.into_geometry()]
	}
}

fn footer_icon<'a>(icon: FooterIcon, size: f32) -> Element<'a, Message> {
	iced::widget::canvas(icon).width(size).height(size).into()
}

fn footer_divider(theme: &iced::Theme) -> iced::widget::rule::Style {
	iced::widget::rule::Style {
		color: theme.extended_palette().background.strong.color,
		radius: 0.0.into(),
		fill_mode: iced::widget::rule::FillMode::Full,
		snap: true,
	}
}

/// The bottom action bar: background activity / Logs on the left, beside
/// the two New buttons, a picture for multimedia entry and a hand for manual
/// entry. The picture opens a list of the ways to add, rising from the footer.
/// Its words are the size of the navigation's, and its pictures nearly fill
/// the bar's height.
fn panel_footer<'a>(state: &State, width: Length, available_width: f32) -> Element<'a, Message> {
	let compact = available_width < 320.0;
	let font_size = NAV_LABEL;
	let icon_size = if compact { 16.0 } else { 18.0 };
	let gap = if compact { 4.0 } else { 6.0 };
	let pad = if compact { [0, 4] } else { [0, 6] };

	let entry_button = |id: &'static str, icon, tip: &'static str, message| {
		let content = row![
			footer_icon(icon, icon_size),
			text(footer::NEW_LABEL)
				.size(font_size)
				.wrapping(text::Wrapping::None),
		]
		.spacing(gap)
		.align_y(Alignment::Center);
		container(
			tooltip(
				button(
					container(content)
						.clip(true)
						.width(Fill)
						.height(Fill)
						.center_x(Fill)
						.center_y(Fill),
				)
				.width(Fill)
				.height(Fill)
				.padding(pad)
				.style(crate::ui::controls::footer_neutral)
				.on_press(message),
				text(tip).size(12),
				tooltip::Position::Top,
			)
			.style(crate::ui::controls::surface),
		)
		.id(id)
		.width(Fill)
		.height(Fill)
	};

	let buttons = row![
		activity_button(state, font_size, icon_size, gap, pad),
		Space::new().width(1),
		entry_button(
			"panel-add-multimedia",
			FooterIcon::Multimedia,
			footer::MULTIMEDIA_TIP,
			Message::Navigation(NavigationMessage::NewMenuToggled),
		),
		Space::new().width(1),
		entry_button(
			"panel-add-task",
			FooterIcon::Manual,
			footer::MANUAL_TIP,
			Message::Inbox(crate::inbox::Action::NewTask),
		),
	]
	.spacing(0)
	.width(Fill)
	.height(Fill)
	.align_y(Alignment::Center);
	// The dividers lie over the buttons, in a row of the same widths. Drawn
	// between them, one could vanish under the next button's fill when the
	// thirds fall between pixels.
	let segment = || Space::new().width(Fill).height(Fill);
	let divider = || iced::widget::rule::vertical(1).style(footer_divider);
	let dividers = row![segment(), divider(), segment(), divider(), segment()]
		.width(Fill)
		.height(Fill);

	container(
		column![
			iced::widget::rule::horizontal(1).style(footer_divider),
			iced::widget::stack![buttons, dividers],
		]
		.spacing(0)
		.width(Fill)
		.height(Fill),
	)
	.id("panel-footer")
	.width(width)
	.height(PANEL_ACTION_HEIGHT)
	.into()
}

/// The foot of the panel's left side: what is happening in the background,
/// or "Logs" when nothing is. It opens the log either way, as its tooltip
/// says. A failure left unread tints the button until that press.
fn activity_button<'a>(
	state: &State,
	font_size: f32,
	icon_size: f32,
	gap: f32,
	pad: [u16; 2],
) -> Element<'a, Message> {
	let unseen = state.activity.unseen_failure;
	let label = text(state.activity.label().to_owned())
		.size(font_size)
		.wrapping(text::Wrapping::None);
	let content = row![footer_icon(FooterIcon::Logs, icon_size), label]
		.spacing(gap)
		.align_y(Alignment::Center);
	let button = button(
		container(content)
			.clip(true)
			.width(Fill)
			.height(Fill)
			.center_x(Fill)
			.center_y(Fill),
	)
	.width(Fill)
	.height(Fill)
	.padding(pad)
	.style(move |theme: &iced::Theme, status| {
		if unseen {
			crate::ui::controls::footer_alert(theme, status)
		} else {
			crate::ui::controls::footer_neutral(theme, status)
		}
	})
	.on_press(Message::Navigation(NavigationMessage::ActivityLogToggled));
	container(
		tooltip(
			button,
			text(footer::LOGS_TIP).size(12),
			tooltip::Position::Top,
		)
		.style(crate::ui::controls::surface),
	)
	.id("activity-status")
	.width(Fill)
	.height(Fill)
	.into()
}

/// The log of background work, in a card rising from the foot of the panel.
fn activity_log<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let dismiss = mouse_area(container(Space::new()).width(Fill).height(Fill))
		.on_press(Message::Navigation(NavigationMessage::ActivityLogToggled));
	let time_format = state.config.appearance.time_format;

	let mut entries = column![].spacing(6.0).width(Fill);
	let mut empty = true;
	for entry in state.activity.log() {
		empty = false;
		let time = crate::calendar::time_format::clock(entry.at, time_format);
		let what = if entry.repeats > 1 {
			format!("{} (×{})", entry.text, entry.repeats)
		} else {
			entry.text.clone()
		};
		let what = text(what).size(metrics.label()).width(Fill);
		let what = if entry.failed {
			what.style(text::danger)
		} else {
			what
		};
		entries = entries.push(
			row![
				text(time)
					.size(metrics.label() - 1.0)
					.style(text::secondary)
					.wrapping(text::Wrapping::None),
				what,
			]
			.spacing(8.0),
		);
	}
	if empty {
		entries = entries.push(
			text("Nothing has happened yet.")
				.size(metrics.label())
				.style(text::secondary),
		);
	}

	let panel = column![
		text("Logs").size(metrics.label() + 2.0).font(iced::Font {
			weight: iced::font::Weight::Bold,
			..iced::Font::DEFAULT
		}),
		container(crate::ui::controls::scrollable(entries).width(Fill))
			.max_height((metrics.size.height * 0.6).max(120.0)),
	]
	.spacing(8.0)
	.width(Fill);

	let card = container(panel)
		.id("activity-log")
		.width(Fill)
		.padding(10.0)
		.style(crate::ui::controls::surface);

	let aligned = column![
		Space::new().height(Fill),
		container(iced::widget::opaque(card))
			.padding(Padding {
				bottom: PANEL_ACTION_HEIGHT,
				..Default::default()
			})
			.width(Fill),
	]
	.width(Fill)
	.height(Fill);

	let layers: Vec<Element<'a, Message>> = vec![dismiss.into(), aligned.into()];
	iced::widget::stack(layers).into()
}
