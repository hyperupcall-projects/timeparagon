//! The Wayland side panel is itself a layer surface, not a normal window
//! paired with a reservation helper. Translate the app's window tasks at this
//! boundary so its UI, IPC lifecycle, and background work remain shared.
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::time::{Duration, Instant};

use iced::{Element, Subscription, Task, window};
use iced_layershell::actions::{
	LayerShellCustomAction as LayerAction, LayerShellCustomActionWithId,
};
use iced_layershell::reexport::{
	Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_runtime::futures::futures::channel::oneshot;
use iced_runtime::{Action, window::Action as WindowAction};

use super::Side;
use crate::app::{self, State};
use crate::config::ViewSettings;

#[derive(Debug)]
enum Message {
	App(app::Message),
	Runtime(Action<app::Message>),
	Layer(LayerShellCustomActionWithId),
	Opened(window::Id, iced::Size),
	Focused(window::Id),
	Unfocused(window::Id),
	PopoverPolled,
}

impl TryFrom<Message> for LayerShellCustomActionWithId {
	type Error = Message;

	fn try_from(message: Message) -> Result<Self, Self::Error> {
		match message {
			Message::Layer(action) => Ok(action),
			message => Err(message),
		}
	}
}

struct Panel {
	app: State,
	id: Option<window::Id>,
	width: u32,
	/// A throwaway surface stretched across the screen to learn its width,
	/// which Wayland does not otherwise tell a client.
	probe: Option<window::Id>,
	opening: BTreeMap<window::Id, oneshot::Sender<window::Id>>,
	commands: Option<std::sync::mpsc::Receiver<PopoverCommand>>,
	created: Option<
		smithay_client_toolkit::reexports::calloop::channel::Sender<
			Result<crate::calendar::Event, String>,
		>,
	>,
	/// When the dock's plus was last pressed.
	pressed_at: Option<Instant>,
	/// When the popover last closed for losing the keyboard, and what it was
	/// showing then.
	blurred: Option<(Instant, Showing)>,
}

/// What the dock's popover is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Showing {
	Nothing,
	/// The list of ways to add that the dock's plus opens.
	Menu,
	/// The form for adding something.
	Form,
}

fn showing(app: &State) -> Showing {
	if app.inbox.draft.is_some() {
		Showing::Form
	} else if app.popup == Some(app::Popup::NewMenu) {
		Showing::Menu
	} else {
		Showing::Nothing
	}
}

/// Clicking the dock's plus gives the dock the keyboard, which closes the
/// popover. The two arrive from different connections in either order, so
/// a press and a loss of focus this close together are taken as one click.
const CLICK_GRACE: Duration = Duration::from_millis(400);

enum PopoverCommand {
	Toggle,
	Stop,
}

/// A warm editor runtime owned by the dock, with no child process or per-click startup.
pub struct TaskPopover(std::sync::mpsc::Sender<PopoverCommand>);
impl TaskPopover {
	/// The dock's plus was pressed: the list of ways to add opens, in place
	/// of any form that was open, or closes if it was already open.
	pub fn toggle(&self) {
		if self.0.send(PopoverCommand::Toggle).is_err() {
			log::error!("dock task editor runtime is no longer running");
		}
	}
}
impl Drop for TaskPopover {
	fn drop(&mut self) {
		let _ = self.0.send(PopoverCommand::Stop);
	}
}

pub fn spawn_task_popover(
	created: smithay_client_toolkit::reexports::calloop::channel::Sender<
		Result<crate::calendar::Event, String>,
	>,
) -> std::io::Result<TaskPopover> {
	let (tx, rx) = std::sync::mpsc::channel();
	std::thread::Builder::new()
		.name("dock-task-editor".into())
		.spawn(move || {
			if let Err(error) = run_surface(true, Some((rx, created))) {
				log::error!("dock task editor stopped: {error}");
			}
		})?;
	Ok(TaskPopover(tx))
}

// Keep the compositor-provided geometry while hidden. A 1px height with
// top/bottom anchors and margins is invalid on KWin and closes the surface.
fn clear_input(id: window::Id) -> Task<Message> {
	layer(
		id,
		LayerAction::SetInputRegion(iced_layershell::actions::ActionCallback::new(|_| {})),
	)
}

/// Answers a press of the dock's plus. Over nothing it opens the list of
/// ways to add, over a form it goes back to that list, and over the list it
/// puts it away.
fn plus_pressed(panel: &mut Panel, now: Instant) -> Task<Message> {
	panel.pressed_at = Some(now);
	// What was showing before the click itself took it away.
	let before = match panel.blurred.take() {
		Some((at, before)) if now.saturating_duration_since(at) < CLICK_GRACE => before,
		_ => showing(&panel.app),
	};
	log::debug!(
		"dock plus pressed (surface={:?}, showing={before:?})",
		panel.id
	);
	match before {
		Showing::Menu => close(panel),
		// A task being saved stays up to show whether the save worked.
		_ if panel
			.app
			.inbox
			.draft
			.as_ref()
			.is_some_and(|draft| draft.saving) =>
		{
			Task::none()
		}
		Showing::Form | Showing::Nothing => {
			// Opened first, so the form closing does not hide the surface.
			panel.app.popup = Some(app::Popup::NewMenu);
			let cancel = if panel.app.inbox.draft.is_some() {
				update_app(panel, app::Message::Inbox(crate::inbox::Action::Cancel))
			} else {
				Task::none()
			};
			// Layout will report the visible menu's bounds. Keep the rest of
			// the surface click-through, including while it is opening.
			let focus = panel
				.id
				.map(|id| {
					layer(
						id,
						LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::Exclusive),
					)
				})
				.unwrap_or_else(Task::none);
			Task::batch([cancel, focus])
		}
	}
}

/// Puts away whatever the popover is showing.
fn close(panel: &mut Panel) -> Task<Message> {
	match showing(&panel.app) {
		Showing::Nothing => Task::none(),
		Showing::Menu => update_app(
			panel,
			app::Message::Navigation(app::NavigationMessage::PopupDismissed),
		),
		Showing::Form => update_app(panel, app::Message::Inbox(crate::inbox::Action::Cancel)),
	}
}

/// The popover lost the keyboard: it closes, unless that was the dock's plus
/// being pressed, which says itself what is to happen.
fn blurred(panel: &mut Panel, now: Instant) -> Task<Message> {
	if panel
		.pressed_at
		.is_some_and(|at| now.saturating_duration_since(at) < CLICK_GRACE)
	{
		return Task::none();
	}
	let before = showing(&panel.app);
	if before == Showing::Nothing {
		return Task::none();
	}
	panel.blurred = Some((now, before));
	close(panel)
}

fn anchor(side: Side) -> Anchor {
	Anchor::Top
		| Anchor::Bottom
		| match side {
			Side::Left => Anchor::Left,
			Side::Right => Anchor::Right,
		}
}

/// Place the shared task editor against the inner edge of the dock.
fn task_popover(views: &ViewSettings) -> (Anchor, (u32, u32), (i32, i32, i32, i32)) {
	use crate::config::DockSide;
	let dock = crate::dock::config::DockConfig::load(views);
	let gap = dock.popup_gap as i32;
	let inset = dock.screen_margin as i32;
	let thickness = dock.width as i32 + gap;
	// With zone 0 the compositor excludes desktop panels and the dock's own
	// reservation. Only add the remaining gap; adding its width again would
	// move the card away from the strip.
	let left = if dock.reserve_space {
		gap - dock.right_margin as i32
	} else {
		dock.left_margin as i32 + thickness
	};
	let right = if dock.reserve_space {
		gap - dock.left_margin as i32
	} else {
		dock.right_margin as i32 + thickness
	};
	let horizontal_edge = if dock.reserve_space { gap } else { thickness };
	match dock.side {
		DockSide::Left => (
			Anchor::Top | Anchor::Bottom | Anchor::Left,
			(440, 0),
			(inset, 0, inset, left),
		),
		DockSide::Right => (
			Anchor::Top | Anchor::Bottom | Anchor::Right,
			(440, 0),
			(inset, right, inset, 0),
		),
		DockSide::Top => (
			Anchor::Top | Anchor::Bottom | Anchor::Right,
			(440, 0),
			(horizontal_edge, dock.right_margin as i32, inset, 0),
		),
		DockSide::Bottom => (
			Anchor::Top | Anchor::Bottom | Anchor::Right,
			(440, 0),
			(inset, dock.right_margin as i32, horizontal_edge, 0),
		),
	}
}

fn editor_window_margin(panel: &Panel) -> (i32, i32, i32, i32) {
	let inset = panel.app.screen_margin().round() as i32;
	let top = crate::ui::editor_window_top(&panel.app).round() as i32;
	// The panel already contains a trailing gutter equal to `inset`.
	// Start at the surface edge to keep that same gap beside the editor.
	// Zone 0 already accounts for the panel when it reserves space.
	let offset = if panel.app.config.views.panel_reserve_space {
		0
	} else {
		panel.width as i32
	};
	match panel.app.sidebar.as_ref().map_or(Side::Left, |s| s.side) {
		Side::Left => (top, 0, inset, offset),
		Side::Right => (top, offset, inset, 0),
	}
}

/// Opens [`Panel::probe`]: one pixel tall, on the panel's output, beneath
/// everything and ignoring other surfaces' reserved space, so the width the
/// compositor gives it is the whole screen's.
fn measure_screen(panel: &mut Panel) -> Task<Message> {
	if panel.probe.is_some() {
		return Task::none();
	}
	let id = window::Id::unique();
	panel.probe = Some(id);
	layer(
		id,
		LayerAction::NewLayerShell {
			id,
			settings: NewLayerShellSettings {
				size: Some((0, 1)),
				layer: Layer::Background,
				anchor: Anchor::Top | Anchor::Left | Anchor::Right,
				exclusive_zone: Some(-1),
				margin: Some((0, 0, 0, 0)),
				keyboard_interactivity: KeyboardInteractivity::None,
				output_option: OutputOption::LastOutput,
				events_transparent: true,
				namespace: Some("timeparagon-measure".to_owned()),
			},
		},
	)
}

fn exclusive_zone(views: &ViewSettings, width: u32) -> i32 {
	if views.panel_reserve_space {
		width.min(i32::MAX as u32) as i32
	} else {
		0
	}
}

fn layer(id: window::Id, action: LayerAction) -> Task<Message> {
	// New surfaces do not yet have a runtime window to address. Their new
	// iced ID belongs inside the action, not in its target-window field.
	let target = if matches!(action, LayerAction::NewLayerShell { .. }) {
		None
	} else {
		Some(id)
	};
	Task::done(Message::Layer(LayerShellCustomActionWithId::new(
		target, action,
	)))
}

/// Keep all async outputs and side effects, including chained tasks and their
/// response channels. The layer backend does not implement iced's Open/Resize
/// window actions, so these are handled here instead of silently dropped.
fn adapt(task: Task<app::Message>) -> Task<Message> {
	match iced_runtime::task::into_stream(task) {
		Some(stream) => Task::run(stream, Message::Runtime),
		None => Task::none(),
	}
}

fn update_app(panel: &mut Panel, message: app::Message) -> Task<Message> {
	let previous = panel.app.config.views.panel_reserve_space;
	let previous_width = panel.width;
	let previous_top = crate::ui::editor_window_top(&panel.app);
	if let app::Message::System(app::SystemMessage::WindowResized(id, size)) = &message
		&& Some(*id) == panel.id
	{
		panel.width = size.width.round().max(1.0) as u32;
	}
	let closed = match &message {
		app::Message::System(app::SystemMessage::WindowClosed(id)) => Some(*id),
		_ => None,
	};
	let was_open = showing(&panel.app) != Showing::Nothing;
	let task = if panel.commands.is_some() {
		if let app::Message::Inbox(action) = message {
			if let crate::inbox::Action::Created(Ok(event)) = &action
				&& let Some(created) = &panel.created
			{
				let _ = created.send(Ok(event.clone()));
			}
			crate::inbox::update(&mut panel.app, action)
		} else {
			app::update(&mut panel.app, message)
		}
	} else {
		app::update(&mut panel.app, message)
	};
	app::errors::capture(&mut panel.app);
	let hide = if panel.commands.is_some() && was_open && showing(&panel.app) == Showing::Nothing {
		panel
			.id
			.map(|id| {
				layer(
					id,
					LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::None),
				)
				.chain(clear_input(id))
			})
			.unwrap_or_else(Task::none)
	} else {
		Task::none()
	};
	if closed == panel.id {
		panel.id = None;
	}
	let reservation = if !panel.app.task_creation_window
		&& (previous != panel.app.config.views.panel_reserve_space || previous_width != panel.width)
	{
		panel
			.id
			.map(|id| {
				layer(
					id,
					LayerAction::ExclusiveZoneChange(exclusive_zone(
						&panel.app.config.views,
						panel.width,
					)),
				)
			})
			.unwrap_or_else(Task::none)
	} else {
		Task::none()
	};
	let placement = if previous != panel.app.config.views.panel_reserve_space
		|| previous_width != panel.width
		|| previous_top != crate::ui::editor_window_top(&panel.app)
	{
		panel
			.app
			.editor_window
			.map(|id| layer(id, LayerAction::MarginChange(editor_window_margin(panel))))
			.unwrap_or_else(Task::none)
	} else {
		Task::none()
	};
	Task::batch([adapt(task), reservation, hide, placement])
}

fn update(panel: &mut Panel, message: Message) -> Task<Message> {
	match message {
		Message::App(app::Message::System(app::SystemMessage::TaskPopoverBounds(bounds)))
		| Message::Runtime(Action::Output(app::Message::System(
			app::SystemMessage::TaskPopoverBounds(bounds),
		))) => {
			// A sensor callback may still be queued when Cancel, Escape, a
			// save, or loss of focus hides the editor. It must not make the
			// now-invisible surface intercept clicks again.
			if let Some(id) = panel.id.filter(|_| {
				panel.app.task_creation_window && showing(&panel.app) != Showing::Nothing
			}) {
				let x = bounds.x.floor() as i32;
				let y = bounds.y.floor() as i32;
				let width = bounds.width.ceil() as i32;
				let height = bounds.height.ceil() as i32;
				layer(
					id,
					LayerAction::SetInputRegion(iced_layershell::actions::ActionCallback::new(
						move |region| region.add(x, y, width, height),
					)),
				)
			} else {
				Task::none()
			}
		}
		Message::PopoverPolled => {
			let commands: Vec<_> = panel
				.commands
				.as_ref()
				.map(|rx| rx.try_iter().collect())
				.unwrap_or_default();
			let mut tasks = Vec::new();
			for command in commands {
				match command {
					PopoverCommand::Toggle => tasks.push(plus_pressed(panel, Instant::now())),
					PopoverCommand::Stop => return iced::exit(),
				}
			}
			Task::batch(tasks)
		}
		Message::Focused(id) => {
			if panel.app.task_creation_window
				&& Some(id) == panel.id
				&& showing(&panel.app) == Showing::Nothing
			{
				return layer(
					id,
					LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::None),
				);
			}
			// Use Exclusive only to acquire initial focus. Keeping the grab
			// prevents other windows (including the screenshot UI) from taking
			// focus. Match the dock editor by yielding once focus arrives.
			if (panel.app.task_creation_window && Some(id) == panel.id)
				|| panel.app.editor_window == Some(id)
			{
				layer(
					id,
					LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::OnDemand),
				)
			} else {
				Task::none()
			}
		}
		Message::Unfocused(id) => {
			if panel.app.task_creation_window && Some(id) == panel.id {
				blurred(panel, Instant::now())
			} else {
				Task::none()
			}
		}
		Message::App(message) | Message::Runtime(Action::Output(message)) => {
			update_app(panel, message)
		}
		Message::Opened(id, size) if panel.probe == Some(id) => {
			panel.probe = None;
			if size.width.is_finite() && size.width > 0.0 {
				panel.app.monitor_size =
					Some(iced::Size::new(size.width, panel.app.main_size.height));
			}
			layer(id, LayerAction::RemoveWindow)
		}
		Message::Opened(id, size) => {
			if panel.app.task_creation_window {
				log::debug!("dock task editor configured: {size:?}");
			}
			if Some(id) == panel.id {
				panel.app.main_size = size;
				panel.width = size.width.round().max(1.0) as u32;
			}
			if let Some(sender) = panel.opening.remove(&id) {
				let _ = sender.send(id);
			}
			if Some(id) == panel.id
				&& panel.commands.is_some()
				&& showing(&panel.app) == Showing::Nothing
			{
				return clear_input(id);
			}
			if Some(id) == panel.id && !panel.app.task_creation_window {
				layer(
					id,
					LayerAction::ExclusiveZoneChange(exclusive_zone(
						&panel.app.config.views,
						panel.width,
					)),
				)
				.chain(measure_screen(panel))
			} else {
				Task::none()
			}
		}
		Message::Runtime(Action::Window(action)) => match action {
			WindowAction::Open(id, settings, sender) => {
				// The dock's resident popover never maps or unmaps, and the
				// effect would otherwise reach the dock's own surface.
				if panel.commands.is_none() {
					crate::window_effect::prepare(&panel.app.config.views);
				}
				let flash = settings.fullscreen;
				let width = settings.size.width.round().max(1.0) as u32;
				let popover = panel.app.task_creation_window && !flash;
				let editor_window = panel.app.editor_window == Some(id);
				let mut margin = (0, 0, 0, 0);
				let (anchor, size, zone, namespace) = if editor_window {
					let side = panel.app.sidebar.as_ref().map_or(Side::Left, |s| s.side);
					margin = editor_window_margin(panel);
					(anchor(side), (width, 0), 0, "timeparagon-editor".to_owned())
				} else if popover {
					panel.id = Some(id);
					let (anchor, size, margins) = task_popover(&panel.app.config.views);
					margin = margins;
					panel.width = size.0;
					(anchor, size, 0, "timeparagon-task-popover".to_owned())
				} else if flash {
					(
						Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
						(0, 0),
						-1,
						"timeparagon-flash".to_owned(),
					)
				} else {
					panel.id = Some(id);
					panel.width = width;
					let side = panel
						.app
						.sidebar
						.as_ref()
						.map_or(Side::Left, |sidebar| sidebar.side);
					(
						anchor(side),
						(width, 0),
						exclusive_zone(&panel.app.config.views, width),
						"timeparagon-panel".to_owned(),
					)
				};
				panel.opening.insert(id, sender);
				layer(
					id,
					LayerAction::NewLayerShell {
						id,
						settings: NewLayerShellSettings {
							size: Some(size),
							// Ordinary editors stay above apps, below system UI
							// such as the screenshot selector and its dimming.
							layer: if flash || popover {
								Layer::Overlay
							} else {
								Layer::Top
							},
							anchor,
							exclusive_zone: Some(zone),
							margin: Some(margin),
							keyboard_interactivity: if flash {
								KeyboardInteractivity::None
							} else if editor_window
								|| (popover && showing(&panel.app) != Showing::Nothing)
							{
								KeyboardInteractivity::Exclusive
							} else {
								if popover {
									KeyboardInteractivity::None
								} else {
									KeyboardInteractivity::OnDemand
								}
							},
							output_option: OutputOption::LastOutput,
							// Popovers start with no input region, even before
							// their first configure/layout callback arrives.
							events_transparent: popover
								|| (flash
									&& panel
										.app
										.flash
										.as_ref()
										.is_some_and(|f| f.settings.passthrough)),
							namespace: Some(namespace),
						},
					},
				)
			}
			WindowAction::Resize(id, size) if panel.app.editor_window == Some(id) => {
				let margin = editor_window_margin(panel);
				layer(id, LayerAction::SizeChange((size.width.ceil() as u32, 0)))
					.chain(layer(id, LayerAction::MarginChange(margin)))
			}
			WindowAction::Resize(id, size) if Some(id) == panel.id => {
				if panel.app.task_creation_window {
					return Task::none();
				}
				let previous_width = panel.width;
				panel.width = size.width.round().max(1.0) as u32;
				// Height stays compositor-controlled between the top/bottom
				// anchors. Iced's transparent screen gutter is already part
				// of this width. Widget overlays never change it.
				let resize = layer(id, LayerAction::SizeChange((panel.width, 0)));
				let reserve = layer(
					id,
					LayerAction::ExclusiveZoneChange(exclusive_zone(
						&panel.app.config.views,
						panel.width,
					)),
				);
				// The overlay starts where the panel ends, so it moves with it.
				let follow = panel
					.app
					.editor_window
					.map(|id| layer(id, LayerAction::MarginChange(editor_window_margin(panel))))
					.unwrap_or_else(Task::none);
				// Release the old work area before shrinking the surface.
				// When growing, establish the larger surface before reserving it.
				if panel.width < previous_width {
					reserve.chain(resize).chain(follow)
				} else {
					resize.chain(reserve).chain(follow)
				}
			}
			WindowAction::GetMonitorSize(_, sender) => {
				// Like winit on Wayland: there is no global monitor geometry.
				let _ = sender.send(None);
				Task::none()
			}
			WindowAction::SetMinSize(..)
			| WindowAction::SetMaxSize(..)
			| WindowAction::SetLevel(..)
			| WindowAction::GainFocus(..)
			| WindowAction::EnableMousePassthrough(..) => Task::none(),
			action => iced_runtime::task::effect(Action::<Infallible>::Window(action)),
		},
		Message::Runtime(action) => forward(action),
		Message::Layer(_) => unreachable!("layer actions are consumed by the runtime"),
	}
}

fn forward(action: Action<app::Message>) -> Task<Message> {
	let action = match action {
		Action::Output(_) | Action::Window(_) => unreachable!(),
		Action::LoadFont { bytes, channel } => Action::LoadFont { bytes, channel },
		Action::Widget(operation) => Action::Widget(operation),
		Action::Clipboard(action) => Action::Clipboard(action),
		Action::System(action) => Action::System(action),
		Action::Image(action) => Action::Image(action),
		Action::Reload => Action::Reload,
		Action::Exit => Action::Exit,
	};
	iced_runtime::task::effect(action)
}

fn boot() -> (Panel, Task<Message>) {
	boot_surface(false)
}

fn boot_task_popover() -> (Panel, Task<Message>) {
	boot_surface(true)
}

fn boot_surface(popover: bool) -> (Panel, Task<Message>) {
	let (app, task) = if popover {
		app::boot_add_something()
	} else {
		app::boot_sidebar()
	};
	(
		Panel {
			app,
			id: None,
			width: 0,
			probe: None,
			opening: BTreeMap::new(),
			commands: None,
			created: None,
			pressed_at: None,
			blurred: None,
		},
		adapt(task),
	)
}

fn view(panel: &Panel, id: window::Id) -> Element<'_, Message> {
	if panel.probe == Some(id) {
		return iced::widget::Space::new().into();
	}
	crate::ui::controls::arrow_when_idle(app::view(&panel.app, id).map(Message::App))
}

fn subscription(panel: &Panel) -> Subscription<Message> {
	let poll = if panel.commands.is_some() {
		iced::time::every(std::time::Duration::from_millis(16)).map(|_| Message::PopoverPolled)
	} else {
		Subscription::none()
	};
	Subscription::batch([
		poll,
		app::subscription(&panel.app).map(Message::App),
		iced::event::listen_with(|event, _, id| match event {
			iced::Event::Window(window::Event::Opened { size, .. }) => {
				Some(Message::Opened(id, size))
			}
			iced::Event::Window(window::Event::Focused) => Some(Message::Focused(id)),
			iced::Event::Window(window::Event::Unfocused) => Some(Message::Unfocused(id)),
			_ => None,
		}),
	])
}

pub fn run() -> iced_layershell::Result {
	run_surface(false, None)
}

pub fn run_task_popover() -> iced_layershell::Result {
	run_surface(true, None)
}

type PopoverChannels = (
	std::sync::mpsc::Receiver<PopoverCommand>,
	smithay_client_toolkit::reexports::calloop::channel::Sender<
		Result<crate::calendar::Event, String>,
	>,
);
fn run_surface(popover: bool, channels: Option<PopoverChannels>) -> iced_layershell::Result {
	let channels = std::sync::Mutex::new(channels);
	iced_layershell::daemon(
		move || {
			let (mut panel, task) = if popover { boot_task_popover() } else { boot() };
			if let Some((rx, created)) = channels.lock().unwrap().take() {
				let _ = crate::inbox::update(&mut panel.app, crate::inbox::Action::Cancel);
				panel.commands = Some(rx);
				panel.created = Some(created);
			}
			(panel, task)
		},
		if popover {
			"timeparagon-task-popover"
		} else {
			"timeparagon-panel"
		},
		update,
		view,
	)
	.theme(|panel: &Panel, id| app::active_theme(&panel.app, id))
	.style(|_panel: &Panel, theme: &iced::Theme| {
		let mut style = iced::theme::default(theme);
		style.background_color = iced::Color::TRANSPARENT;
		style
	})
	.subscription(subscription)
	.settings(Settings {
		antialiasing: true,
		layer_settings: LayerShellSettings {
			start_mode: StartMode::Background,
			..Default::default()
		},
		..Default::default()
	})
	.run()
}

#[cfg(test)]
mod tests {
	use super::*;
	use iced::futures::{StreamExt, executor::block_on};

	fn outputs(task: Task<Message>) -> Vec<Message> {
		block_on(async {
			let Some(stream) = iced_runtime::task::into_stream(task) else {
				return Vec::new();
			};
			stream
				.filter_map(|action| async move {
					match action {
						Action::Output(message) => Some(message),
						_ => None,
					}
				})
				.collect()
				.await
		})
	}

	fn panel() -> Panel {
		let mut app = State::blank();
		app.sidebar = Some(app::Sidebar {
			width: 200.0,
			side: Side::Left,
		});
		let id = window::Id::unique();
		app.main_window = Some(id);
		Panel {
			app,
			id: Some(id),
			width: 216,
			probe: None,
			opening: BTreeMap::new(),
			commands: None,
			created: None,
			pressed_at: None,
			blurred: None,
		}
	}

	/// A press of the dock's plus long enough ago not to be mistaken for the
	/// click that is taking the keyboard now.
	fn earlier() -> Instant {
		Instant::now() - CLICK_GRACE * 2
	}

	fn resident() -> Panel {
		let mut panel = panel();
		panel.app.task_creation_window = true;
		let (_tx, rx) = std::sync::mpsc::channel();
		panel.commands = Some(rx);
		panel
	}

	/// Presses the plus, then picks manual entry from its list.
	fn open_form(panel: &mut Panel, at: Instant) -> Vec<Message> {
		let mut messages = outputs(plus_pressed(panel, at));
		assert_eq!(showing(&panel.app), Showing::Menu);
		messages.extend(outputs(update_app(
			panel,
			app::Message::Inbox(crate::inbox::Action::NewTask),
		)));
		assert_eq!(showing(&panel.app), Showing::Form);
		messages
	}

	fn hides(messages: &[Message], id: window::Id) -> bool {
		messages.iter().any(|m| matches!(m,
			Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::SetInputRegion(_))) if *target == id))
	}

	#[test]
	fn resident_editor_reuses_its_surface_when_shown_hidden_and_reopened() {
		let mut panel = resident();
		let id = panel.id.unwrap();
		for _ in 0..2 {
			let messages = open_form(&mut panel, Instant::now());
			assert_eq!(panel.id, Some(id));
			assert!(messages.iter().any(|m| matches!(m,
                Message::Layer(LayerShellCustomActionWithId(Some(target),
                    LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::Exclusive))) if *target == id)));
			assert!(
				!hides(&messages, id),
				"going from the list to a form keeps the surface"
			);
			assert!(!messages.iter().any(|m| matches!(
				m,
				Message::Layer(LayerShellCustomActionWithId(
					_,
					LayerAction::NewLayerShell { .. }
				))
			)));
			let messages = outputs(update_app(
				&mut panel,
				app::Message::Inbox(crate::inbox::Action::Cancel),
			));
			assert!(panel.app.inbox.draft.is_none());
			assert_eq!(panel.id, Some(id));
			assert!(hides(&messages, id));
		}
	}

	#[test]
	fn the_plus_opens_its_list_first_and_closes_it_when_pressed_again() {
		for blur_first in [false, true] {
			let mut panel = resident();
			let id = panel.id.unwrap();
			let messages = outputs(plus_pressed(&mut panel, earlier()));
			assert_eq!(showing(&panel.app), Showing::Menu);
			assert!(!hides(&messages, id));

			// The second click takes the keyboard from the popover too, and
			// that may be heard before or after the press itself.
			let now = Instant::now();
			let mut messages = Vec::new();
			if blur_first {
				messages.extend(outputs(blurred(&mut panel, now)));
			}
			messages.extend(outputs(plus_pressed(&mut panel, now)));
			if !blur_first {
				messages.extend(outputs(blurred(&mut panel, now)));
			}
			assert_eq!(
				showing(&panel.app),
				Showing::Nothing,
				"blur first: {blur_first}"
			);
			assert!(hides(&messages, id));
		}
	}

	#[test]
	fn the_plus_over_a_form_goes_back_to_its_list() {
		for capture in [None, Some(crate::inbox::Capture::Voice)] {
			for blur_first in [false, true] {
				let mut panel = resident();
				let id = panel.id.unwrap();
				let _ = outputs(plus_pressed(&mut panel, earlier()));
				let action = match capture {
					Some(capture) => crate::inbox::Action::NewMultimedia(capture),
					None => crate::inbox::Action::NewTask,
				};
				let _ = outputs(update_app(&mut panel, app::Message::Inbox(action)));
				assert_eq!(showing(&panel.app), Showing::Form);
				panel.pressed_at = Some(earlier());

				let now = Instant::now();
				let mut messages = Vec::new();
				if blur_first {
					messages.extend(outputs(blurred(&mut panel, now)));
				}
				messages.extend(outputs(plus_pressed(&mut panel, now)));
				if !blur_first {
					messages.extend(outputs(blurred(&mut panel, now)));
				}
				assert_eq!(
					showing(&panel.app),
					Showing::Menu,
					"{capture:?}, blur first: {blur_first}"
				);
				assert!(panel.app.inbox.draft.is_none());
				// Losing the keyboard first hid the surface; the press shows it
				// again and asks for the keyboard back.
				assert!(messages.iter().any(|m| matches!(m,
					Message::Layer(LayerShellCustomActionWithId(Some(target),
						LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::Exclusive))) if *target == id)));
				let bounds = iced::Rectangle::new(
					iced::Point::new(0.0, 600.0),
					iced::Size::new(260.0, 200.0),
				);
				let message = app::Message::System(app::SystemMessage::TaskPopoverBounds(bounds));
				assert!(!outputs(update(&mut panel, Message::App(message))).is_empty());
			}
		}
	}

	#[test]
	fn clicking_elsewhere_or_escape_puts_the_list_away() {
		let mut panel = resident();
		let id = panel.id.unwrap();
		let _ = outputs(plus_pressed(&mut panel, earlier()));
		let messages = outputs(update(&mut panel, Message::Unfocused(id)));
		assert_eq!(showing(&panel.app), Showing::Nothing);
		assert!(hides(&messages, id));

		// Long enough after that for the press to be a click of its own.
		let _ = outputs(plus_pressed(&mut panel, Instant::now() + CLICK_GRACE * 2));
		assert_eq!(showing(&panel.app), Showing::Menu);
		let escape = app::key_message(
			&panel.app,
			iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
			iced::keyboard::Modifiers::default(),
		)
		.expect("Escape closes the list");
		let messages = outputs(update_app(&mut panel, escape));
		assert_eq!(showing(&panel.app), Showing::Nothing);
		assert!(hides(&messages, id));
	}

	#[test]
	fn hidden_editor_ignores_late_card_and_map_bounds_after_losing_focus() {
		let mut panel = resident();
		let id = panel.id.unwrap();
		let card =
			iced::Rectangle::new(iced::Point::new(0.0, 180.0), iced::Size::new(440.0, 720.0));
		let map = iced::Rectangle::with_size(iced::Size::new(440.0, 900.0));
		for _ in 0..2 {
			let _ = open_form(&mut panel, earlier());
			for bounds in [card, map] {
				let message = app::Message::System(app::SystemMessage::TaskPopoverBounds(bounds));
				assert!(!outputs(update(&mut panel, Message::App(message))).is_empty());
			}
			let messages = outputs(update(&mut panel, Message::Unfocused(id)));
			assert!(panel.app.inbox.draft.is_none());
			assert!(messages.iter().any(|m| matches!(m,
                Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::SetInputRegion(_))) if *target == id)));
			for bounds in [card, map] {
				let message = app::Message::System(app::SystemMessage::TaskPopoverBounds(bounds));
				assert!(outputs(update(&mut panel, Message::App(message.clone()))).is_empty());
				assert!(
					outputs(update(
						&mut panel,
						Message::Runtime(Action::Output(message))
					))
					.is_empty()
				);
			}
			let messages = outputs(update(&mut panel, Message::Focused(id)));
			assert!(matches!(messages.as_slice(),
                [Message::Layer(LayerShellCustomActionWithId(Some(target),
                    LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::None)))]
                if *target == id));
		}
	}

	#[test]
	fn warm_hidden_editor_has_valid_geometry_with_screen_margins() {
		let mut panel = panel();
		panel.app.task_creation_window = true;
		let (_tx, rx) = std::sync::mpsc::channel();
		panel.commands = Some(rx);
		let id = window::Id::unique();
		let (sender, _receiver) = oneshot::channel();
		let messages = outputs(update(
			&mut panel,
			Message::Runtime(Action::Window(WindowAction::Open(
				id,
				window::Settings::default(),
				sender,
			))),
		));
		assert!(
			matches!(&messages[..], [Message::Layer(LayerShellCustomActionWithId(None,
            LayerAction::NewLayerShell { settings, .. }))]
            if settings.size == Some((440, 0)) && settings.keyboard_interactivity == KeyboardInteractivity::None
                && settings.events_transparent)
		);
		let messages = outputs(update(
			&mut panel,
			Message::Opened(id, iced::Size::new(440.0, 900.0)),
		));
		assert!(
			matches!(&messages[..], [Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::SetInputRegion(_)))] if *target == id)
		);
		for _ in 0..2 {
			let _ = outputs(plus_pressed(&mut panel, Instant::now()));
			let messages = outputs(plus_pressed(&mut panel, Instant::now()));
			assert!(!messages.iter().any(|m| matches!(
				m,
				Message::Layer(LayerShellCustomActionWithId(_, LayerAction::SizeChange(_)))
			)));
		}
	}

	#[test]
	fn popover_offsets_account_for_the_docks_own_reserved_area() {
		for side in [
			crate::config::DockSide::Left,
			crate::config::DockSide::Right,
		] {
			let mut views = ViewSettings {
				dock_side: side,
				dock_left_margin: Some(12.0),
				dock_right_margin: Some(18.0),
				..Default::default()
			};
			let (_, _, unreserved) = task_popover(&views);
			views.dock_reserve_space = true;
			let (_, _, reserved) = task_popover(&views);
			let dock = crate::dock::config::DockConfig::load(&views);
			let occupied = dock.width as i32 + dock.left_margin as i32 + dock.right_margin as i32;
			assert_eq!(reserved.0, unreserved.0);
			assert_eq!(reserved.2, unreserved.2);
			if side == crate::config::DockSide::Left {
				assert_eq!(reserved.3 + occupied, unreserved.3);
			} else {
				assert_eq!(reserved.1 + occupied, unreserved.1);
			}
		}
	}

	#[test]
	fn dock_task_editor_is_an_anchored_overlay_without_a_reservation() {
		for side in [
			crate::config::DockSide::Left,
			crate::config::DockSide::Right,
			crate::config::DockSide::Top,
			crate::config::DockSide::Bottom,
		] {
			let mut panel = panel();
			panel.app.task_creation_window = true;
			panel.app.config.views.dock_side = side;
			panel.app.config.views.panel_reserve_space = true;
			let id = window::Id::unique();
			let (sender, _receiver) = oneshot::channel();
			let expected = task_popover(&panel.app.config.views);
			let messages = outputs(update(
				&mut panel,
				Message::Runtime(Action::Window(WindowAction::Open(
					id,
					window::Settings::default(),
					sender,
				))),
			));
			assert!(matches!(&messages[..],
                [Message::Layer(LayerShellCustomActionWithId(None,
                    LayerAction::NewLayerShell { id: target, settings }))]
                if *target == id && settings.anchor == expected.0
                    && settings.size == Some(expected.1) && settings.margin == Some(expected.2)
                    && settings.exclusive_zone == Some(0) && settings.layer == Layer::Overlay
                    && settings.events_transparent
                    && settings.namespace.as_deref() == Some("timeparagon-task-popover")));
			assert!(
				outputs(update(
					&mut panel,
					Message::Opened(id, iced::Size::new(440.0, 800.0))
				))
				.is_empty()
			);
			if side == crate::config::DockSide::Left {
				assert!(expected.0.contains(Anchor::Left));
				assert!(expected.2.3 > panel.app.config.views.dock_width() as i32);
			}
		}
	}

	#[test]
	fn editor_window_yields_keyboard_focus_like_the_dock_popover() {
		let mut panel = panel();
		let main = panel.id;
		let editor = window::Id::unique();
		panel.app.editor_window = Some(editor);
		for _ in 0..2 {
			let messages = outputs(update(&mut panel, Message::Focused(editor)));
			assert!(matches!(messages.as_slice(),
                [Message::Layer(LayerShellCustomActionWithId(Some(target),
                    LayerAction::KeyboardInteractivityChange(KeyboardInteractivity::OnDemand)))]
                if *target == editor));
			// Switching to another app or the screenshot tool leaves the
			// editor open, without taking focus back or changing geometry.
			assert!(outputs(update(&mut panel, Message::Unfocused(editor))).is_empty());
			assert_eq!(panel.app.editor_window, Some(editor));
			assert_eq!(panel.id, main);
			assert_eq!(panel.width, 216);
		}
		assert!(outputs(update(&mut panel, Message::Focused(main.unwrap()))).is_empty());
		panel.app.editor_window = None;
		assert!(outputs(update(&mut panel, Message::Focused(editor))).is_empty());
	}

	#[test]
	fn editor_window_floats_beside_the_panel_without_changing_its_reservation() {
		for side in [Side::Left, Side::Right] {
			for reserved in [false, true] {
				{
					let mut panel = panel();
					panel.app.sidebar.as_mut().unwrap().side = side;
					panel.app.config.views.panel_reserve_space = reserved;
					let main = panel.id;
					let id = window::Id::unique();
					panel.app.editor_window = Some(id);
					let (sender, _receiver) = oneshot::channel();
					let messages = outputs(update(
						&mut panel,
						Message::Runtime(Action::Window(WindowAction::Open(
							id,
							window::Settings {
								size: iced::Size::new(360.0, 800.0),
								..Default::default()
							},
							sender,
						))),
					));
					assert_eq!(panel.id, main);
					assert_eq!(panel.width, 216);
					assert!(matches!(messages.as_slice(),
						[Message::Layer(LayerShellCustomActionWithId(None, LayerAction::NewLayerShell { id: target, settings }))]
						if *target == id && settings.layer == Layer::Top
							&& settings.namespace.as_deref() == Some("timeparagon-editor")
							&& settings.exclusive_zone == Some(0)
							&& settings.anchor == anchor(side)
							&& settings.size == Some((360, 0))
							&& settings.keyboard_interactivity == KeyboardInteractivity::Exclusive
							&& settings.margin.is_some_and(|m| match side {
								Side::Left => m.3 == (if reserved { 0 } else { 216 }) && m.1 == 0
									&& m.0 == 8 && m.2 == 8,
								Side::Right => m.1 == (if reserved { 0 } else { 216 }) && m.3 == 0
									&& m.0 == 8 && m.2 == 8,
							})
					));
				}
			}
		}
	}

	#[test]
	fn panel_reservation_changes_live_without_changing_the_dock_setting() {
		let mut panel = panel();
		let id = panel.id.unwrap();
		for (enabled, expected) in [(true, 216), (false, 0)] {
			let messages = outputs(update_app(
				&mut panel,
				app::Message::Settings(app::SettingsMessage::PanelReserveSpaceToggled(enabled)),
			));
			assert!(messages.iter().any(|message| matches!(message,
                Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::ExclusiveZoneChange(zone)))
                if *target == id && *zone == expected)));
			assert!(!panel.app.config.views.dock_reserve_space);
		}
	}

	#[test]
	fn margin_changes_resize_and_reserve_both_gutters_in_both_directions() {
		for side in [Side::Left, Side::Right] {
			let mut panel = panel();
			panel.app.sidebar.as_mut().unwrap().side = side;
			panel.app.config.views.panel_reserve_space = true;
			for margin in [20.0, 3.0, 0.0, 30.0, 8.0] {
				let expected = 200 + (margin * 2.0) as u32;
				let mut pending = std::collections::VecDeque::from(outputs(update_app(
					&mut panel,
					app::Message::Settings(app::SettingsMessage::ScreenMarginChanged(margin)),
				)));
				let mut reserved = None;
				let mut resized = None;
				while let Some(message) = pending.pop_front() {
					match message {
						Message::Layer(LayerShellCustomActionWithId(
							_,
							LayerAction::ExclusiveZoneChange(zone),
						)) => reserved = Some(zone),
						Message::Layer(LayerShellCustomActionWithId(
							_,
							LayerAction::SizeChange((width, 0)),
						)) => resized = Some(width),
						message => pending.extend(outputs(update(&mut panel, message))),
					}
				}
				assert_eq!(resized, Some(expected));
				assert_eq!(reserved, Some(expected as i32));
				assert_eq!(panel.width, expected);
			}
		}
	}

	#[test]
	fn new_panel_is_not_addressed_to_a_surface_that_does_not_exist_yet() {
		let mut panel = panel();
		panel.app.config.views.panel_reserve_space = true;
		let id = window::Id::unique();
		let (sender, _receiver) = oneshot::channel();
		let messages = outputs(update(
			&mut panel,
			Message::Runtime(Action::Window(WindowAction::Open(
				id,
				window::Settings {
					size: iced::Size::new(216.0, 10_000.0),
					..Default::default()
				},
				sender,
			))),
		));
		assert!(
			matches!(messages.as_slice(), [Message::Layer(LayerShellCustomActionWithId(None,
            LayerAction::NewLayerShell { id: created, settings }))]
            if *created == id && settings.size == Some((216, 0)) && settings.exclusive_zone == Some(216))
		);
	}

	#[test]
	fn compositor_size_is_used_and_hiding_forgets_the_surface() {
		let mut panel = panel();
		panel.app.config.views.panel_reserve_space = true;
		let id = panel.id.unwrap();
		let messages = outputs(update(
			&mut panel,
			Message::Opened(id, iced::Size::new(190.0, 800.0)),
		));
		assert_eq!(panel.width, 190);
		assert!(
			matches!(messages.as_slice(), [Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::ExclusiveZoneChange(190))), Message::Layer(LayerShellCustomActionWithId(None, LayerAction::NewLayerShell { .. }))] if *target == id)
		);
		// The screen-wide probe reports the screen's width, then goes away.
		let probe = panel.probe.unwrap();
		let messages = outputs(update(
			&mut panel,
			Message::Opened(probe, iced::Size::new(2560.0, 1.0)),
		));
		assert_eq!(panel.app.monitor_size.map(|size| size.width), Some(2560.0));
		assert!(panel.probe.is_none());
		assert!(
			matches!(messages.as_slice(), [Message::Layer(LayerShellCustomActionWithId(Some(target), LayerAction::RemoveWindow))] if *target == probe)
		);
		panel.app.panel_expected_close = true;
		let _ = update_app(
			&mut panel,
			app::Message::System(app::SystemMessage::WindowClosed(id)),
		);
		assert!(panel.id.is_none());
		assert!(panel.app.main_window.is_none());
		assert!(panel.app.config.views.panel_reserve_space);
	}
}
