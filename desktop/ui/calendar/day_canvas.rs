//! The canvas that draws the day grid and handles dragging on it.

use super::*;

#[derive(Debug, Clone)]
pub(super) struct Block {
	pub(super) id: String,
	pub(super) title: String,
	pub(super) when: String,
	pub(super) start_min: i32,
	pub(super) end_min: i32,
	pub(super) column: usize,
	pub(super) columns: usize,
	pub(super) column_span: usize,
	pub(super) color: Color,
	/// Timed task blocks and calendar events can both be dragged.
	pub(super) editable: bool,
	/// Whether a change to this event is still being written to Google.
	/// The block is drawn lighter, and cannot be opened, dragged or ticked
	/// off, until the write is confirmed.
	pub(super) pending: bool,
	/// An invitation the user has yet to answer: drawn in the theme's primary
	/// color with a dotted edge, rather than its calendar's color.
	pub(super) invitation: bool,
	pub(super) tasks: Vec<(String, String, u32)>,
	pub(super) time_block: bool,
	/// The minutes it would take up in a time block, for a task or habit
	/// that can be dragged into one. `None` for anything else.
	pub(super) block_minutes: Option<u32>,
	/// The habit this event counts towards and the day it would be recorded
	/// on, for its Record button.
	pub(super) habit: Option<(String, NaiveDate)>,
	/// Completion of a visible task or habit occurrence.
	pub(super) completion: Option<Completion>,
	/// The Start sleep or Finish sleep button a night offers.
	pub(super) sleep_timer: Option<calendar::sleep::Timer>,
	/// The newest note connected to it, marked with a page icon that opens
	/// that note.
	pub(super) note: Option<String>,
	/// Where it happens, on the map chosen in settings, marked with a pin
	/// icon that opens it.
	pub(super) location: Option<String>,
	/// The corners that meet a neighbour directly above or below.
	pub(super) joined: layout::Joined,
}

impl Block {
	/// Its corners: square where it meets a neighbour, rounded elsewhere.
	fn radius(&self) -> iced::border::Radius {
		joined_radius(self.joined)
	}

	/// What its bottom-left icons show: (notes, location).
	pub(super) fn marked(&self) -> (bool, bool) {
		(self.note.is_some(), self.location.is_some())
	}

	/// The Record action replaces the completion checkbox on linked habits.
	fn completion(&self) -> Option<Completion> {
		self.completion.filter(|_| self.habit.is_none())
	}

	/// Its fill and the ink drawn on it. An invitation waiting for an answer
	/// takes the theme's soft primary, so it stands apart from the calendar
	/// colors around it without shouting over them.
	pub(super) fn paint(&self, theme: &Theme) -> (Color, Color) {
		if self.invitation {
			let primary = theme.extended_palette().primary;
			(primary.weak.color, primary.weak.text)
		} else {
			(self.color, on_color(self.color))
		}
	}
}

/// The dotted edge of an invitation waiting for an answer, in the theme's
/// strong primary.
fn invitation_edge(theme: &Theme) -> Stroke<'static> {
	Stroke {
		style: Style::Solid(theme.extended_palette().primary.strong.color),
		width: 2.0,
		line_cap: canvas::LineCap::Round,
		line_dash: canvas::LineDash {
			segments: &[1.0, 4.0],
			offset: 0,
		},
		..Stroke::default()
	}
}

/// An alarm's needle on the day in view.
#[derive(Debug, Clone)]
pub(super) struct AlarmMark {
	pub(super) id: u64,
	/// Minutes from the top of the day, 0 to 24h.
	pub(super) minutes: i32,
	pub(super) label: String,
}

/// A trip drawn beside the events it joins: in a gray box just before the
/// event it leads to, or just after the day's last event for the trip home.
#[derive(Debug, Clone)]
pub(super) struct TravelBox {
	pub(super) leg: crate::travel::Leg,
	/// What the trip leaves and what it reaches, for its details card.
	pub(super) between: (String, String),
	pub(super) label: String,
	/// The minute of the day the box is fixed to: the start of the event it
	/// comes before, or the end of the event it follows.
	pub(super) anchor_min: i32,
	/// Whether the box hangs below its anchor rather than above it.
	pub(super) below: bool,
	/// How long the trip takes, once known, which sets the box's height.
	pub(super) minutes: u32,
	/// Where the event it belongs to sits, so the box lines up with it.
	pub(super) column: usize,
	pub(super) columns: usize,
	pub(super) column_span: usize,
	/// The corners that meet an event directly above or below.
	pub(super) joined: layout::Joined,
}

/// Its corners: square where they are joined, rounded elsewhere.
fn joined_radius(joined: layout::Joined) -> iced::border::Radius {
	let [top_left, top_right, bottom_right, bottom_left] = joined.radii(EVENT_RADIUS);
	iced::border::Radius {
		top_left,
		top_right,
		bottom_right,
		bottom_left,
	}
}

/// Squares the corners where blocks and trip boxes meet each other, so a run
/// of back-to-back events, or an event, the walk to the next and the next,
/// reads as one continuous strip. `spans` are the blocks' packed minutes.
/// `minute_height` is how tall a minute is drawn, which sets how much of the
/// grid a short trip's box covers.
pub(super) fn join_corners(
	spans: &[layout::Span],
	blocks: &mut [Block],
	travel: &mut [TravelBox],
	minute_height: f32,
) {
	let mut joined = corner_joins(spans, blocks, travel, minute_height).into_iter();
	for (block, joined) in blocks.iter_mut().zip(joined.by_ref()) {
		block.joined = joined;
	}
	for (trip, joined) in travel.iter_mut().zip(joined) {
		trip.joined = joined;
	}
}

fn corner_joins(
	spans: &[layout::Span],
	blocks: &[Block],
	travel: &[TravelBox],
	minute_height: f32,
) -> Vec<layout::Joined> {
	let slot = |column, columns, column_span| layout::Packed {
		column,
		columns,
		column_span,
	};
	let (mut all_spans, mut slots): (Vec<_>, Vec<_>) = spans
		.iter()
		.zip(blocks.iter())
		.map(|(span, block)| (*span, slot(block.column, block.columns, block.column_span)))
		.unzip();
	for trip in travel.iter() {
		all_spans.push(layout::travel_span(
			trip.anchor_min,
			layout::drawn_trip_minutes(trip.minutes, minute_height),
			trip.below,
		));
		slots.push(slot(trip.column, trip.columns, trip.column_span));
	}
	layout::joined_corners(&all_spans, &slots)
}

/// Only corner changes require retracing the stationary blocks during a drag.
pub(super) fn corners_key(corners: &[layout::Joined]) -> u64 {
	corners.iter().fold(0u64, |hash, joined| {
		[
			joined.top_left,
			joined.top_right,
			joined.bottom_right,
			joined.bottom_left,
		]
		.into_iter()
		.fold(hash, |hash, corner| {
			hash.wrapping_mul(31).wrapping_add(u64::from(corner))
		})
	})
}

use timeparagon_core::theme::{
	BLOCK_ACTION, BLOCK_ACTION_INSET, BLOCK_ACTION_RADIUS, BLOCK_FILLED, EVENT_DROPS,
	HABIT_RECORD_WIDTH, HOUR_LINE, SLEEP_TIMER_WIDTH, TIME_BLOCK_LABEL_SHARE, TRAVEL_EDGE,
};
pub(super) use timeparagon_core::theme::{TRAVEL_LABEL_HEIGHT, TRAVEL_MIN_HEIGHT};

/// The gray boxes for the day's trips, found from the blocks already laid out.
///
/// A trip to a task or habit planned in a time block is drawn on that block,
/// ending at the minute the task starts.
pub(super) fn travel_boxes(state: &State, blocks: &[Block], day: NaiveDate) -> Vec<TravelBox> {
	let offset = state.config.calendar.day_end_minutes();
	crate::travel::day_hops(state, day)
		.into_iter()
		.filter_map(|hop| {
			let (block, anchor_min) = match blocks.iter().find(|block| block.id == hop.before) {
				Some(block) => (block, block.start_min),
				None => {
					let block = blocks.iter().find(|block| {
						block.time_block && block.tasks.iter().any(|task| task.0 == hop.before)
					})?;
					let task = state.calendar.event(&hop.before)?;
					let start = minutes_into_day(task.start, day, offset);
					(block, start.clamp(block.start_min, block.end_min))
				}
			};
			let minutes = match crate::travel::summary(state, hop.leg) {
				crate::travel::Summary::Ready(route) => route.seconds.div_ceil(60),
				_ => 0,
			};

			Some(TravelBox {
				leg: hop.leg,
				label: crate::travel::short_label(state, hop.leg),
				between: (hop.from_title, hop.to_title),
				anchor_min,
				below: false,
				minutes,
				column: block.column,
				columns: block.columns,
				column_span: block.column_span,
				joined: layout::Joined::default(),
			})
		})
		.collect()
}

pub(super) struct DayCanvas {
	pub(super) time_format: TimeFormat,
	pub(super) blocks: Vec<Block>,
	pub(super) travel: Vec<TravelBox>,
	pub(super) needle: Option<i32>,
	/// The alarms that fall on this day.
	pub(super) alarms: Vec<AlarmMark>,
	/// Whether the grid is in alarm setting mode: a purple needle follows the
	/// pointer, and a click sets an alarm where it is.
	pub(super) alarm_mode: bool,
	pub(super) hour_height: f32,
	pub(super) gutter: f32,
	pub(super) compact: bool,
	/// The hour drawn at the top of the grid. The day's window opens here, so
	/// with a 3am end of day the top row reads 3 AM and the small hours sit at
	/// the foot.
	pub(super) day_start_hour: u32,
	/// The date the grid is showing, so a dragged block can be turned back into
	/// a real time when it is dropped.
	pub(super) day: NaiveDate,
	/// Whether empty grid space draws out a new event. False while a card is
	/// open, so a click there still dismisses it.
	pub(super) can_create: bool,
	/// Whether an adjustable new-event time draft is open anywhere on the
	/// calendar (possibly on another day column in week view).
	pub(super) draft_open: bool,
	/// The span, in minutes into this day, of the adjustable new-event draft.
	/// It can be moved and resized directly on the grid before confirming.
	pub(super) draft_selection: Option<(i32, i32)>,
	/// The span, in minutes into this day, selected by the open new-event form.
	/// It stays highlighted while the form is filled in.
	pub(super) selection: Option<(i32, i32)>,
	/// Keep the block being planned outlined when the pointer moves to its panel.
	pub(super) planned_block: Option<String>,
	pub(super) external_drag: bool,
	/// The app's token for a cancelled drag. A later token means Escape put
	/// the dragged block back, so its preview is dropped.
	pub(super) cancel_token: u64,
	/// The task in the air as it would be placed on this day if let go now.
	pub(super) drop_preview: Option<Block>,
	/// The time block the task in the air would join if let go now.
	pub(super) drop_block: Option<String>,
}

/// A drag on empty grid space that is drawing out a new event.
///
/// Both ends are snapped to the quarter hour as the pointer moves, so the
/// preview lands on the same times the event will.
#[derive(Debug, Clone, Copy)]
pub(super) struct CreateDrag {
	/// The minute the press landed on.
	pub(super) anchor_min: i32,
	/// The minute under the pointer now.
	pub(super) head_min: i32,
}

/// What a drag on a block is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DragMode {
	/// Slide the whole event, keeping its length.
	Move,
	/// Pull the top edge up or down, keeping the end fixed.
	ResizeStart,
	/// Pull the bottom edge up or down, keeping the start fixed.
	ResizeEnd,
}

/// A drag in progress on the day grid.
///
/// The preview is kept here rather than in the store: the event is only written
/// once, when the pointer is released, so a drag does not rebuild the day on
/// every pixel of travel. The event is named by id rather than by its place in
/// the block list, so a sync landing mid-drag cannot move the wrong one.
#[derive(Debug, Clone)]
pub(super) struct Drag {
	/// The event being dragged.
	pub(super) id: String,
	pub(super) mode: DragMode,
	/// Where the pointer was when the drag started, in grid pixels.
	pub(super) origin_y: f32,
	/// The block's start and end when the drag started, in minutes.
	pub(super) start_min: i32,
	pub(super) end_min: i32,
	/// The times the block is drawn at while the drag is in progress.
	pub(super) preview_start: i32,
	pub(super) preview_end: i32,
	/// The time block a task or habit dragged over one would go into if let
	/// go now. It then goes in the block instead of taking the preview's
	/// times.
	pub(super) into: Option<String>,
}

/// A drag that moves or resizes the uncommitted draft block on the grid.
#[derive(Debug, Clone, Copy)]
pub(super) struct DraftDrag {
	pub(super) mode: DragMode,
	/// Where the pointer was when the drag started, in grid pixels.
	pub(super) origin_y: f32,
	/// The draft's start and end when the drag started, in minutes.
	pub(super) start_min: i32,
	pub(super) end_min: i32,
	/// The times the draft is drawn at while the drag is in progress.
	pub(super) preview_start: i32,
	pub(super) preview_end: i32,
}

/// The control under the pointer, tracked separately from its event so moving
/// between controls redraws the overlay without rebuilding the cached grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum HoverPart {
	Body,
	Action(Rectangle),
	Checkbox(Rectangle),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum HoverTarget {
	Event(usize, HoverPart),
	Travel(usize),
}

/// Geometry for the grid, the events and their labels, reused while scrolling.
///
/// The labels are traced into glyph outlines by [`fill_glyphs`], and that
/// tracing is the expensive part: it shapes every string and builds a path for
/// every glyph. The cache keeps that work for when the events or the zoom
/// actually change. The needle is drawn outside the cache so it can move
/// without rebuilding the titles.
pub(super) struct DrawState {
	pub(super) grid: canvas::Cache,
	pub(super) key: std::cell::Cell<u64>,
	/// Whether Ctrl is held, which turns the wheel into a zoom.
	pub(super) zoom_held: std::cell::Cell<bool>,
	/// Event and control under the pointer. Kept out of the grid cache.
	pub(super) hovered: std::cell::Cell<Option<HoverTarget>>,
	/// The drag in progress, if any. Kept out of the grid cache so the preview
	/// can follow the pointer without retracing the day.
	pub(super) drag: std::cell::RefCell<Option<Drag>>,
	/// The new-event drag in progress, if any. Kept out of the grid cache for
	/// the same reason as `drag`.
	pub(super) create: std::cell::RefCell<Option<CreateDrag>>,
	/// The move or resize of the adjustable draft block in progress, if any.
	pub(super) draft_drag: std::cell::RefCell<Option<DraftDrag>>,
	/// The last cancellation token this canvas acted on.
	pub(super) cancel_token: std::cell::Cell<u64>,
	/// Whether the pointer has moved since the block was picked up, so the
	/// app knows a real drag is under way rather than a click.
	pub(super) drag_announced: std::cell::Cell<bool>,
}

impl DrawState {
	/// A copy of the drag in progress, if there is one.
	pub(super) fn drag(&self) -> Option<Drag> {
		self.drag.borrow().as_ref().cloned()
	}

	/// Replaces the drag in progress, or clears it with `None`.
	pub(super) fn set_drag(&self, drag: Option<Drag>) {
		*self.drag.borrow_mut() = drag;
	}

	/// Starts a drag that has not moved yet, as a press that may still become
	/// a click.
	pub(super) fn set_drag_start(&self, drag: Drag) {
		self.drag_announced.set(false);
		self.set_drag(Some(drag));
	}

	/// A copy of the new-event drag in progress, if there is one.
	pub(super) fn create(&self) -> Option<CreateDrag> {
		*self.create.borrow()
	}

	/// Replaces the new-event drag in progress, or clears it with `None`.
	pub(super) fn set_create(&self, create: Option<CreateDrag>) {
		*self.create.borrow_mut() = create;
	}

	/// A copy of the draft block drag in progress, if there is one.
	pub(super) fn draft_drag(&self) -> Option<DraftDrag> {
		*self.draft_drag.borrow()
	}

	/// Replaces the draft block drag in progress, or clears it with `None`.
	pub(super) fn set_draft_drag(&self, drag: Option<DraftDrag>) {
		*self.draft_drag.borrow_mut() = drag;
	}

	/// Drops a block drag when the app says Escape cancelled it. Returns
	/// whether this canvas had a drag to put back.
	pub(super) fn cancel_drag(&self, token: u64) -> bool {
		if self.cancel_token.get() == token {
			return false;
		}
		self.cancel_token.set(token);
		let had_drag = self.drag().is_some();
		self.set_drag(None);
		had_drag
	}
}

impl Default for DrawState {
	fn default() -> Self {
		Self {
			grid: canvas::Cache::new(),
			key: std::cell::Cell::new(0),
			zoom_held: std::cell::Cell::new(false),
			hovered: std::cell::Cell::new(None),
			drag: std::cell::RefCell::new(None),
			create: std::cell::RefCell::new(None),
			draft_drag: std::cell::RefCell::new(None),
			cancel_token: std::cell::Cell::new(0),
			drag_announced: std::cell::Cell::new(false),
		}
	}
}

impl canvas::Program<Message> for DayCanvas {
	type State = DrawState;

	fn update(
		&self,
		state: &mut Self::State,
		event: &iced::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		// Escape drops the drag before any later pointer event is read, so
		// letting go after cancelling cannot still move the block.
		if state.cancel_drag(self.cancel_token) {
			return Some(canvas::Action::request_redraw().and_capture());
		}
		// Alarm mode takes the pointer for itself: the grid is not a place to
		// drag events or draw new ones until the mode is left. Zooming still
		// works, so the time can be picked more finely.
		if self.alarm_mode
			&& !matches!(
				event,
				iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(_))
					| iced::Event::Mouse(mouse::Event::WheelScrolled { .. })
			) {
			return self.alarm_mode_update(event, bounds, cursor);
		}

		if matches!(
			event,
			iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
		) && self.external_drag
		{
			let point = cursor.position_in(bounds)?;
			let block = self.blocks.iter().find(|b| {
				b.time_block
					&& self
						.rect_for(b, bounds.width, b.start_min, b.end_min)
						.contains(point)
			});
			if let Some(block) = block {
				return Some(
					canvas::Action::publish(Message::TimeBlocking(
						crate::timeblocking::Action::DropBlock(block.id.clone()),
					))
					.and_capture(),
				);
			}
			return Some(
				canvas::Action::publish(Message::TimeBlocking(
					crate::timeblocking::Action::DropTime(self.time_at(self.snap_minute(point.y))),
				))
				.and_capture(),
			);
		}
		if !self.draft_open || self.draft_selection.is_none() {
			state.set_draft_drag(None);
		}
		match event {
			iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers)) => {
				state.zoom_held.set(modifiers.command());
				None
			}
			iced::Event::Mouse(mouse::Event::WheelScrolled { delta })
				if state.zoom_held.get() && cursor.position_in(bounds).is_some() =>
			{
				let steps = zoom_steps(*delta);
				if steps == 0.0 {
					return None;
				}

				// The row under the pointer, in grid pixels, so the zoom can
				// keep it anchored instead of letting the grid slide away.
				let anchor = cursor.position_in(bounds)?.y;

				// Scroll up spreads the hours apart; scroll down packs them.
				Some(
					canvas::Action::publish(Message::Calendar(CalendarMessage::CalendarZoomed {
						factor: WHEEL_ZOOM.powf(steps),
						anchor: Some(anchor),
					}))
					.and_capture(),
				)
			}
			iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
				// Moving or resizing the draft block owns the pointer until
				// release, even if the pointer briefly leaves the grid edges.
				if let Some(draft_drag) = state.draft_drag() {
					if let Some(position) = cursor.position() {
						let moved = self.preview_draft(&draft_drag, position.y - bounds.y);
						if moved.preview_start != draft_drag.preview_start
							|| moved.preview_end != draft_drag.preview_end
						{
							state.set_draft_drag(Some(moved));
							return Some(canvas::Action::request_redraw().and_capture());
						}
					}
					return Some(canvas::Action::capture());
				}

				// A drag owns the pointer until it is released, so the hover
				// highlight stays out of the way while the block follows it.
				if let Some(drag) = state.drag() {
					// A press that has not moved yet may still be a click, so
					// the app is only told about a drag once the pointer moves.
					let announce = !state.drag_announced.replace(true);
					let mut moved = false;
					let next = match cursor.position_in(bounds) {
						Some(point) => Drag {
							into: self.block_to_join(&drag, point, bounds.width),
							..self.preview(&drag, point.y)
						},
						// Off the grid, it is over no time block.
						None => Drag {
							into: None,
							..drag.clone()
						},
					};
					if next.preview_start != drag.preview_start
						|| next.preview_end != drag.preview_end
						|| next.into != drag.into
					{
						state.set_drag(Some(next));
						moved = true;
					}
					if announce {
						return Some(
							canvas::Action::publish(Message::Calendar(
								CalendarMessage::CalendarDragStarted,
							))
							.and_capture(),
						);
					}
					if moved {
						return Some(canvas::Action::request_redraw().and_capture());
					}
					return Some(canvas::Action::capture());
				}

				// A new-event drag owns the pointer too, so the hover highlight
				// stays out of the way while the preview follows it.
				if let Some(create) = state.create() {
					if let Some(point) = cursor.position_in(bounds) {
						let head = self.snap_minute(point.y);
						if head != create.head_min {
							state.set_create(Some(CreateDrag {
								head_min: head,
								..create
							}));
							return Some(canvas::Action::request_redraw().and_capture());
						}
					}
					return Some(canvas::Action::capture());
				}

				self.track_hover(state, bounds, cursor)
			}
			iced::Event::Mouse(mouse::Event::CursorLeft) => self.track_hover(state, bounds, cursor),
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
				let point = cursor.position_in(bounds)?;

				// While a draft block is open, grabbing it moves or resizes it,
				// and clicking anywhere else on the grid cancels it without
				// activating underlying events.
				if self.draft_open {
					if let Some((start_min, end_min, mode)) = self.grab_draft(point, bounds.width) {
						state.set_draft_drag(Some(DraftDrag {
							mode,
							origin_y: point.y,
							start_min,
							end_min,
							preview_start: start_min,
							preview_end: end_min,
						}));
						return Some(
							canvas::Action::publish(Message::EventDraft(
								EventDraftMessage::EventDraftDragging(true),
							))
							.and_capture(),
						);
					}
					return Some(
						canvas::Action::publish(Message::EventDraft(
							EventDraftMessage::EventDraftCancelled,
						))
						.and_capture(),
					);
				}

				// An alarm's needle opens the alarm for editing.
				if let Some(id) = self.alarm_at(point, bounds.width) {
					return Some(
						canvas::Action::publish(Message::Alarms(alarms::Action::Open(id)))
							.and_capture(),
					);
				}

				// A travel box opens the trip's details. It is drawn over the
				// events, so it is asked before them.
				if let Some(travel) = self.travel_at(point, bounds.width) {
					return Some(
						canvas::Action::publish(Message::Travel(crate::travel::Action::OpenLeg(
							travel.leg,
							Some(travel.between.clone()),
						)))
						.and_capture(),
					);
				}

				// A block whose change is still on its way to Google is locked.
				if let Some(index) = self.hit(Some(point), bounds.width)
					&& self.blocks.get(index).is_some_and(|block| block.pending)
				{
					return Some(canvas::Action::capture());
				}

				// The note and location icons open what they mark rather than
				// the event.
				if let Some(message) = self.mark_at(point, bounds.width) {
					return Some(canvas::Action::publish(message).and_capture());
				}

				for block in &self.blocks {
					if !block.time_block {
						continue;
					}
					let rect = self.block_rect(block, bounds.width);
					let (_, focus, plan) = block_actions(rect);
					if focus.contains(point) {
						return Some(
							canvas::Action::publish(Message::TimeBlocking(
								crate::timeblocking::Action::View(block.id.clone()),
							))
							.and_capture(),
						);
					}
					if plan.contains(point) {
						return Some(
							canvas::Action::publish(Message::TimeBlocking(
								crate::timeblocking::Action::Plan(block.id.clone()),
							))
							.and_capture(),
						);
					}
				}

				if let Some((id, completion)) = self.completion_at(point, bounds.width) {
					return Some(canvas::Action::publish(completion.toggle(id)).and_capture());
				}

				if let Some(id) = self.sleep_timer_at(point, bounds.width) {
					return Some(
						canvas::Action::publish(Message::Settings(
							crate::app::SettingsMessage::SleepTimerPressed(id.to_owned()),
						))
						.and_capture(),
					);
				}

				if let Some((id, day)) = self.record_at(point, bounds.width) {
					return Some(
						canvas::Action::publish(Message::Habits(crate::habits::Action::OpenDay(
							id.to_owned(),
							day,
						)))
						.and_capture(),
					);
				}

				// A press on a draggable block starts a drag. The click that
				// opens the details card is decided on release, so a press that
				// never moves still opens it.
				if let Some((index, mode)) = self.grab(point, bounds.width)
					&& self.draggable(index)
				{
					let block = self.blocks.get(index)?;
					state.set_drag_start(Drag {
						id: block.id.clone(),
						mode,
						origin_y: point.y,
						start_min: block.start_min,
						end_min: block.end_min,
						preview_start: block.start_min,
						preview_end: block.end_min,
						into: None,
					});
					return Some(canvas::Action::request_redraw().and_capture());
				}

				// Empty time either draws out a new event or closes any open
				// card, which is how clicking away still works now that there
				// is no dismiss layer.
				match self.hit(Some(point), bounds.width) {
					Some(index) => {
						let id = self.blocks.get(index)?.id.clone();
						Some(
							canvas::Action::publish(Message::Event(EventMessage::EventOpened(id)))
								.and_capture(),
						)
					}
					None if self.can_create => {
						let anchor = self.snap_minute(point.y);
						state.set_create(Some(CreateDrag {
							anchor_min: anchor,
							head_min: anchor,
						}));
						Some(canvas::Action::request_redraw().and_capture())
					}
					None => Some(
						canvas::Action::publish(Message::Event(EventMessage::EventClosed))
							.and_capture(),
					),
				}
			}
			iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
				if let Some(draft_drag) = state.draft_drag.take() {
					self.set_create_anchor(
						bounds,
						draft_drag.preview_start,
						draft_drag.preview_end,
					);
					return Some(
						canvas::Action::publish(Message::EventDraft(
							EventDraftMessage::EventDraftAdjusted {
								start: self.time_at(draft_drag.preview_start),
								end: self.time_at(draft_drag.preview_end),
							},
						))
						.and_capture(),
					);
				}

				// A new-event drag is finished first: it never shares the
				// pointer with a move or resize.
				if let Some(create) = state.create.take() {
					let (start, end) = self.create_range(&create);
					self.set_create_anchor(bounds, start, end);
					return Some(
						canvas::Action::publish(Message::EventDraft(
							EventDraftMessage::EventDraftStarted {
								start: self.time_at(start),
								end: self.time_at(end),
							},
						))
						.and_capture(),
					);
				}

				let drag = state.drag.take()?;

				// Let go over a time block, a task or habit goes into it and
				// keeps out of the time it was dragged to.
				if let Some(block) = drag.into {
					return Some(
						canvas::Action::publish(Message::TimeBlocking(
							crate::timeblocking::Action::IntoBlock(drag.id, block),
						))
						.and_capture(),
					);
				}

				// A press that never moved is a click, not a drag.
				let action =
					if drag.preview_start == drag.start_min && drag.preview_end == drag.end_min {
						canvas::Action::publish(Message::Event(EventMessage::EventOpened(drag.id)))
					} else {
						canvas::Action::publish(Message::Event(EventMessage::EventTimeChanged {
							id: drag.id,
							start: self.time_at(drag.preview_start),
							end: self.time_at(drag.preview_end),
						}))
					};

				Some(action.and_capture())
			}
			_ => None,
		}
	}

	fn mouse_interaction(
		&self,
		state: &Self::State,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> mouse::Interaction {
		if self.alarm_mode {
			return match cursor.position_in(bounds) {
				Some(point) if self.alarm_can_be_set(point.y) => mouse::Interaction::Crosshair,
				Some(_) => mouse::Interaction::NotAllowed,
				None => mouse::Interaction::default(),
			};
		}

		if self.external_drag {
			return mouse::Interaction::Grabbing;
		}

		if self.draft_selection.is_some()
			&& let Some(draft_drag) = state.draft_drag()
		{
			return match draft_drag.mode {
				DragMode::Move => mouse::Interaction::Grabbing,
				DragMode::ResizeStart | DragMode::ResizeEnd => {
					mouse::Interaction::ResizingVertically
				}
			};
		}

		if self.draft_open {
			return match cursor
				.position_in(bounds)
				.and_then(|point| self.grab_draft(point, bounds.width))
			{
				Some((_, _, DragMode::Move)) => mouse::Interaction::Grab,
				Some((_, _, DragMode::ResizeStart | DragMode::ResizeEnd)) => {
					mouse::Interaction::ResizingVertically
				}
				None => mouse::Interaction::default(),
			};
		}

		if cursor
			.position_in(bounds)
			.is_some_and(|point| self.alarm_at(point, bounds.width).is_some())
		{
			return mouse::Interaction::Pointer;
		}
		if cursor
			.position_in(bounds)
			.is_some_and(|point| self.travel_at(point, bounds.width).is_some())
		{
			return mouse::Interaction::Pointer;
		}
		if state.create().is_some() {
			return mouse::Interaction::Crosshair;
		}

		if let Some(drag) = state.drag() {
			return match drag.mode {
				DragMode::Move => mouse::Interaction::Grabbing,
				DragMode::ResizeStart | DragMode::ResizeEnd => {
					mouse::Interaction::ResizingVertically
				}
			};
		}

		if let Some(point) = cursor.position_in(bounds) {
			if let Some(index) = self.hit(Some(point), bounds.width)
				&& self.blocks[index].pending
			{
				return mouse::Interaction::NotAllowed;
			}
			for block in self.blocks.iter().filter(|block| block.time_block) {
				let (_, focus, plan) = block_actions(self.block_rect(block, bounds.width));
				if focus.contains(point) || plan.contains(point) {
					return mouse::Interaction::Pointer;
				}
			}
			if self.record_at(point, bounds.width).is_some()
				|| self.completion_at(point, bounds.width).is_some()
				|| self.sleep_timer_at(point, bounds.width).is_some()
				|| self.mark_at(point, bounds.width).is_some()
			{
				return mouse::Interaction::Pointer;
			}
		}

		match cursor
			.position_in(bounds)
			.and_then(|point| self.grab(point, bounds.width))
		{
			Some((index, mode)) if self.draggable(index) => match mode {
				DragMode::Move => mouse::Interaction::Grab,
				DragMode::ResizeStart | DragMode::ResizeEnd => {
					mouse::Interaction::ResizingVertically
				}
			},
			Some(_) => mouse::Interaction::Pointer,
			None => mouse::Interaction::default(),
		}
	}

	fn draw(
		&self,
		state: &Self::State,
		renderer: &Renderer,
		theme: &Theme,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Vec<Geometry> {
		// A cancelled drag is cleared here too, so the rebuilt view shows the
		// block back at its original time without waiting for another event.
		state.cancel_drag(self.cancel_token);
		// The dragged block is left out of the cached grid and drawn on top
		// instead, so the preview can follow the pointer without retracing the
		// day. Retrace stationary blocks only when their joined corners change.
		let drag = state.drag();
		let corners = drag.as_ref().map(|drag| self.preview_corners(drag));
		let dragging = drag
			.as_ref()
			.and_then(|drag| self.blocks.iter().position(|block| block.id == drag.id));
		let key = cache_key(
			&self.blocks,
			self.hour_height,
			self.gutter,
			self.compact,
			self.day_start_hour,
			dragging,
		)
		.wrapping_mul(31)
		.wrapping_add(travel_key(&self.travel))
		.wrapping_mul(31)
		.wrapping_add(self.time_format as u64)
		.wrapping_mul(31)
		.wrapping_add(corners.as_deref().map_or(0, corners_key))
		.wrapping_mul(31)
		.wrapping_add(invitation_key(&self.blocks, theme));
		if state.key.get() != key {
			state.grid.clear();
			state.key.set(key);
		}

		let grid = state.grid.draw(renderer, bounds.size(), |frame| {
			self.draw_grid(frame, theme, dragging, corners.as_deref());
			self.draw_travel(
				frame,
				corners.as_deref().map(|all| &all[self.blocks.len()..]),
			);
		});

		let mut overlay = Frame::new(renderer, bounds.size());
		let mut top: Option<Frame> = None;
		// A task in the air can land anywhere on the grid, so tinting the whole
		// day in the theme's primary color reads as one big drop target.
		if self.external_drag && !self.alarm_mode {
			overlay.fill_rectangle(
				Point::new(self.gutter, 0.0),
				Size::new((bounds.width - self.gutter).max(0.0), bounds.height),
				theme
					.extended_palette()
					.primary
					.base
					.color
					.scale_alpha(0.10),
			);
			if let Some(preview) = &self.drop_preview {
				let frame = top.get_or_insert_with(|| Frame::new(renderer, bounds.size()));
				self.draw_block(frame, theme, preview);
				let rect = self.block_rect(preview, bounds.width);
				frame.stroke(
					&Path::rounded_rectangle(
						Point::new(rect.x, rect.y),
						Size::new(rect.width, rect.height),
						EVENT_RADIUS.into(),
					),
					Stroke {
						style: Style::Solid(theme.extended_palette().primary.strong.color),
						width: 2.0,
						..Stroke::default()
					},
				);
			}
		}
		// The block a task is about to go into, or waiting to while its
		// repeat is asked about, stays outlined.
		if !self.alarm_mode
			&& let Some(id) = &self.drop_block
			&& let Some(block) = self.blocks.iter().find(|block| &block.id == id)
		{
			self.draw_block_drop(&mut overlay, theme, block);
		}
		self.draw_needle(&mut overlay);
		self.draw_alarms(&mut overlay, cursor.position_in(bounds));
		let hover = if !self.alarm_mode
			&& state.create().is_none()
			&& !self.draft_open
			&& self.selection.is_none()
			&& drag.is_none()
			&& !self.external_drag
		{
			self.hover_at(cursor.position_in(bounds), bounds.width)
		} else {
			None
		};
		if let Some(index) = self
			.blocks
			.iter()
			.position(|block| self.planned_block.as_deref() == Some(block.id.as_str()))
			&& dragging != Some(index)
			&& !matches!(hover, Some(HoverTarget::Event(hovered, _)) if hovered == index)
		{
			self.draw_hover(
				&mut overlay,
				theme,
				HoverTarget::Event(index, HoverPart::Body),
			);
		}
		if self.alarm_mode {
			if let Some(point) = cursor.position_in(bounds) {
				self.draw_alarm_cursor(&mut overlay, point);
			}
		} else if self.draft_selection.is_some()
			&& let Some(draft_drag) = state.draft_drag()
		{
			let frame = top.get_or_insert_with(|| Frame::new(renderer, bounds.size()));
			self.draw_create(
				frame,
				theme,
				draft_drag.preview_start,
				draft_drag.preview_end,
				true,
			);
		} else if let Some((start, end)) = self.draft_selection {
			self.set_create_anchor(bounds, start, end);
			let frame = top.get_or_insert_with(|| Frame::new(renderer, bounds.size()));
			self.draw_create(frame, theme, start, end, true);
		} else if let Some(create) = state.create() {
			let (start, end) = self.create_range(&create);
			let frame = top.get_or_insert_with(|| Frame::new(renderer, bounds.size()));
			self.draw_create(frame, theme, start, end, false);
		} else if let Some((start, end)) = self.selection {
			let frame = top.get_or_insert_with(|| Frame::new(renderer, bounds.size()));
			self.draw_create(frame, theme, start, end, false);
		} else if let Some(drag) = drag {
			let frame = top.get_or_insert_with(|| Frame::new(renderer, bounds.size()));
			if let Some(block) = &drag.into {
				self.draw_into(frame, theme, &drag, block);
			} else {
				let joined = dragging
					.and_then(|index| corners.as_ref().map(|corners| corners[index]))
					.unwrap_or_default();
				self.draw_drag(frame, theme, &drag, joined);
			}
		} else if let Some(target) = hover {
			self.draw_hover(&mut overlay, theme, target);
		}

		let mut layers = vec![grid, overlay.into_geometry()];
		if let Some(frame) = top {
			layers.push(frame.into_geometry());
		}
		layers
	}
}

impl DayCanvas {
	/// Joins at the preview's times, keeping the columns drawn during the drag.
	pub(super) fn preview_corners(&self, drag: &Drag) -> Vec<layout::Joined> {
		let spans: Vec<_> = self
			.blocks
			.iter()
			.map(|block| {
				let (start, end) = if block.id == drag.id {
					// Held over a time block, it is out of the grid, so
					// nothing joins it.
					if drag.into.is_some() {
						(0, 0)
					} else {
						(drag.preview_start, drag.preview_end)
					}
				} else {
					(block.start_min, block.end_min)
				};
				layout::Span {
					start_min: start.clamp(0, DAY_MINUTES),
					end_min: end.clamp(0, DAY_MINUTES),
				}
			})
			.collect();
		corner_joins(&spans, &self.blocks, &self.travel, self.hour_height / 60.0)
	}

	fn draw_grid(
		&self,
		frame: &mut Frame,
		theme: &Theme,
		dragging: Option<usize>,
		corners: Option<&[layout::Joined]>,
	) {
		let grid_left = self.gutter;
		let label_size = if self.compact { 10.0 } else { 11.0 };

		for hour in 0..24 {
			let y = hour as f32 * self.hour_height;
			frame.stroke(
				&Path::line(Point::new(grid_left, y), Point::new(frame.width(), y)),
				Stroke {
					style: Style::Solid(HOUR_LINE),
					width: 1.0,
					..Stroke::default()
				},
			);

			if self.gutter <= BARE_GUTTER {
				continue;
			}
			fill_glyphs(
				frame,
				Text {
					content: calendar::time_format::hour(
						(self.day_start_hour + hour) % 24,
						self.time_format,
					),
					position: Point::new(self.gutter - 6.0, y + 2.0),
					color: colors::GUTTER_TEXT,
					size: Pixels(label_size),
					font: Font::DEFAULT,
					align_x: iced::alignment::Horizontal::Right.into(),
					align_y: iced::alignment::Vertical::Top,
					line_height: text::LineHeight::default(),
					shaping: text::Shaping::Basic,
					max_width: self.gutter - 8.0,
				},
			);
		}

		for (index, block) in self.blocks.iter().enumerate() {
			// The dragged block is drawn on top of the cache instead.
			if Some(index) == dragging {
				continue;
			}
			self.draw_block_with_radius(
				frame,
				theme,
				block,
				joined_radius(corners.map_or(block.joined, |corners| corners[index])),
			);
		}
	}

	/// Outlines the time block a task in the air would join.
	fn draw_block_drop(&self, frame: &mut Frame, theme: &Theme, block: &Block) {
		let color = theme.extended_palette().primary.strong.color;
		let bounds = self.block_rect(block, frame.width());
		frame.stroke(
			&Path::rounded_rectangle(
				Point::new(bounds.x, bounds.y),
				Size::new(bounds.width, bounds.height),
				block.radius(),
			),
			Stroke {
				style: Style::Solid(color),
				width: 2.0,
				..Stroke::default()
			},
		);
	}

	/// Draws one event block with its label, actions and planned capacity.
	pub(super) fn draw_block(&self, frame: &mut Frame, theme: &Theme, block: &Block) {
		self.draw_block_with_radius(frame, theme, block, block.radius());
	}

	fn draw_block_with_radius(
		&self,
		frame: &mut Frame,
		theme: &Theme,
		block: &Block,
		radius: iced::border::Radius,
	) {
		{
			let block_bounds = self.block_rect(block, frame.width());
			let border = event_border(false);
			let shape = Path::rounded_rectangle(
				Point::new(block_bounds.x, block_bounds.y),
				Size::new(block_bounds.width, block_bounds.height),
				radius,
			);

			let (fill, ink) = block.paint(theme);
			// Canvas fills have no shadow of their own, so two faint offset
			// copies of the block stand in for one.
			for (drop, alpha) in EVENT_DROPS {
				frame.fill(
					&Path::rounded_rectangle(
						Point::new(block_bounds.x, block_bounds.y + drop),
						Size::new(block_bounds.width, block_bounds.height),
						radius,
					),
					Color::BLACK.scale_alpha(alpha),
				);
			}
			frame.fill(&shape, fill);
			if block.time_block {
				let total: u32 = block.tasks.iter().map(|t| t.2).sum();
				let visible_start = block.start_min.max(0) as f32;
				let visible_end = block.end_min.min(DAY_MINUTES) as f32;
				let occupied_end = (block.start_min as f32 + total as f32).min(visible_end);
				let occupied = ((occupied_end - visible_start).max(0.0)
					/ (visible_end - visible_start).max(1.0))
				.min(1.0);
				frame.fill_rectangle(
					Point::new(block_bounds.x, block_bounds.y),
					Size::new(block_bounds.width, block_bounds.height * occupied),
					BLOCK_FILLED,
				);
			}
			// An unconfirmed write is outlined in grey with an italic label,
			// so the block reads as not yet final until Google answers.
			frame.stroke(
				&shape,
				if block.pending {
					Stroke {
						style: Style::Solid(crate::ui::controls::PENDING_BORDER),
						width: 2.0,
						..Stroke::default()
					}
				} else if block.invitation {
					invitation_edge(theme)
				} else {
					Stroke {
						style: Style::Solid(border.color),
						width: border.width,
						..Stroke::default()
					}
				},
			);

			let title_size = self.title_size();
			let label_bounds = label_bounds(block, block_bounds);
			if let Some(completion) = block.completion() {
				let checkbox = completion_bounds(actions_bounds(block, block_bounds)).1;
				draw_completion_checkbox(frame, checkbox, completion.completed(), ink, false);
			}
			let text_bottom = if label_bounds.height >= MIN_LABEL_HEIGHT {
				draw_block_label(
					frame,
					label_bounds,
					&block.title,
					&block.when,
					ink,
					title_size,
					block.pending,
				)
			} else {
				label_bounds.y
			};
			draw_marks(
				frame,
				label_bounds,
				text_bottom,
				self.compact,
				block.marked(),
				ink,
			);
			if block.time_block {
				let (_, focus, plan) = block_actions(block_bounds);
				draw_action(frame, focus, "Focus", ink);
				draw_action(frame, plan, "Plan", ink);
			} else if block.habit.is_some() {
				draw_action(frame, habit_actions(block_bounds).1, "Record", ink);
			} else if let Some(timer) = block.sleep_timer {
				draw_action(frame, sleep_actions(block_bounds).1, timer.label(), ink);
			}
		}
	}

	/// Draws the gray boxes for the trips, over the events they lead to.
	fn draw_travel(&self, frame: &mut Frame, corners: Option<&[layout::Joined]>) {
		let size = if self.compact { 10.0 } else { 11.0 };

		for (index, trip) in self.travel.iter().enumerate() {
			let bounds = self.travel_rect(trip, frame.width());
			let shape = Path::rounded_rectangle(
				Point::new(bounds.x, bounds.y),
				Size::new(bounds.width, bounds.height),
				joined_radius(corners.map_or(trip.joined, |corners| corners[index])),
			);

			frame.fill(&shape, colors::TRAVEL);
			frame.stroke(
				&shape,
				Stroke {
					style: Style::Solid(TRAVEL_EDGE),
					width: 1.0,
					..Stroke::default()
				},
			);

			// A trip too short for a line of words is left blank.
			if bounds.height < TRAVEL_LABEL_HEIGHT {
				continue;
			}
			let room = (bounds.width - BLOCK_PADDING - BLOCK_PADDING_RIGHT).max(8.0);
			fill_glyphs(
				frame,
				Text {
					content: fit_line(&trip.label, size, room),
					position: Point::new(bounds.x + BLOCK_PADDING, bounds.y + 2.0),
					color: on_color(colors::TRAVEL),
					size: Pixels(size),
					font: Font::DEFAULT,
					align_x: iced::alignment::Horizontal::Left.into(),
					align_y: iced::alignment::Vertical::Top,
					line_height: text::LineHeight::default(),
					shaping: text::Shaping::Basic,
					max_width: room,
				},
			);
		}
	}

	/// Where a trip's box sits: on the event it belongs to, hanging off its
	/// start (or its end, for the trip home) by as long as the trip takes. A
	/// trip whose time isn't known yet is drawn just tall enough for its words.
	pub(super) fn travel_rect(&self, trip: &TravelBox, width: f32) -> Rectangle {
		let minute_height = self.hour_height / 60.0;
		let grid_width = (width - self.gutter).max(40.0);
		let columns = trip.columns.max(1) as f32;
		let height = if trip.minutes == 0 {
			TRAVEL_LABEL_HEIGHT
		} else {
			(trip.minutes as f32 * minute_height).max(TRAVEL_MIN_HEIGHT)
		};
		let anchor = trip.anchor_min as f32 * minute_height;
		let span = trip.column_span.max(1) as f32;
		let box_width = (span * grid_width / columns - EVENT_GAP).max(8.0);

		Rectangle {
			x: self.gutter + trip.column as f32 * (grid_width / columns) + EVENT_GAP / 2.0,
			y: if trip.below {
				anchor
			} else {
				(anchor - height).max(0.0)
			},
			width: box_width,
			height,
		}
	}

	/// The trip box under a grid point, if any. The last drawn is on top.
	pub(super) fn travel_at(&self, point: Point, width: f32) -> Option<&TravelBox> {
		self.travel
			.iter()
			.rev()
			.find(|trip| self.travel_rect(trip, width).contains(point))
	}

	pub(super) fn draw_needle(&self, frame: &mut Frame) {
		let Some(minutes) = self.needle else {
			return;
		};

		let y = (minutes as f32 * (self.hour_height / 60.0)).clamp(0.0, frame.height());
		frame.stroke(
			&Path::line(Point::new(self.gutter, y), Point::new(frame.width(), y)),
			Stroke {
				style: Style::Solid(colors::NEEDLE),
				width: 2.0,
				..Stroke::default()
			},
		);
		frame.fill(
			&Path::circle(Point::new(self.gutter, y), NEEDLE_RADIUS),
			colors::NEEDLE,
		);
	}

	/// The pixel row a minute of the day sits on.
	pub(super) fn y_of(&self, minutes: i32) -> f32 {
		minutes as f32 * (self.hour_height / 60.0)
	}

	/// The minute of the day under a grid pixel, to the whole minute.
	///
	/// Alarms are exact where events snap to the quarter hour, so the needle
	/// follows the pointer minute by minute.
	pub(super) fn alarm_minute(&self, y: f32) -> i32 {
		let minute_height = self.hour_height / 60.0;

		((y / minute_height).round() as i32).clamp(0, DAY_MINUTES)
	}

	/// Whether an alarm can be set at the minute under a grid pixel.
	pub(super) fn alarm_can_be_set(&self, y: f32) -> bool {
		alarms::can_set(crate::clock::now(), self.time_at(self.alarm_minute(y)))
	}

	/// What alarm setting mode does with the pointer: the needle follows it,
	/// and a click sets the alarm if its time is still to come.
	pub(super) fn alarm_mode_update(
		&self,
		event: &iced::Event,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		match event {
			iced::Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) => {
				Some(canvas::Action::request_redraw())
			}
			iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
				let point = cursor.position_in(bounds)?;
				let at = self.time_at(self.alarm_minute(point.y));

				// A time that has passed is refused here as well as where the
				// alarm is set, and the click is still taken so it cannot fall
				// through to an event underneath.
				if alarms::can_set(crate::clock::now(), at) {
					Some(
						canvas::Action::publish(Message::Alarms(alarms::Action::Place(at)))
							.and_capture(),
					)
				} else {
					Some(canvas::Action::capture())
				}
			}
			_ => None,
		}
	}

	/// The pill an alarm's label sits in, above the right end of its needle.
	pub(super) fn alarm_pill(&self, mark: &AlarmMark, width: f32) -> Rectangle {
		let size = Size::new(self.alarm_pill_width(&mark.label, width), ALARM_PILL_HEIGHT);
		let y = self.y_of(mark.minutes);

		Rectangle {
			x: (width - size.width - ALARM_PILL_MARGIN).max(self.gutter),
			// Below the needle instead when there is no room above it.
			y: if y >= size.height + 2.0 {
				y - size.height - 1.0
			} else {
				y + 2.0
			},
			width: size.width,
			height: size.height,
		}
	}

	pub(super) fn alarm_pill_width(&self, label: &str, width: f32) -> f32 {
		let room = (width - self.gutter - ALARM_PILL_MARGIN * 2.0).max(24.0);

		(text_width_of(label, ALARM_PILL_TEXT) + 12.0).min(room)
	}

	/// The alarm under a grid point, if any.
	///
	/// The pill and the dot on the gutter always count. The needle's own line
	/// only counts where no event is, so an alarm never makes the event it
	/// crosses impossible to click.
	pub(super) fn alarm_at(&self, point: Point, width: f32) -> Option<u64> {
		let free = self.hit(Some(point), width).is_none();

		self.alarms.iter().rev().find_map(|mark| {
			let y = self.y_of(mark.minutes);
			let on_pill = self.alarm_pill(mark, width).contains(point);
			let on_dot = point.distance(Point::new(self.gutter, y)) <= NEEDLE_RADIUS + 3.0;
			let on_line = free && point.x >= self.gutter && (point.y - y).abs() <= 4.0;

			(on_pill || on_dot || on_line).then_some(mark.id)
		})
	}

	/// Draws every alarm's needle, with the one under the pointer thicker.
	pub(super) fn draw_alarms(&self, frame: &mut Frame, pointer: Option<Point>) {
		let hovered = if self.alarm_mode {
			None
		} else {
			pointer.and_then(|point| self.alarm_at(point, frame.width()))
		};

		for mark in &self.alarms {
			let y = self.y_of(mark.minutes).clamp(0.0, frame.height());
			let lit = hovered == Some(mark.id);

			frame.stroke(
				&Path::line(Point::new(self.gutter, y), Point::new(frame.width(), y)),
				Stroke {
					style: Style::Solid(colors::ALARM),
					width: if lit { 3.5 } else { 2.0 },
					..Stroke::default()
				},
			);
			frame.fill(
				&Path::circle(Point::new(self.gutter, y), NEEDLE_RADIUS),
				colors::ALARM,
			);

			let pill = self.alarm_pill(mark, frame.width());
			let label = fit_line(&mark.label, ALARM_PILL_TEXT, pill.width - 8.0);
			draw_pill(frame, pill, &label, colors::ALARM);
		}
	}

	/// Draws the needle that follows the pointer in alarm setting mode, with
	/// its offset from now beside it.
	///
	/// The needle goes grey and the offset turns negative once the pointer is
	/// over a time that has passed, which is the one place an alarm cannot go.
	pub(super) fn draw_alarm_cursor(&self, frame: &mut Frame, pointer: Point) {
		let minutes = self.alarm_minute(pointer.y);
		let at = self.time_at(minutes);
		let now = crate::clock::now();

		let color = if alarms::can_set(now, at) {
			colors::ALARM
		} else {
			colors::ALARM_REFUSED
		};
		let y = self.y_of(minutes);

		frame.stroke(
			&Path::line(Point::new(self.gutter, y), Point::new(frame.width(), y)),
			Stroke {
				style: Style::Solid(color),
				width: 2.0,
				..Stroke::default()
			},
		);
		frame.fill(
			&Path::circle(Point::new(self.gutter, y), NEEDLE_RADIUS),
			color,
		);

		let label = alarms::offset_label(alarms::minutes_between(now, at));
		let width = text_width_of(&label, ALARM_PILL_TEXT) + 12.0;
		let x = (pointer.x + 14.0).clamp(
			self.gutter + 4.0,
			(frame.width() - width - 4.0).max(self.gutter),
		);
		let top = if y >= ALARM_PILL_HEIGHT + 4.0 {
			y - ALARM_PILL_HEIGHT - 3.0
		} else {
			y + 5.0
		};

		draw_pill(
			frame,
			Rectangle {
				x,
				y: top,
				width,
				height: ALARM_PILL_HEIGHT,
			},
			&label,
			color,
		);
	}

	pub(super) fn draw_hover(&self, frame: &mut Frame, theme: &Theme, target: HoverTarget) {
		let (bounds, radius) = match target {
			HoverTarget::Event(index, _) => {
				let Some(block) = self.blocks.get(index) else {
					return;
				};
				(self.block_rect(block, frame.width()), block.radius())
			}
			HoverTarget::Travel(index) => {
				let Some(trip) = self.travel.get(index) else {
					return;
				};
				(
					self.travel_rect(trip, frame.width()),
					joined_radius(trip.joined),
				)
			}
		};
		let border = event_border(true);
		frame.stroke(
			&Path::rounded_rectangle(bounds.position(), bounds.size(), radius),
			Stroke {
				style: Style::Solid(border.color),
				width: border.width,
				..Stroke::default()
			},
		);
		let HoverTarget::Event(index, part) = target else {
			return;
		};
		let block = &self.blocks[index];
		let (_, ink) = block.paint(theme);
		match part {
			HoverPart::Body => {}
			HoverPart::Action(bounds) => {
				let shape = Path::rounded_rectangle(
					bounds.position(),
					bounds.size(),
					BLOCK_ACTION_RADIUS.into(),
				);
				frame.fill(&shape, ink.scale_alpha(0.09));
				frame.stroke(
					&shape,
					Stroke {
						style: Style::Solid(border.color),
						width: 1.0,
						..Stroke::default()
					},
				);
			}
			HoverPart::Checkbox(bounds) => {
				if let Some(completion) = block.completion() {
					draw_completion_checkbox(frame, bounds, completion.completed(), ink, true);
				}
			}
		}
	}

	/// Draws the block being dragged at its preview position, in its own
	/// color with a black outline.
	fn draw_drag(&self, frame: &mut Frame, theme: &Theme, drag: &Drag, joined: layout::Joined) {
		let Some(block) = self.blocks.iter().find(|block| block.id == drag.id) else {
			return;
		};
		let bounds = self.rect_for(block, frame.width(), drag.preview_start, drag.preview_end);
		let shape = Path::rounded_rectangle(
			Point::new(bounds.x, bounds.y),
			Size::new(bounds.width, bounds.height),
			joined_radius(joined),
		);

		let (fill, ink) = block.paint(theme);
		frame.fill(&shape, fill);
		frame.stroke(
			&shape,
			Stroke {
				style: Style::Solid(Color::BLACK),
				width: 2.0,
				..Stroke::default()
			},
		);

		let title_size = if self.compact { 11.0 } else { 12.0 };

		// The label shows the time the event will land on, not the one it had.
		let when = self.range_label(drag.preview_start, drag.preview_end);
		let text_bottom =
			draw_block_label(frame, bounds, &block.title, &when, ink, title_size, false);
		draw_marks(
			frame,
			bounds,
			text_bottom,
			self.compact,
			block.marked(),
			ink,
		);
	}

	/// Draws a task or habit dragged over a time block as letting go would
	/// leave it: the block lit up, and the item as a card inside it, after
	/// the block's planned tasks where it would be planned, in place of the
	/// time it was dragged to.
	pub(super) fn draw_into(&self, frame: &mut Frame, theme: &Theme, drag: &Drag, block: &str) {
		let (Some(item), Some(block)) = (
			self.blocks.iter().find(|item| item.id == drag.id),
			self.blocks.iter().find(|other| other.id == block),
		) else {
			return;
		};
		let accent = theme.extended_palette().primary.strong.color;
		let bounds = self.block_rect(block, frame.width());
		frame.fill(
			&Path::rounded_rectangle(bounds.position(), bounds.size(), block.radius()),
			accent.scale_alpha(0.18),
		);
		self.draw_block_drop(frame, theme, block);

		let card = self.card_in_block(item, block, frame.width());
		let shape = Path::rounded_rectangle(card.position(), card.size(), EVENT_RADIUS.into());
		frame.fill(&shape, item.color);
		frame.stroke(
			&shape,
			Stroke {
				style: Style::Solid(accent),
				width: 2.0,
				..Stroke::default()
			},
		);
		let ink = on_color(item.color);
		let size = if self.compact { 10.0 } else { 11.0 };
		draw_block_label(
			frame,
			card,
			&item.title,
			&format!("Into {}", block.title),
			ink,
			size,
			false,
		);
	}

	/// Where the card for `item` sits in `block` while it is dragged over it:
	/// in the block's label column, below the planned tasks, as tall as the
	/// time it would take up. It stays inside the block, and below the
	/// block's title and time where there is room for them all.
	pub(super) fn card_in_block(&self, item: &Block, block: &Block, width: f32) -> Rectangle {
		const INSET: f32 = 3.0;
		let bounds = self.block_rect(block, width);
		let label = block_actions(bounds).0;
		let minute_height = self.hour_height / 60.0;
		let planned: u32 = block.tasks.iter().map(|task| task.2).sum();
		let after = (block.start_min + planned as i32)
			.clamp(block.start_min.max(0), block.end_min.min(DAY_MINUTES));
		let title_size = if self.compact { 11.0 } else { 12.0 };
		let below_label = bounds.y
			+ BLOCK_TOP
			+ line_height(title_size)
			+ BLOCK_GAP
			+ line_height(title_size - 1.0);
		let room = (bounds.height - 2.0 * INSET).max(0.0);
		let one_line = line_height(if self.compact { 10.0 } else { 11.0 }) + 4.0;
		let height = (item.block_minutes.unwrap_or(30) as f32 * minute_height)
			.max(one_line)
			.min(room);
		let lowest = bounds.y + bounds.height - INSET - height;
		Rectangle {
			x: label.x + INSET,
			y: self
				.y_of(after)
				.max(below_label)
				.min(lowest)
				.max(bounds.y + INSET),
			width: (label.width - 2.0 * INSET).max(8.0),
			height,
		}
	}

	/// The time block a task or habit dragged to `point` would go into: the
	/// one under the pointer. Only a move takes one, so resizing still only
	/// changes the time.
	pub(super) fn block_to_join(&self, drag: &Drag, point: Point, width: f32) -> Option<String> {
		if drag.mode != DragMode::Move {
			return None;
		}
		self.blocks
			.iter()
			.find(|block| block.id == drag.id)?
			.block_minutes?;
		self.blocks
			.iter()
			.rev()
			.find(|block| {
				block.time_block
					&& !block.pending
					&& block.id != drag.id
					&& self.block_rect(block, width).contains(point)
			})
			.map(|block| block.id.clone())
	}

	/// Which block is under the pointer, and which part of it was grabbed.
	///
	/// The top and bottom edges resize; the middle moves. The edge zone is
	/// capped at a third of the block so a short event still has a middle.
	pub(super) fn grab(&self, point: Point, width: f32) -> Option<(usize, DragMode)> {
		let index = self.hit(Some(point), width)?;
		let block = self.blocks.get(index)?;
		let bounds = self.block_rect(block, width);
		let edge = EDGE_GRAB.min(bounds.height / 3.0);

		let mode = if block.start_min >= 0 && point.y - bounds.y <= edge {
			DragMode::ResizeStart
		} else if block.end_min <= DAY_MINUTES && bounds.y + bounds.height - point.y <= edge {
			DragMode::ResizeEnd
		} else {
			DragMode::Move
		};

		Some((index, mode))
	}

	pub(super) fn completion_at(&self, point: Point, width: f32) -> Option<(&str, Completion)> {
		let block = self.blocks.get(self.hit(Some(point), width)?)?;
		let completion = block.completion()?;
		let bounds = self.block_rect(block, width);
		completion_bounds(bounds)
			.1
			.contains(point)
			.then_some((block.id.as_str(), completion))
	}

	/// The night whose Start/Finish sleep button is under a grid point.
	pub(super) fn sleep_timer_at(&self, point: Point, width: f32) -> Option<&str> {
		self.blocks.iter().rev().find_map(|block| {
			block.sleep_timer?;
			sleep_actions(self.block_rect(block, width))
				.1
				.contains(point)
				.then_some(block.id.as_str())
		})
	}

	/// How large a block's title is written.
	fn title_size(&self) -> f32 {
		if self.compact { 11.0 } else { 12.0 }
	}

	/// What the note or location icon under a grid point opens, if there is
	/// one. A little slack around each icon keeps it from being missed.
	pub(super) fn mark_at(&self, point: Point, width: f32) -> Option<Message> {
		let block = self.blocks.get(self.hit(Some(point), width)?)?;
		if block.note.is_none() && block.location.is_none() {
			return None;
		}
		let bounds = label_bounds(block, self.block_rect(block, width));
		let text_bottom = if bounds.height >= MIN_LABEL_HEIGHT {
			label_layout(bounds, &block.title, &block.when, self.title_size()).bottom
		} else {
			bounds.y
		};
		let marks = marks(block.note.is_some(), block.location.is_some());
		let (mark, _) = mark_slots(bounds, text_bottom, self.compact, marks)
			.into_iter()
			.find(|(_, rect)| mark_target(*rect).contains(point))?;
		match mark {
			Mark::Note => block
				.note
				.clone()
				.map(|id| Message::Notes(crate::notes::Action::Open(id))),
			Mark::Location => block
				.location
				.clone()
				.map(|url| Message::Travel(crate::travel::Action::OpenLocation(url))),
		}
	}

	/// The habit and day of the Record button under a grid point, if any.
	pub(super) fn record_at(&self, point: Point, width: f32) -> Option<(&str, NaiveDate)> {
		self.blocks.iter().rev().find_map(|block| {
			let (id, day) = block.habit.as_ref()?;
			habit_actions(self.block_rect(block, width))
				.1
				.contains(point)
				.then_some((id.as_str(), *day))
		})
	}

	/// Whether the block at this index can be dragged at all.
	pub(super) fn draggable(&self, index: usize) -> bool {
		self.blocks
			.get(index)
			.is_some_and(|block| block.editable && !block.pending)
	}

	/// The drag as it stands with the pointer at `cursor_y`.
	///
	/// The travel is snapped to [`SNAP_MINUTES`] and added to the times the
	/// drag started from, so the event keeps its offset and a press that does
	/// not move leaves the times untouched.
	pub(super) fn preview(&self, drag: &Drag, cursor_y: f32) -> Drag {
		let minute_height = self.hour_height / 60.0;
		let travel = (cursor_y - drag.origin_y) / minute_height;
		let delta = (travel / SNAP_MINUTES as f32).round() as i32 * SNAP_MINUTES;
		let duration = drag.end_min - drag.start_min;
		// Keep any part outside this day. Clamping the stored interval to
		// the visible slice would shorten an overnight event on its first edit.
		let lower = drag.start_min.min(0);
		let upper = drag.end_min.max(DAY_MINUTES);

		let (start, end) = match drag.mode {
			DragMode::Move => {
				let start = (drag.start_min + delta).clamp(lower, upper - duration);
				(start, start + duration)
			}
			DragMode::ResizeStart => {
				let start = (drag.start_min + delta).clamp(lower, drag.end_min - MIN_DURATION);
				(start, drag.end_min)
			}
			DragMode::ResizeEnd => {
				let end = (drag.end_min + delta).clamp(drag.start_min + MIN_DURATION, upper);
				(drag.start_min, end)
			}
		};

		Drag {
			preview_start: start,
			preview_end: end,
			..drag.clone()
		}
	}

	/// The minute-of-day a grid pixel lands on, snapped to the quarter hour
	/// and clamped to the day.
	pub(super) fn snap_minute(&self, y: f32) -> i32 {
		let minute_height = self.hour_height / 60.0;
		let minutes = (y / minute_height).round() as i32;
		let snapped = (minutes as f32 / SNAP_MINUTES as f32).round() as i32 * SNAP_MINUTES;
		snapped.clamp(0, DAY_MINUTES)
	}

	/// The span a new-event drag covers.
	///
	/// A click, or a drag too short to be a real span, gets
	/// [`DEFAULT_DURATION`] from where it started, the way Google Calendar
	/// does. The span is then clamped so it stays inside the day and never
	/// inverts.
	pub(super) fn create_range(&self, create: &CreateDrag) -> (i32, i32) {
		let (mut start, mut end) = if create.anchor_min <= create.head_min {
			(create.anchor_min, create.head_min)
		} else {
			(create.head_min, create.anchor_min)
		};

		if end - start < MIN_DURATION {
			end = start + DEFAULT_DURATION;
		}

		start = start.clamp(0, DAY_MINUTES - MIN_DURATION);
		end = end.clamp(start + MIN_DURATION, DAY_MINUTES);
		(start, end)
	}

	/// The rectangle of the uncommitted draft block on this grid.
	pub(super) fn draft_rect(&self, start: i32, end: i32, width: f32) -> Rectangle {
		let minute_height = self.hour_height / 60.0;
		let grid_width = (width - self.gutter).max(40.0);
		Rectangle {
			x: self.gutter + EVENT_GAP / 2.0,
			y: start as f32 * minute_height,
			width: (grid_width - EVENT_GAP).max(8.0),
			height: ((end - start) as f32 * minute_height).max(16.0),
		}
	}

	/// Which part of the adjustable draft block is under `point`, if any.
	pub(super) fn grab_draft(&self, point: Point, width: f32) -> Option<(i32, i32, DragMode)> {
		let (start, end) = self.draft_selection?;
		let bounds = self.draft_rect(start, end, width);
		if !bounds.contains(point) {
			return None;
		}
		let edge = EDGE_GRAB.min(bounds.height / 3.0);
		let mode = if start >= 0 && point.y - bounds.y <= edge {
			DragMode::ResizeStart
		} else if end <= DAY_MINUTES && bounds.y + bounds.height - point.y <= edge {
			DragMode::ResizeEnd
		} else {
			DragMode::Move
		};
		Some((start, end, mode))
	}

	/// The draft block drag as it stands with the pointer at `cursor_y`.
	pub(super) fn preview_draft(&self, drag: &DraftDrag, cursor_y: f32) -> DraftDrag {
		let minute_height = self.hour_height / 60.0;
		let travel = (cursor_y - drag.origin_y) / minute_height;
		let delta = (travel / SNAP_MINUTES as f32).round() as i32 * SNAP_MINUTES;
		let duration = drag.end_min - drag.start_min;
		let (start, end) = match drag.mode {
			DragMode::Move => {
				let start = (drag.start_min + delta).clamp(0, DAY_MINUTES - duration);
				(start, start + duration)
			}
			DragMode::ResizeStart => {
				let start = (drag.start_min + delta).clamp(0, drag.end_min - MIN_DURATION);
				(start, drag.end_min)
			}
			DragMode::ResizeEnd => {
				let end = (drag.end_min + delta).clamp(drag.start_min + MIN_DURATION, DAY_MINUTES);
				(drag.start_min, end)
			}
		};
		DraftDrag {
			preview_start: start,
			preview_end: end,
			..*drag
		}
	}

	/// Stores the draft block's unscrolled rectangle so the floating
	/// confirmation popup anchors cleanly to it.
	fn set_create_anchor(&self, bounds: Rectangle, start: i32, end: i32) {
		CREATE_ANCHOR.with(|anchor| {
			anchor.set(Rectangle {
				x: bounds.x + self.gutter,
				y: bounds.y + start as f32 * self.hour_height / 60.0,
				width: (bounds.width - self.gutter).max(1.0),
				height: (end - start) as f32 * self.hour_height / 60.0,
			})
		});
	}

	/// Draws the new-event preview: an opaque neutral block labelled with the
	/// span being drawn, outlined in gray so it sits cleanly above other blocks.
	pub(super) fn draw_create(
		&self,
		frame: &mut Frame,
		theme: &Theme,
		start: i32,
		end: i32,
		adjustable: bool,
	) {
		let bounds = self.draft_rect(start, end, frame.width());
		let shape = Path::rounded_rectangle(
			Point::new(bounds.x, bounds.y),
			Size::new(bounds.width, bounds.height),
			EVENT_RADIUS.into(),
		);

		let palette = theme.extended_palette();
		let fill = if palette.is_dark {
			let alpha = if adjustable { 0.18 } else { 0.14 };
			timeparagon_core::theme::over(
				palette.background.base.color,
				Color::WHITE.scale_alpha(alpha),
			)
		} else {
			Color::from_rgb8(0xEE, 0xEE, 0xF0)
		};
		let outline = crate::ui::controls::PENDING_BORDER;
		let width = if adjustable { 2.0 } else { 1.0 };
		frame.fill(&shape, fill);
		frame.stroke(
			&shape,
			Stroke {
				style: Style::Solid(outline),
				width,
				..Stroke::default()
			},
		);

		let ink = palette.background.base.text;
		let title_size = if self.compact { 11.0 } else { 12.0 };
		let text_width = (bounds.width - BLOCK_PADDING - BLOCK_PADDING_RIGHT).max(8.0);
		let label = self.range_label(start, end);
		fill_glyphs(
			frame,
			Text {
				content: fit_line(&label, title_size, text_width),
				position: Point::new(bounds.x + BLOCK_PADDING, bounds.y + 3.0),
				color: ink,
				size: Pixels(title_size),
				font: Font::DEFAULT,
				align_x: iced::alignment::Horizontal::Left.into(),
				align_y: iced::alignment::Vertical::Top,
				line_height: text::LineHeight::default(),
				shaping: text::Shaping::Basic,
				max_width: text_width,
			},
		);
	}

	/// The real time a previewed minute-of-day lands on.
	pub(super) fn time_at(&self, minutes: i32) -> DateTime<Local> {
		let offset = self.day_start_hour as i32 * 60;
		let naive = self.day.and_hms_opt(0, 0, 0).unwrap_or_default()
			+ chrono::Duration::minutes(i64::from(offset + minutes));

		calendar::local_time(naive)
	}

	/// The wall-clock time a previewed minute-of-day lands on.
	fn naive_time(&self, minutes: i32) -> chrono::NaiveTime {
		let total = (self.day_start_hour as i32 * 60 + minutes).rem_euclid(DAY_MINUTES);
		chrono::NaiveTime::from_hms_opt((total / 60) as u32, (total % 60) as u32, 0).unwrap()
	}

	/// A previewed range such as "8 – 10p", sharing the period when both ends do.
	pub(super) fn range_label(&self, start: i32, end: i32) -> String {
		calendar::time_format::range(
			self.naive_time(start),
			self.naive_time(end),
			self.time_format,
		)
	}

	pub(super) fn track_hover(
		&self,
		state: &mut DrawState,
		bounds: Rectangle,
		cursor: mouse::Cursor,
	) -> Option<canvas::Action<Message>> {
		let hit = self.hover_at(cursor.position_in(bounds), bounds.width);
		if state.hovered.get() == hit {
			return None;
		}
		state.hovered.set(hit);
		Some(canvas::Action::request_redraw())
	}

	fn hover_at(&self, local: Option<Point>, width: f32) -> Option<HoverTarget> {
		let point = local?;
		if self.alarm_at(point, width).is_some() {
			return None;
		}
		if let Some(index) = self
			.travel
			.iter()
			.rposition(|trip| self.travel_rect(trip, width).contains(point))
		{
			return Some(HoverTarget::Travel(index));
		}
		let index = self.hit(Some(point), width)?;
		let block = &self.blocks[index];
		if block.pending {
			return None;
		}
		let bounds = self.block_rect(block, width);
		let (label, actions) = if block.time_block {
			let (label, focus, plan) = block_actions(bounds);
			(label, [Some(focus), Some(plan)])
		} else if block.habit.is_some() {
			let (label, record) = habit_actions(bounds);
			(label, [Some(record), None])
		} else if block.sleep_timer.is_some() {
			let (label, timer) = sleep_actions(bounds);
			(label, [Some(timer), None])
		} else {
			(bounds, [None, None])
		};
		for action in actions.into_iter().flatten() {
			if action.contains(point) {
				return Some(HoverTarget::Event(index, HoverPart::Action(action)));
			}
		}
		if block.completion().is_some() {
			let checkbox = completion_bounds(label).1;
			if checkbox.contains(point) {
				return Some(HoverTarget::Event(index, HoverPart::Checkbox(checkbox)));
			}
		}
		Some(HoverTarget::Event(index, HoverPart::Body))
	}

	pub(super) fn hit(&self, local: Option<Point>, width: f32) -> Option<usize> {
		let point = local?;
		self.blocks
			.iter()
			.enumerate()
			.rev()
			.find_map(|(index, block)| {
				self.block_rect(block, width)
					.contains(point)
					.then_some(index)
			})
	}

	pub(super) fn block_rect(&self, block: &Block, width: f32) -> Rectangle {
		self.rect_for(block, width, block.start_min, block.end_min)
	}

	/// The rectangle a block occupies for a given pair of times, so the drag
	/// preview can be drawn at times the block does not hold yet.
	pub(super) fn rect_for(
		&self,
		block: &Block,
		width: f32,
		start_min: i32,
		end_min: i32,
	) -> Rectangle {
		let start_min = start_min.clamp(0, DAY_MINUTES);
		let end_min = end_min.clamp(0, DAY_MINUTES);
		let minute_height = self.hour_height / 60.0;
		let grid_width = (width - self.gutter).max(40.0);
		let columns = block.columns.max(1) as f32;
		let column = block.column as f32;
		let span = block.column_span.max(1) as f32;
		let block_width = span * (grid_width / columns) - EVENT_GAP;
		Rectangle {
			x: self.gutter + column * (grid_width / columns) + EVENT_GAP / 2.0,
			y: start_min as f32 * minute_height,
			width: block_width.max(8.0),
			height: ((end_min - start_min) as f32 * minute_height).max(16.0),
		}
	}
}

/// The text size inside an alarm's pill.
pub(super) const ALARM_PILL_TEXT: f32 = 10.0;
pub(super) const ALARM_PILL_HEIGHT: f32 = 16.0;
/// The gap between an alarm's pill and the right edge of the grid, which keeps
/// it clear of the scrollbar.
pub(super) const ALARM_PILL_MARGIN: f32 = 10.0;

/// A rounded label with white text on a solid color.
pub(super) fn draw_pill(frame: &mut Frame, bounds: Rectangle, label: &str, color: Color) {
	frame.fill(
		&Path::rounded_rectangle(bounds.position(), bounds.size(), 4.0.into()),
		color,
	);
	fill_glyphs(
		frame,
		Text {
			content: label.to_owned(),
			position: Point::new(bounds.center_x(), bounds.center_y()),
			color: Color::WHITE,
			size: Pixels(ALARM_PILL_TEXT),
			align_x: iced::alignment::Horizontal::Center.into(),
			align_y: iced::alignment::Vertical::Center,
			..Text::default()
		},
	);
}

/// A time block is split into the label on the left, with Plan stacked over
/// Focus on the right, inset from the edges and each other. Anything outside
/// the two buttons opens the details card through the usual click/drag
/// handling. Returns (label, focus, plan).
pub(super) fn block_actions(bounds: Rectangle) -> (Rectangle, Rectangle, Rectangle) {
	let label = Rectangle {
		width: bounds.width * TIME_BLOCK_LABEL_SHARE,
		..bounds
	};
	let plan = Rectangle {
		x: bounds.x + label.width,
		width: bounds.width - label.width,
		height: bounds.height / 2.0,
		..bounds
	};
	let focus = Rectangle {
		y: bounds.y + plan.height,
		..plan
	};
	(label, inset_action(focus), inset_action(plan))
}

/// A habit event is split into the label on the left and an inset Record
/// button on the right. Returns (label, record).
pub(super) fn habit_actions(bounds: Rectangle) -> (Rectangle, Rectangle) {
	let width = (bounds.width * (1.0 - TIME_BLOCK_LABEL_SHARE)).min(HABIT_RECORD_WIDTH);
	let label = Rectangle {
		width: bounds.width - width,
		..bounds
	};
	let record = Rectangle {
		x: bounds.x + label.width,
		width,
		..bounds
	};
	(label, inset_action(record))
}

/// A night is split like a habit event, with a slightly wider button for the
/// longer label. Returns (label, timer).
pub(super) fn sleep_actions(bounds: Rectangle) -> (Rectangle, Rectangle) {
	let width = (bounds.width * (1.0 - TIME_BLOCK_LABEL_SHARE)).min(SLEEP_TIMER_WIDTH);
	let label = Rectangle {
		width: bounds.width - width,
		..bounds
	};
	let timer = Rectangle {
		x: bounds.x + label.width,
		width,
		..bounds
	};
	(label, inset_action(timer))
}

/// Leave a small margin around every event action, reducing it in tight spaces.
fn inset_action(bounds: Rectangle) -> Rectangle {
	let margin = BLOCK_ACTION_INSET
		.min(bounds.width / 4.0)
		.min(bounds.height / 4.0);
	bounds.shrink(margin)
}

/// One of the buttons drawn on a block.
fn draw_action(frame: &mut Frame, rect: Rectangle, name: &str, ink: Color) {
	let shape = Path::rounded_rectangle(rect.position(), rect.size(), BLOCK_ACTION_RADIUS.into());
	frame.fill(&shape, BLOCK_ACTION);
	frame.stroke(
		&shape,
		Stroke {
			style: Style::Solid(event_border(false).color),
			width: 1.0,
			..Stroke::default()
		},
	);
	// Keep the label inside its box even in overlapping columns.
	let size = (10.0 * ((rect.width - 2.0).max(0.0) / text_width_of(name, 10.0)).min(1.0))
		.min(rect.height.max(0.0));
	if size > 0.0 {
		fill_glyphs(
			frame,
			Text {
				content: name.into(),
				position: Point::new(rect.center_x(), rect.center_y()),
				color: ink,
				size: Pixels(size),
				align_x: iced::alignment::Horizontal::Center.into(),
				align_y: iced::alignment::Vertical::Center,
				..Text::default()
			},
		);
	}
}

/// Blends a color toward white, for the lighter shade an unconfirmed time
/// change is drawn in.
pub(super) fn lighten(color: Color) -> Color {
	const AMOUNT: f32 = 0.3;
	Color {
		r: color.r + (1.0 - color.r) * AMOUNT,
		g: color.g + (1.0 - color.g) * AMOUNT,
		b: color.b + (1.0 - color.b) * AMOUNT,
		a: color.a,
	}
}

/// Reserve a compact lane next to the title for the completion checkbox.
pub(super) fn completion_bounds(bounds: Rectangle) -> (Rectangle, Rectangle) {
	let width = 24.0_f32.min(bounds.width * 0.4);
	let label = Rectangle {
		width: bounds.width - width,
		..bounds
	};
	let checkbox = Rectangle {
		x: bounds.x + label.width,
		width,
		..bounds
	};
	(label, checkbox)
}

fn draw_completion_checkbox(
	frame: &mut Frame,
	bounds: Rectangle,
	completed: bool,
	ink: Color,
	hovered: bool,
) {
	let size = 14.0_f32
		.min((bounds.width - 4.0).max(0.0))
		.min((bounds.height - 4.0).max(0.0));
	if size < 3.0 {
		return;
	}
	let x = bounds.center_x() - size / 2.0;
	let y = bounds.center_y() - size / 2.0;
	let shape = Path::rounded_rectangle(Point::new(x, y), Size::new(size, size), 2.0.into());
	if hovered {
		frame.fill(&shape, ink.scale_alpha(0.09));
	}
	frame.stroke(
		&shape,
		Stroke {
			style: Style::Solid(ink),
			width: if hovered { 1.8 } else { 1.2 },
			..Stroke::default()
		},
	);
	if completed || hovered {
		let tick = Path::new(|path| {
			path.move_to(Point::new(x + size * 0.2, y + size * 0.5));
			path.line_to(Point::new(x + size * 0.43, y + size * 0.75));
			path.line_to(Point::new(x + size * 0.82, y + size * 0.25));
		});
		frame.stroke(
			&tick,
			Stroke {
				style: Style::Solid(ink),
				width: 1.8,
				..Stroke::default()
			},
		);
	}
}

/// Like `iced::widget::canvas`, except each geometry after the first is drawn
/// in its own renderer layer.
///
/// Under `iced_wgpu`, every `Geometry` in one layer batches all triangle meshes
/// before all text, which makes text from underlying grid blocks paint over an
/// opaque overlay block (such as the temporary draft block or a dragged event).
/// Putting overlay geometries into separate layers guarantees that underlying
/// blocks and their text finish rendering before the overlay paints on top.
pub(super) struct LayeredCanvas<P> {
	width: Length,
	height: Length,
	program: P,
	last_mouse_interaction: Option<mouse::Interaction>,
}

pub(super) fn layered_canvas<P: canvas::Program<Message>>(program: P) -> LayeredCanvas<P> {
	LayeredCanvas {
		width: Length::Fixed(100.0),
		height: Length::Fixed(100.0),
		program,
		last_mouse_interaction: None,
	}
}

impl<P> LayeredCanvas<P> {
	pub(super) fn width(mut self, width: impl Into<Length>) -> Self {
		self.width = width.into();
		self
	}

	pub(super) fn height(mut self, height: impl Into<Length>) -> Self {
		self.height = height.into();
		self
	}
}

impl<P: canvas::Program<Message>> iced::advanced::Widget<Message, Theme, iced::Renderer>
	for LayeredCanvas<P>
{
	fn tag(&self) -> iced::advanced::widget::tree::Tag {
		struct Tag<T>(T);
		iced::advanced::widget::tree::Tag::of::<Tag<P::State>>()
	}

	fn state(&self) -> iced::advanced::widget::tree::State {
		iced::advanced::widget::tree::State::new(P::State::default())
	}

	fn size(&self) -> Size<Length> {
		Size {
			width: self.width,
			height: self.height,
		}
	}

	fn layout(
		&mut self,
		_tree: &mut iced::advanced::widget::Tree,
		_renderer: &iced::Renderer,
		limits: &iced::advanced::layout::Limits,
	) -> iced::advanced::layout::Node {
		iced::advanced::layout::atomic(limits, self.width, self.height)
	}

	fn update(
		&mut self,
		tree: &mut iced::advanced::widget::Tree,
		event: &iced::Event,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		renderer: &iced::Renderer,
		_clipboard: &mut dyn iced::advanced::Clipboard,
		shell: &mut iced::advanced::Shell<'_, Message>,
		viewport: &Rectangle,
	) {
		let bounds = layout.bounds();
		let state = tree.state.downcast_mut::<P::State>();
		let is_redraw_request = matches!(
			event,
			iced::Event::Window(iced::window::Event::RedrawRequested(_))
		);

		if let Some(action) = self.program.update(state, event, bounds, cursor) {
			let (message, redraw_request, event_status) = action.into_inner();
			shell.request_redraw_at(redraw_request);
			if let Some(message) = message {
				shell.publish(message);
			}
			if event_status == iced::event::Status::Captured {
				shell.capture_event();
			}
		}

		if shell.redraw_request() != iced::window::RedrawRequest::NextFrame {
			let mouse_interaction =
				self.mouse_interaction(tree, layout, cursor, viewport, renderer);
			if is_redraw_request {
				self.last_mouse_interaction = Some(mouse_interaction);
			} else if self
				.last_mouse_interaction
				.is_some_and(|last| last != mouse_interaction)
			{
				shell.request_redraw();
			}
		}
	}

	fn mouse_interaction(
		&self,
		tree: &iced::advanced::widget::Tree,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		_viewport: &Rectangle,
		_renderer: &iced::Renderer,
	) -> mouse::Interaction {
		let bounds = layout.bounds();
		let state = tree.state.downcast_ref::<P::State>();
		self.program.mouse_interaction(state, bounds, cursor)
	}

	fn draw(
		&self,
		tree: &iced::advanced::widget::Tree,
		renderer: &mut iced::Renderer,
		theme: &Theme,
		_style: &iced::advanced::renderer::Style,
		layout: iced::advanced::Layout<'_>,
		cursor: mouse::Cursor,
		viewport: &Rectangle,
	) {
		use iced::advanced::Renderer as _;
		use iced::advanced::graphics::geometry::Renderer as _;

		let bounds = layout.bounds();
		if bounds.width < 1.0 || bounds.height < 1.0 {
			return;
		}
		let Some(clip) = bounds.intersection(viewport) else {
			return;
		};

		let state = tree.state.downcast_ref::<P::State>();
		let layers = self.program.draw(state, renderer, theme, bounds, cursor);
		let translation = iced::Vector::new(bounds.x, bounds.y);
		let mut layers = layers.into_iter();

		if let Some(base) = layers.next() {
			renderer.with_translation(translation, |renderer| {
				renderer.draw_geometry(base);
			});
		}
		for layer in layers {
			renderer.with_layer(clip, |renderer| {
				renderer.with_translation(translation, |renderer| {
					renderer.draw_geometry(layer);
				});
			});
		}
	}
}

impl<'a, P: canvas::Program<Message> + 'a> From<LayeredCanvas<P>> for Element<'a, Message> {
	fn from(canvas: LayeredCanvas<P>) -> Element<'a, Message> {
		Element::new(canvas)
	}
}

/// A block shorter than this has no room for its label.
const MIN_LABEL_HEIGHT: f32 = 14.0;

/// What of a block is left for its title, time and icons once its buttons
/// and checkbox have their share, before the checkbox is taken out.
fn actions_bounds(block: &Block, bounds: Rectangle) -> Rectangle {
	if block.time_block {
		block_actions(bounds).0
	} else if block.habit.is_some() {
		habit_actions(bounds).0
	} else if block.sleep_timer.is_some() {
		sleep_actions(bounds).0
	} else {
		bounds
	}
}

/// What of a block its title, time and icons go in: what its buttons and
/// checkbox leave.
pub(super) fn label_bounds(block: &Block, bounds: Rectangle) -> Rectangle {
	let label = actions_bounds(block, bounds);
	if block.completion().is_some() {
		completion_bounds(label).0
	} else {
		label
	}
}

/// The area that answers a press on a block's icon: the icon and a little
/// around it.
pub(super) fn mark_target(icon: Rectangle) -> Rectangle {
	const SLACK: f32 = 2.0;
	Rectangle::new(
		Point::new(icon.x - SLACK, icon.y - SLACK),
		Size::new(icon.width + 2.0 * SLACK, icon.height + 2.0 * SLACK),
	)
}
