//! The read-only details of an event.

use super::*;
use iced::widget::column;

/// The details card as a full-height pane, drawn to the right of the view.
///
/// It is the same information the old floating card held, but it lives in a
/// column of its own rather than over the calendar, so the day grid and the
/// backlog both keep their full width.
pub fn details_pane<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	if state.travel.open.is_some() {
		return super::super::travel::leg_pane(state, metrics);
	}
	let Some(event) = state
		.calendar
		.open_event
		.as_ref()
		.and_then(|id| state.calendar.event(id))
	else {
		return iced::widget::Space::new().width(0.0).height(0.0).into();
	};

	if event.details.sleep.is_some() {
		return sleep_editor(state, event, metrics);
	}
	let mut body = column![].spacing(metrics.spacing).width(Fill);
	if let Some(banner) = invitation_banner(state, event, metrics) {
		body = body.push(banner);
	}
	if event.task_ref().is_some() {
		body = body.push(super::super::timeblocking::fields(state, event, metrics));
	} else {
		// An event is edited right here. There is no separate Edit button and
		// no popup: every field the app can write is in the pane.
		body = body.push(event_editor(state, event, metrics));
	}

	let details = &event.details;
	let unsaved = event.id == crate::habits::NEW_HABIT_ID || event.id == crate::inbox::NEW_EVENT_ID;

	// The action buttons sit outside the scrollable, so they stay reachable
	// however long the description above them runs.
	let mut footer_items: Vec<Element<'a, Message>> = Vec::new();

	// A Google Task gets a way to tick it off; events never do.
	if is_task(event) {
		footer_items.push(super::super::timeblocking::task_actions(
			state, event, metrics,
		));
	}

	if is_task(event) {
		for meeting in super::super::meetings::links(event) {
			footer_items.push(super::super::meetings::join_button(meeting, metrics));
		}
	}
	if let Some(source) = crate::integrations::source_in(&details.description) {
		footer_items.push(
			button(
				text(format!("Open in {}", source.kind.name()))
					.size(metrics.label())
					.center()
					.width(Fill),
			)
			.width(Fill)
			.on_press(Message::OpenEventLink(source.url))
			.style(crate::ui::controls::secondary)
			.into(),
		);
	}
	if event.task_ref().is_none() {
		let close = button(text("Close").size(metrics.label()).center().width(Fill))
			.width(Fill)
			.height(40.0)
			.on_press(Message::Event(EventMessage::EventClosed))
			.style(crate::ui::controls::secondary);
		let save = event_save_control(state, event, metrics);
		let mut action_row = row![].spacing(8).align_y(Alignment::Center).width(Fill);
		if !unsaved {
			action_row = action_row.push(event_scope_control(state, event, metrics, true));
		}
		action_row = action_row
			.push(container(close).width(Length::FillPortion(2)))
			.push(container(save).width(Length::FillPortion(3)));
		footer_items.push(action_row.into());
	} else {
		footer_items.push(
			button(text("Close").size(metrics.label()).center().width(Fill))
				.width(Fill)
				.on_press(Message::Event(EventMessage::EventClosed))
				.style(crate::ui::controls::secondary)
				.into(),
		);
	}

	// The footer sizes to its own contents; the scrollable takes whatever
	// vertical room remains.
	let scrolling = crate::ui::controls::scrollable(body)
		.width(Fill)
		.height(Fill);

	let pane = container(
		column![
			scrolling,
			column(footer_items).spacing(metrics.spacing).width(Fill),
		]
		.spacing(metrics.spacing)
		.width(Fill)
		.height(Fill),
	)
	.padding(metrics.padding)
	.width(Fill)
	.height(Fill)
	.style(crate::ui::controls::surface);

	pane.into()
}

/// The "are you sure" prompt that covers the details card while a delete is
/// being confirmed. Clicking outside the card cancels the deletion.
pub(crate) fn delete_confirmation<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(id) = state.calendar.pending_delete.as_deref() else {
		return iced::widget::Space::new().width(0.0).height(0.0).into();
	};
	let Some(event) = state.calendar.event(id) else {
		return iced::widget::Space::new().width(0.0).height(0.0).into();
	};

	let is_task = event.task_ref().is_some();

	// Clicking outside the card puts the prompt away without deleting.
	let dismiss = mouse_area(
		container(iced::widget::Space::new())
			.width(Fill)
			.height(Fill),
	)
	.on_press(Message::Event(EventMessage::EventDeleteCancelled));

	let title = if is_task {
		text("Are you sure you want to delete this task?").size(metrics.label() + 1.0)
	} else {
		let with_tasks = state.calendar.pending_delete_with_tasks;
		text(match (state.calendar.pending_delete_scope, with_tasks) {
			(calendar::SaveScope::Current, false) => "Delete this event?",
			(calendar::SaveScope::Current, true) => "Delete this event and its planned tasks?",
			(calendar::SaveScope::CurrentAndFuture, false) => "Delete this and future events?",
			(calendar::SaveScope::CurrentAndFuture, true) => {
				"Delete this and future events, including planned tasks?"
			}
			(calendar::SaveScope::All, false) => "Delete all events in this series?",
			(calendar::SaveScope::All, true) => {
				"Delete all events in this series, including planned tasks?"
			}
		})
		.size(metrics.label() + 1.0)
	};
	let event_title = text(event.title.clone())
		.size(metrics.label())
		.style(text::secondary);

	let confirm = if is_task {
		Message::Task(TaskMessage::TaskDeleteConfirmed(id.to_owned()))
	} else {
		Message::Event(EventMessage::EventDeleteConfirmed(id.to_owned()))
	};

	let mut delete = button(text("Delete").size(metrics.label()).center().width(Fill))
		.width(Fill)
		.style(crate::ui::controls::secondary);
	if state.task_operations.busy.is_empty() {
		delete = delete.on_press(confirm);
	}
	let buttons = row![
		button(text("Cancel").size(metrics.label()).center().width(Fill))
			.width(Fill)
			.on_press(Message::Event(EventMessage::EventDeleteCancelled))
			.style(crate::ui::controls::secondary),
		delete,
	]
	.spacing(metrics.spacing)
	.width(Fill);

	// The choice only exists when there are guests to tell, and it's theirs to hear.
	let notify: Element<'a, Message> = if !is_task && has_guests_to_tell(event) {
		crate::ui::controls::checkbox(state.calendar.pending_delete_notify)
			.label("Email guests about the cancellation")
			.on_toggle(|v0| Message::Event(EventMessage::EventDeleteNotify(v0)))
			.text_size(metrics.label())
			.into()
	} else {
		iced::widget::Space::new().width(0.0).height(0.0).into()
	};

	let card = container(iced::widget::opaque(
		container(
			column![
				title,
				event_title,
				text(if is_task {
					"This removes the task from Google Tasks and its planned time."
				} else {
					match state.calendar.pending_delete_scope {
						calendar::SaveScope::Current => {
							"This removes the event from Google Calendar."
						}
						calendar::SaveScope::CurrentAndFuture => {
							"This removes this event and future events in its series from Google Calendar."
						}
						calendar::SaveScope::All => {
							"This removes every event in this series from Google Calendar."
						}
					}
				})
				.size(metrics.label()),
			]
			.push(
				(!is_task && state.calendar.pending_delete_with_tasks).then(|| {
					text("The tasks and habits planned in them are deleted too.")
						.size(metrics.label())
				}),
			)
			.push(notify)
			.push(buttons)
			.spacing(metrics.spacing),
		)
		.padding(metrics.padding)
		.width(Length::Fixed(260.0))
		.style(crate::ui::controls::surface),
	))
	.width(Fill)
	.height(Fill)
	.center_x(Fill)
	.center_y(Fill);

	stack![dismiss, card].into()
}

fn has_guests_to_tell(event: &Event) -> bool {
	let attendance = &event.details.attendance;
	attendance.can_manage() && !attendance.guests.is_empty()
}

/// Selects recurrence scope, then asks whether to notify a meeting's guests.
/// Cancel, or a click outside the card, restores the previewed time.
pub(crate) fn move_confirmation<'a>(state: &'a State, metrics: &Metrics) -> Element<'a, Message> {
	let Some(event) = state
		.calendar
		.pending_move
		.as_ref()
		.and_then(|pending| state.calendar.event(&pending.id))
	else {
		return iced::widget::Space::new().width(0.0).height(0.0).into();
	};
	let dismiss = mouse_area(
		container(iced::widget::Space::new())
			.width(Fill)
			.height(Fill),
	)
	.on_press(Message::Event(EventMessage::EventMoveCancelled));
	let choice = |label: String, message: EventMessage| {
		button(text(label).size(metrics.label()).center().width(Fill))
			.width(Fill)
			.on_press(Message::Event(message))
	};
	let pending = state.calendar.pending_move.as_ref();
	let pair_needed = pending.is_some_and(|p| p.asks_pair());
	let scope_needed = !pair_needed && pending.is_some_and(|p| p.scope.is_none());
	let mut body = column![
		text(if pair_needed {
			if event.all_day {
				"Move its timed event too?"
			} else {
				"Move its all-day event too?"
			}
		} else if scope_needed {
			"Apply this change to…"
		} else {
			"Email guests about the new time?"
		})
		.size(metrics.label() + 1.0),
		text(event.title.clone())
			.size(metrics.label())
			.style(text::secondary),
	]
	.spacing(metrics.spacing);
	if pair_needed {
		body = body.push(
			text("This event is All-day combined. Its other half can move to the new day with it.")
				.size(metrics.label() - 1.0)
				.style(text::secondary),
		);
		body = body.push(
			choice("Move both".into(), EventMessage::EventMovePaired(true))
				.style(crate::ui::controls::primary),
		);
		body = body.push(
			choice("Only this one".into(), EventMessage::EventMovePaired(false))
				.style(crate::ui::controls::secondary),
		);
		body = body.push(
			choice("Cancel".into(), EventMessage::EventMoveCancelled)
				.style(crate::ui::controls::secondary),
		);
	} else if scope_needed {
		let choices = if let Some(record) = event.details.sleep.as_ref() {
			let day = calendar::sleep::weekday_label(record.wake_date);
			vec![
				(format!("This {day}"), calendar::SaveScope::Current),
				(
					format!("This and future {day}s"),
					calendar::SaveScope::CurrentAndFuture,
				),
				("All days of the week".into(), calendar::SaveScope::All),
			]
		} else {
			vec![
				("This event".into(), calendar::SaveScope::Current),
				(
					"This and following events".into(),
					calendar::SaveScope::CurrentAndFuture,
				),
				("All events".into(), calendar::SaveScope::All),
			]
		};
		if event.details.sleep.is_some() {
			body = body.push(
				text("Weekly changes apply from this night onward.")
					.size(metrics.label() - 1.0)
					.style(text::secondary),
			);
		}
		for (label, scope) in choices {
			body = body.push(
				choice(label, EventMessage::EventMoveScoped(scope))
					.style(crate::ui::controls::secondary),
			);
		}
		body = body.push(
			choice("Cancel".into(), EventMessage::EventMoveCancelled)
				.style(crate::ui::controls::secondary),
		);
	} else {
		body = body.push(
			row![
				choice("Cancel".into(), EventMessage::EventMoveCancelled)
					.style(crate::ui::controls::secondary),
				choice("Don't send".into(), EventMessage::EventMoveConfirmed(false))
					.style(crate::ui::controls::secondary),
				choice("Send".into(), EventMessage::EventMoveConfirmed(true))
					.style(crate::ui::controls::primary),
			]
			.spacing(6)
			.width(Fill),
		);
	}
	let card = container(iced::widget::opaque(
		container(body)
			.padding(metrics.padding)
			.width(Length::Fixed(300.0))
			.style(crate::ui::controls::surface),
	))
	.width(Fill)
	.height(Fill)
	.center_x(Fill)
	.center_y(Fill);

	stack![dismiss, card].into()
}

pub(super) fn is_task(event: &Event) -> bool {
	event.is_task()
}

pub(super) fn detail_line<'a>(
	label: &'a str,
	value: String,
	metrics: &Metrics,
) -> Element<'a, Message> {
	column![
		crate::ui::controls::field_label(label, metrics.label() - 1.0),
		super::super::links::text(value, metrics.label()),
	]
	.spacing(2.0)
	.width(Fill)
	.into()
}

pub(crate) fn schedule_line(event: &Event, time_format: TimeFormat) -> String {
	let date = event.start.format("%A, %B %d, %Y");
	if event.all_day {
		format!("{date} · All-day")
	} else if event.start.date_naive() != event.end.date_naive() {
		format!(
			"{date} · {} – {}",
			calendar::time_format::event(event, time_format),
			event.end.format("%A, %B %d")
		)
	} else {
		format!(
			"{date} · {}",
			calendar::time_format::event(event, time_format)
		)
	}
}
