//! The Meeting section of the event form: the organizer (with ownership
//! transfer when allowed), the video call, the guests and their permissions in
//! two columns, and the user's answer when they are one of those guests.

use super::*;
use crate::calendar::meeting::{Action, Conference, Form, Response};
use iced::widget::column;

pub(super) fn meeting_section<'a>(
	state: &'a State,
	form: &'a Form,
	event: Option<&'a Event>,
	metrics: &Metrics,
	message: fn(Action) -> Message,
) -> Element<'a, Message> {
	let size = metrics.label();
	let caption = |name: &'static str| crate::ui::controls::field_label(name, size);
	let hint = |words: &'static str| text(words).size(size - 1.0).style(text::secondary);
	let mut section = column![].spacing(metrics.spacing).width(Fill);

	// 1. Organizer at the top, in the same regular label font size, with the
	// ability to change organizer when allowed.
	section = section.push(organizer_block(state, form, event, metrics, message));

	if let Some(event) = event {
		for link in super::super::meetings::links(event) {
			section = section.push(super::super::meetings::join_button(link, metrics));
		}
		// While it waits for an answer, the answer is asked for at the top of
		// the pane, by [`invitation_banner`], rather than down here.
		if event.details.attendance.can_reply() && !state.calendar.shows_invitation(event) {
			section = section.push(reply_row(state, form, event, metrics, message));
		}
	}

	// 2. Video call underneath Organizer.
	if form.can_manage {
		let mut choices = vec![Conference::None, Conference::Meet, Conference::Zoom];
		if form.conference == Conference::Other {
			choices.push(Conference::Other);
		}
		let mut video = column![
			caption("Video call"),
			crate::ui::controls::pick_list(choices, Some(form.conference), move |choice| {
				message(Action::Conference(choice))
			})
			.text_size(size)
			.width(Fill),
		]
		.spacing(6)
		.width(Fill);
		if form.zoom_wanted() {
			video = video.push(hint(
				"Saving opens this event on Google Calendar, to choose Add Zoom Meeting. \
                 Guests are emailed when you save it there.",
			));
		}
		if let Some(event) = event.filter(|event| form.zoom_unfinished(&event.details)) {
			video = video.push(
				crate::ui::controls::quiet_button(
					text("Add Zoom on Google Calendar")
						.size(size)
						.center()
						.width(Fill),
				)
				.width(Fill)
				.on_press_maybe(
					calendar::meeting::zoom_setup_url(
						&event.details.link,
						state
							.calendar
							.calendars
							.iter()
							.find(|calendar| calendar.primary && !calendar.is_task_list())
							.map(|calendar| calendar.id.as_str()),
					)
					.map(Message::OpenEventLink),
				),
			);
		}
		section = section.push(video);
	}

	// 3. Guests (left half) and Guest permissions (right half).
	let guests = guest_list(state, form, event, metrics, message);
	if form.can_manage {
		let permissions = guest_permissions(form, metrics, message);
		section = section.push(
			row![
				container(guests).width(Length::FillPortion(1)),
				container(permissions).width(Length::FillPortion(1)),
			]
			.spacing(12)
			.align_y(Alignment::Start)
			.width(Fill),
		);
		if !form.guests.is_empty() || form.new_organizer.is_some() {
			section = section.push(
				crate::ui::controls::checkbox(form.notify)
					.label("Email invitations and updates to guests")
					.on_toggle(move |v| message(Action::Notify(v)))
					.text_size(size),
			);
		}
	} else {
		section = section.push(guests);
	}

	section.into()
}

fn organizer_block<'a>(
	state: &'a State,
	form: &'a Form,
	event: Option<&'a Event>,
	metrics: &Metrics,
	message: fn(Action) -> Message,
) -> Element<'a, Message> {
	let size = metrics.label();
	let displayed = form.displayed_organizer();
	let name = if !displayed.is_empty() {
		displayed
	} else if let Some(primary) = state
		.calendar
		.calendars
		.iter()
		.find(|c| c.primary && !c.is_task_list())
		.filter(|_| event.is_none() || event.is_some_and(|e| e.details.attendance.organizer))
	{
		primary.id.clone()
	} else {
		"Unknown".to_owned()
	};

	let mut header_row = row![text(name).size(size).width(Fill),]
		.spacing(6)
		.align_y(Alignment::Center)
		.width(Fill);

	if form.can_change_organizer {
		if form.new_organizer.is_some() {
			header_row = header_row.push(
				button(text("Reset").size(size - 1.0))
					.on_press(message(Action::OrganizerReset))
					.style(crate::ui::controls::ghost),
			);
		}
		header_row = header_row.push(
			button(
				text(if form.changing_organizer {
					"Cancel"
				} else {
					"Change"
				})
				.size(size - 1.0),
			)
			.on_press(message(Action::OrganizerToggle))
			.style(crate::ui::controls::secondary),
		);
	}

	let mut block = column![
		crate::ui::controls::field_label("Organizer", size),
		header_row,
	]
	.spacing(6)
	.width(Fill);

	if form.new_organizer.is_some() {
		block = block.push(
			text("Ownership transfers when you save.")
				.size(size - 1.0)
				.style(text::secondary),
		);
	}

	if form.can_change_organizer && form.changing_organizer {
		let mut taken = Vec::new();
		if !form.organizer_email.is_empty() {
			taken.push(form.organizer_email.clone());
		}
		let found =
			state
				.people
				.search_people(&state.calendar.events, &form.organizer_query, &taken);
		let typed = form.organizer_query.trim();
		let submit = if calendar::meeting::is_email(typed) {
			Action::OrganizerSubmitTyped
		} else if let Some(first) = found.first() {
			Action::OrganizerSelect {
				email: first.email.clone(),
				name: first.name.clone(),
			}
		} else {
			Action::OrganizerSubmitTyped
		};
		block = block.push(
			crate::ui::controls::text_input(
				"Search contacts or enter email…",
				&form.organizer_query,
			)
			.on_input(move |q| message(Action::OrganizerQuery(q)))
			.on_submit(message(submit))
			.size(size)
			.width(Fill),
		);
		if let Some(problem) = &form.organizer_problem {
			block = block.push(text(problem).size(size - 1.0).style(text::danger));
		}
		if calendar::meeting::is_email(typed)
			&& !found.iter().any(|p| p.email.eq_ignore_ascii_case(typed))
		{
			block = block.push(
				button(
					text(format!("Set organizer: {typed}"))
						.size(size)
						.width(Fill),
				)
				.width(Fill)
				.on_press(message(Action::OrganizerSubmitTyped))
				.style(crate::ui::controls::secondary),
			);
		}
		if !found.is_empty() {
			let mut choices = column![].spacing(4);
			for person in found {
				let label = if person.name.is_empty() {
					person.email.clone()
				} else {
					format!("{} · {}", person.name, person.email)
				};
				choices = choices.push(
					button(text(label).size(size).width(Fill))
						.width(Fill)
						.on_press(message(Action::OrganizerSelect {
							email: person.email,
							name: person.name,
						}))
						.style(crate::ui::controls::ghost),
				);
			}
			block = block.push(
				container(crate::ui::controls::scrollable(choices).height(Length::Shrink))
					.max_height(160),
			);
		}
	}

	block.into()
}

fn guest_permissions<'a>(
	form: &'a Form,
	metrics: &Metrics,
	message: fn(Action) -> Message,
) -> Element<'a, Message> {
	let size = metrics.label();
	let permission = |label: &'static str, value: bool, change: Option<fn(bool) -> Action>| {
		crate::ui::controls::toggler(value)
			.label(label)
			.text_size(size)
			.on_toggle_maybe(change.map(|change| move |v| message(change(v))))
	};
	// Whoever may modify the event can do the other two regardless.
	let locked = form.permissions.modify;
	column![
		crate::ui::controls::field_label("Guest permissions", size),
		permission(
			"Modify event",
			form.permissions.modify,
			Some(Action::Modify)
		),
		permission(
			"Invite others",
			form.permissions.invite_others,
			(!locked).then_some(Action::InviteOthers as fn(bool) -> Action),
		),
		permission(
			"See guest-list",
			form.permissions.see_guests,
			(!locked).then_some(Action::SeeGuests as fn(bool) -> Action),
		),
	]
	.spacing(8)
	.width(Fill)
	.into()
}

/// The line under a guest's name.
fn guest_details(guest: &calendar::meeting::Guest) -> String {
	let mut parts = Vec::new();
	if !guest.name.is_empty() {
		parts.push(guest.email.as_str());
	}
	if guest.optional {
		parts.push("optional");
	}
	parts.push(guest.response.label());
	parts.join(" · ")
}

/// Yes, No and Maybe, with the current answer picked out. While an answer is
/// on its way to Google, it is the one picked out, in italics, and none can be
/// pressed until Google takes it.
pub(crate) fn reply_buttons<'a>(
	state: &State,
	event: &'a Event,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let size = metrics.label();
	let sending = state
		.calendar
		.reply_pending(event)
		.map(|reply| reply.response);
	let current = sending.or_else(|| event.details.attendance.own_response());
	let answer = |label: &'static str, response: Response| {
		button(
			text(label)
				.size(size)
				.font(crate::ui::controls::pending_font(
					iced::Font::DEFAULT,
					sending.is_some(),
				))
				.center()
				.width(Fill),
		)
		.width(Fill)
		.on_press_maybe(
			sending
				.is_none()
				.then(|| Message::Event(EventMessage::EventReply(event.id.clone(), response))),
		)
		.style(if current == Some(response) {
			crate::ui::controls::primary
		} else {
			crate::ui::controls::secondary
		})
	};
	row![
		answer("Yes", Response::Accepted),
		answer("No", Response::Declined),
		answer("Maybe", Response::Tentative),
	]
	.spacing(6)
	.width(Fill)
	.into()
}

/// The top of an invitation's pane while it waits for an answer: who it is
/// from and the answers Google takes, with the choice of answering the whole
/// series when it repeats. Once answered it gives way to the Going? row in the
/// Meeting section, where the answer can still be changed.
pub(crate) fn invitation_banner<'a>(
	state: &'a State,
	event: &'a Event,
	metrics: &Metrics,
) -> Option<Element<'a, Message>> {
	if !state.calendar.shows_invitation(event) {
		return None;
	}
	let sending = state.calendar.reply_pending(event).is_some();
	let size = metrics.label();
	let mut banner = column![crate::ui::controls::field_label("Invitation", size),]
		.spacing(6)
		.width(Fill);
	if !event.details.organizer.is_empty() {
		banner = banner.push(
			text(format!("From {}", event.details.organizer))
				.size(size)
				.style(text::secondary),
		);
	}
	banner = banner
		.push(text("Going?").size(size))
		.push(reply_buttons(state, event, metrics));
	if sending {
		banner = banner.push(
			text("Sending your answer to Google…")
				.size(size - 1.0)
				.font(crate::ui::controls::pending_font(iced::Font::DEFAULT, true))
				.style(text::secondary),
		);
	}
	if event.details.recurring_event_id.is_some()
		&& let Some(draft) = state
			.calendar
			.edit_draft
			.as_ref()
			.filter(|draft| draft.id == event.id)
	{
		banner = banner.push(
			crate::ui::controls::checkbox(draft.meeting.reply_to_series)
				.label("Answer for all events in the series")
				.on_toggle_maybe((!sending).then_some(|v| {
					Message::EventEdit(EventEditMessage::EventEditMeeting(Action::ReplyToSeries(v)))
				}))
				.text_size(size),
		);
	}
	Some(
		container(banner)
			.padding(metrics.padding)
			.width(Fill)
			.style(|theme: &Theme| {
				let primary = theme.extended_palette().primary;
				let mut style = crate::ui::controls::card_surface(theme);
				style.border.color = primary.strong.color;
				style.border.width = 1.5;
				style.background = Some(primary.weak.color.scale_alpha(0.18).into());
				style
			})
			.into(),
	)
}

fn reply_row<'a>(
	state: &State,
	form: &'a Form,
	event: &'a Event,
	metrics: &Metrics,
	message: fn(Action) -> Message,
) -> Element<'a, Message> {
	let size = metrics.label();
	let mut reply = column![
		crate::ui::controls::field_label("Going?", size),
		reply_buttons(state, event, metrics),
	]
	.spacing(6)
	.width(Fill);
	if event.details.recurring_event_id.is_some() {
		reply = reply.push(
			crate::ui::controls::checkbox(form.reply_to_series)
				.label("Answer for all events in the series")
				.on_toggle(move |v| message(Action::ReplyToSeries(v)))
				.text_size(size),
		);
	}
	reply.into()
}

fn guest_list<'a>(
	state: &'a State,
	form: &'a Form,
	event: Option<&'a Event>,
	metrics: &Metrics,
	message: fn(Action) -> Message,
) -> Element<'a, Message> {
	let size = metrics.label();
	let own = event.and_then(|event| event.details.attendance.own_email.as_deref());
	let mut list = column![crate::ui::controls::field_label("Guests", size)]
		.spacing(6)
		.width(Fill);
	if form.guests.is_empty() {
		if let Some(event) = event.filter(|e| !e.details.attendees.is_empty()) {
			list = list.push(super::super::links::text(
				event.details.attendees.join("\n"),
				size,
			));
		} else if !form.can_invite {
			list = list.push(text("No guests").size(size).style(text::secondary));
		}
	}
	for guest in &form.guests {
		let mine = own.is_some_and(|own| own.eq_ignore_ascii_case(&guest.email));
		let mut line = row![
			column![
				text(guest.label().to_owned()).size(size),
				text(guest_details(guest))
					.size(size - 1.0)
					.style(text::secondary),
			]
			.width(Fill),
		]
		.spacing(6)
		.align_y(Alignment::Center);
		if form.can_manage && !mine {
			let email = guest.email.clone();
			line = line.push(
				crate::ui::controls::checkbox(guest.optional)
					.label("Optional")
					.on_toggle(move |v| message(Action::Optional(email.clone(), v)))
					.text_size(size - 1.0),
			);
			line = line.push(
				button(text("×").size(size))
					.on_press(message(Action::Remove(guest.email.clone())))
					.style(crate::ui::controls::ghost),
			);
		}
		list = list.push(line);
	}
	if !form.can_invite {
		return list.into();
	}

	let taken: Vec<String> = form.guests.iter().map(|g| g.email.clone()).collect();
	let typed = form.query.trim();
	let found = if typed.is_empty() {
		Vec::new()
	} else {
		state
			.people
			.search_people(&state.calendar.events, &form.query, &taken)
	};
	let submit = if calendar::meeting::is_email(typed) {
		Action::AddTyped
	} else {
		found.first().map_or(Action::AddTyped, |first| Action::Add {
			email: first.email.clone(),
			name: first.name.clone(),
		})
	};
	list = list.push(
		crate::ui::controls::text_input("Add guests", &form.query)
			.on_input(move |query| message(Action::Query(query)))
			.on_submit(message(submit))
			.size(size)
			.width(Fill),
	);
	if let Some(problem) = &form.problem {
		list = list.push(text(problem).size(size - 1.0).style(text::danger));
	}
	if calendar::meeting::is_email(typed)
		&& !found.iter().any(|p| p.email.eq_ignore_ascii_case(typed))
		&& !taken.iter().any(|t| t.eq_ignore_ascii_case(typed))
	{
		list = list.push(
			button(text(format!("Add {typed}")).size(size).width(Fill))
				.width(Fill)
				.on_press(message(Action::AddTyped))
				.style(crate::ui::controls::secondary),
		);
	}
	if !found.is_empty() {
		let mut choices = column![].spacing(4);
		for person in found {
			let label = if person.name.is_empty() {
				person.email.clone()
			} else {
				format!("{} · {}", person.name, person.email)
			};
			choices = choices.push(
				button(text(label).size(size).width(Fill))
					.width(Fill)
					.on_press(message(Action::Add {
						email: person.email,
						name: person.name,
					}))
					.style(crate::ui::controls::ghost),
			);
		}
		list = list.push(
			container(crate::ui::controls::scrollable(choices).height(Length::Shrink))
				.max_height(160),
		);
	}
	list.into()
}
