//! The panel that edits an event that already exists.

use super::*;
use crate::ui::section_icon::Section;
use iced::widget::column;

fn high_contrast(theme: &Theme) -> bool {
	use timeparagon_core::theme::Scheme;
	[
		Scheme::LightHighContrast.palette(),
		Scheme::DarkHighContrast.palette(),
	]
	.contains(&theme.palette())
}

/// The color of a section heading, and of the icon beside it.
fn heading_color(theme: &Theme) -> Color {
	if high_contrast(theme) {
		theme.extended_palette().background.base.text
	} else {
		theme.extended_palette().secondary.base.color
	}
}

/// One of an item editor's sections, headed by its icon and title.
pub(crate) fn item_section<'a>(
	section: Section,
	fields: impl Into<Element<'a, Message>>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let heading = row![
		crate::ui::section_icon::view(section, metrics.label() + 3.0, heading_color),
		crate::ui::controls::field_label(section.title(), metrics.label()).style(
			|theme: &Theme| text::Style {
				color: Some(heading_color(theme)),
			}
		),
	]
	.spacing(6)
	.align_y(iced::Center);
	card(heading.into(), fields.into())
}

/// A quiet inset card keeps related fields together on light and dark themes.
pub(crate) fn form_section<'a>(
	title: &'static str,
	fields: impl Into<Element<'a, Message>>,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let heading =
		crate::ui::controls::field_label(title, metrics.label()).style(|theme: &Theme| {
			text::Style {
				color: Some(heading_color(theme)),
			}
		});
	card(heading.into(), fields.into())
}

fn card<'a>(heading: Element<'a, Message>, fields: Element<'a, Message>) -> Element<'a, Message> {
	container(
		column![
			heading,
			iced::widget::rule::horizontal(1).style(|theme: &Theme| {
				let mut style = iced::widget::rule::default(theme);
				if high_contrast(theme) {
					style.color = theme.extended_palette().background.stronger.color;
				}
				style
			}),
			fields,
		]
		.spacing(10)
		.width(Fill),
	)
	.padding(12)
	.width(Fill)
	.style(|theme: &Theme| {
		let palette = theme.extended_palette();
		if high_contrast(theme) {
			return container::Style {
				background: Some(palette.background.weaker.color.into()),
				border: iced::Border {
					color: palette.background.stronger.color,
					width: 2.0,
					radius: 8.0.into(),
				},
				..Default::default()
			};
		}
		container::Style {
			background: Some(
				Color {
					a: 0.025,
					..palette.background.base.text
				}
				.into(),
			),
			border: iced::Border {
				color: Color {
					a: 0.10,
					..palette.background.base.text
				},
				width: 1.0,
				radius: 8.0.into(),
			},
			..Default::default()
		}
	})
	.into()
}

/// The in-place editor for a calendar event or time block.
///
/// It is the same set of fields the new-event dialog collects, bound to the
/// event's live [`calendar::EditDraft`] so changes appear in the pane rather
/// than in a popup. Save writes them to Google; Close discards the draft.
pub fn event_editor<'a>(
	state: &'a State,
	event: &'a Event,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let Some(draft) = state
		.calendar
		.edit_draft
		.as_ref()
		.filter(|draft| draft.id == event.id)
	else {
		return column![
			titled(
				state,
				event,
				super::super::links::text(event.title.clone(), metrics.label() + 2.0),
				None,
				metrics,
			),
			text(schedule_line(event, state.config.appearance.time_format))
				.size(metrics.label())
				.style(text::secondary),
		]
		.spacing(metrics.spacing)
		.into();
	};

	if draft.loading {
		let mut loading = column![text("Loading recurrence…").size(metrics.label())].spacing(6);
		if state.calendar.error.is_some() {
			loading = loading.push(
				crate::ui::controls::quiet_button("Retry")
					.on_press(Message::Event(EventMessage::EventOpened(event.id.clone()))),
			);
		}
		return loading.into();
	}
	let label = |name: &'static str| crate::ui::controls::field_label(name, metrics.label());
	// Something being added sits inside the creation form, which supplies its
	// heading and actions.
	let creating = state
		.inbox
		.draft
		.as_ref()
		.and_then(|form| form.entry.as_ref())
		.is_some_and(|entry| entry.id == event.id);
	let block = event.id == crate::inbox::ENTRY_BLOCK_ID
		|| crate::timeblocking::is_block(event, &state.config.calendar);

	let title: Element<'a, Message> = if creating {
		let mut input = creation_title_input("Add title", &draft.title, metrics);
		if !draft.saving {
			input = input
				.on_input(|v0| Message::EventEdit(EventEditMessage::EventEditTitleChanged(v0)))
				.on_submit(Message::Inbox(crate::inbox::Action::Create));
		}
		input.into()
	} else if let Some(habit) = state
		.habits
		.habit_of(event)
		.and_then(|id| state.habits.library.habit(id))
	{
		text(&habit.name)
			.size(metrics.label() + 6.0)
			.font(Font {
				weight: Weight::Bold,
				..Font::DEFAULT
			})
			.into()
	} else if draft.editing_title {
		column![
			crate::ui::controls::text_input("Title", &draft.title)
				.id(iced::widget::Id::new("event-title"))
				.on_input(|v0| Message::EventEdit(EventEditMessage::EventEditTitleChanged(v0)))
				.on_submit(Message::EventEdit(EventEditMessage::EventEditSaveRequested))
				.size(metrics.label() + 6.0)
				.width(Fill),
			text("Press Enter to save")
				.size(metrics.label() - 2.0)
				.style(text::secondary),
		]
		.spacing(4)
		.into()
	} else {
		button(text(&draft.title).size(metrics.label() + 6.0).font(Font {
			weight: Weight::Bold,
			..Font::DEFAULT
		}))
		.padding(0)
		.width(Fill)
		.style(crate::ui::controls::ghost)
		.on_press(Message::Event(EventMessage::EventTitleEdit))
		.into()
	};
	// Habits and time blocks are always timed, so only a plain event can be
	// switched to whole days.
	let can_be_all_day = !event.is_habit() && !block;
	let targets = state.calendar.move_targets(event, &state.config.calendar);
	let source: Option<Element<'a, Message>> = if targets.is_empty() || event.is_calendar_task() {
		None
	} else {
		let options: Vec<CalendarChoice> = targets
			.into_iter()
			.map(|calendar| CalendarChoice {
				id: calendar.id.clone(),
				name: calendar.name.clone(),
				color: calendar.color,
			})
			.collect();
		let selected = options
			.iter()
			.find(|option| option.id == draft.calendar_id)
			.cloned();
		Some(calendar_select(
			options,
			selected,
			draft.calendar_dropdown_open,
			metrics,
			|id| Message::EventEdit(EventEditMessage::EventEditCalendarSelected(id)),
			Message::EventEdit(EventEditMessage::EventEditCalendarDropdownToggled),
		))
	};
	let format = state.config.appearance.time_format;
	let size = metrics.label();
	let mut scheduling = column![].spacing(metrics.spacing).width(Fill);
	let all_day = can_be_all_day.then(|| {
		crate::ui::time_span::all_day(
			draft.all_day_mode(),
			&calendar::all_day::Mode::ALL,
			size,
			(!draft.saving)
				.then_some(|mode| Message::EventEdit(EventEditMessage::EventEditAllDayMode(mode))),
		)
	});
	let clock = |end: &str, value: &str, change: fn(String) -> EventEditMessage| {
		let key = format!("{}:{end}", draft.id);
		let open = crate::ui::controls::clock_state(state, &key);
		(!draft.all_day).then(|| {
			crate::ui::controls::clock(format, value, key, open, !draft.saving, size, move |v| {
				Message::EventEdit(change(v))
			})
		})
	};
	let start = crate::ui::time_span::Endpoint {
		label: "Start",
		date: Some(
			crate::ui::controls::date_chip(&draft.date_text, false, true, size, |v0| {
				Message::EventEdit(EventEditMessage::EventEditDateChanged(v0))
			})
			.into(),
		),
		time: clock(
			"start",
			&draft.start_text,
			EventEditMessage::EventEditStartChanged,
		),
	};
	// An all-day end date is the last day covered, not Google's exclusive end.
	let end = crate::ui::time_span::Endpoint {
		label: "End",
		date: Some(
			crate::ui::controls::date_chip(&draft.end_date_text, false, true, size, |v0| {
				Message::Event(EventMessage::EventEndDateChanged(v0))
			})
			.into(),
		),
		time: clock(
			"end",
			&draft.end_text,
			EventEditMessage::EventEditEndChanged,
		),
	};
	let length = (!draft.all_day).then(|| {
		crate::ui::time_span::length(
			(draft.end - draft.start).num_minutes(),
			None,
			!draft.saving,
			size,
			|minutes| Message::EventEdit(EventEditMessage::EventEditLengthChanged(minutes)),
		)
	});
	scheduling = scheduling.push(
		container(crate::ui::time_span::view(
			start,
			length,
			Some(end),
			all_day,
			metrics,
		))
		.padding(iced::Padding::ZERO.bottom(6.0)),
	);
	scheduling = scheduling.push(super::super::recurrence::editor(
		&draft.rule,
		state.config.calendar.first_day_of_week,
		metrics,
		false,
		event.is_habit(),
		Some(Message::EventEdit(
			EventEditMessage::EventEditRepeatPreview(Some(calendar::first_of_month(
				draft.start.date_naive(),
			))),
		)),
		|v| Message::EventEdit(EventEditMessage::EventEditRecurrence(v)),
	));
	if event.is_calendar_task() && !event.is_habit() {
		scheduling = scheduling.push(
			column![
				label("Deadline"),
				super::super::controls::date(
					state.config.appearance.time_format,
					&draft.deadline_text,
					true,
					true,
					!draft.saving,
					metrics.label(),
					|value| Message::EventEdit(EventEditMessage::EventEditDeadlineChanged(value)),
				),
			]
			.spacing(6)
			.width(Fill),
		);
	}
	let new_habit = is_new_habit(event);
	// Notes and places attach to something that already exists.
	let unsaved = new_habit || creating || event.id == crate::inbox::NEW_EVENT_ID;

	// Details: Calendar first, then Description, then Location.
	let mut details_section = column![].spacing(metrics.spacing).width(Fill);
	if let Some(source) = source {
		details_section = details_section.push(source);
	}
	details_section = details_section.push(super::super::description::inline_editor(
		&event.id,
		&state.form_editors.event_edit,
		&draft.description,
		draft.saving,
		metrics,
		|action| {
			Message::Event(EventMessage::FormEdited(
				crate::app::FormField::EventEdit,
				action,
			))
		},
	));
	if !unsaved {
		let place =
			crate::travel::shown_place(state, event).and_then(|id| state.config.travel.place(id));
		if place.is_none() && draft.place.is_none() && !event.details.location.is_empty() {
			details_section = details_section.push(detail_line(
				"Location",
				event.details.location.clone(),
				metrics,
			));
		}
		details_section =
			details_section
				.push(label("Location"))
				.push(super::super::travel::location_control(
					state,
					crate::travel::PickTarget::Event(event.id.clone()),
					place,
					"Add location",
					metrics,
				));
	}

	let color = item_color_picker(
		&draft.color_input,
		metrics,
		|v| Message::EventEdit(EventEditMessage::ColorChanged(v)),
		|v| Message::EventEdit(EventEditMessage::ColorChanged(v)),
	);
	let title = if creating {
		creation_titled(state, event, title, &draft.color_input, color, metrics)
	} else {
		titled(state, event, title, Some(color), metrics)
	};
	let mut body = column![
		title,
		item_section(
			Section::Occurrence,
			super::super::timeblocking::scheduled_by_block(state, event, scheduling, metrics),
			metrics
		),
		item_section(Section::Details, details_section, metrics),
	]
	.spacing(metrics.spacing)
	.width(Fill);

	// Organization: Projects, Labels (or Habit), and Notes at the bottom.
	let mut organization = column![].spacing(metrics.spacing).width(Fill);
	organization = organization.push(event_projects(state, &draft.projects, metrics, |v| {
		Message::EventEdit(EventEditMessage::EventEditProjects(v))
	}));
	if event.is_habit() {
		organization = organization.push(event_habit_picker(state, event, metrics));
	} else {
		organization = organization.push(event_labels(state, draft, metrics));
	}
	if !unsaved {
		if let Some(target) = crate::notes::target_of(state, event) {
			organization = organization.push(super::super::notes::staged_section(
				state, target, draft, metrics,
			));
		} else {
			organization = organization.push(
				text("Choose a habit above to keep notes on it.")
					.size(metrics.label())
					.style(text::secondary),
			);
		}
	}
	body = body.push(item_section(Section::Organization, organization, metrics));
	if !event.is_task() && !event.details.habit && !new_habit {
		let mut meeting = column![].spacing(metrics.spacing).width(Fill);
		if !block {
			meeting = meeting.push(meeting_section(
				state,
				&draft.meeting,
				(!unsaved).then_some(event),
				metrics,
				|v| Message::EventEdit(EventEditMessage::EventEditMeeting(v)),
			));
		} else {
			if !event.details.organizer.is_empty() {
				meeting = meeting.push(
					column![
						label("Organizer"),
						super::super::links::text(event.details.organizer.clone(), metrics.label()),
					]
					.spacing(4)
					.width(Fill),
				);
			}
			for link in super::super::meetings::links(event) {
				meeting = meeting.push(super::super::meetings::join_button(link, metrics));
			}
			if !event.details.attendees.is_empty() && event.details.attendance.guests.is_empty() {
				meeting = meeting.push(detail_line(
					"Guests",
					event.details.attendees.join("\n"),
					metrics,
				));
			}
		}
		body = body.push(item_section(Section::Meeting, meeting, metrics));
	}
	let hidden = (!creating && !is_new_habit(event) && event.id != crate::inbox::NEW_EVENT_ID)
		.then(|| {
			let value = draft
				.hidden_today
				.unwrap_or_else(|| state.config.calendar.event_hidden(event));
			(
				value,
				Message::EventEdit(EventEditMessage::EventEditHiddenToggled(!value)),
			)
		});
	body = body.push(event_other(&draft.options, hidden, metrics, |v| {
		Message::EventEdit(EventEditMessage::EventEditOptions(v))
	}));

	if !creating && state.calendar.open_event.as_deref() != Some(event.id.as_str()) {
		body = body.push(event_save_control(state, event, metrics));
	}
	body.into()
}

/// Whether this is a habit event that has not been added yet.
fn is_new_habit(event: &Event) -> bool {
	event.id == crate::habits::NEW_HABIT_ID || event.id == crate::inbox::ENTRY_HABIT_ID
}

pub(super) fn event_other<'a>(
	options: &'a calendar::event_options::EventOptions,
	hidden: Option<(bool, Message)>,
	metrics: &Metrics,
	message: fn(calendar::event_options::Action) -> Message,
) -> Element<'a, Message> {
	let mut fields = column![
		event_presence(options, metrics, message),
		container(event_notifications(options, metrics, message))
			.padding(iced::Padding::ZERO.top(8.0)),
	]
	.spacing(metrics.spacing)
	.width(Fill);
	if let Some((checked, action)) = hidden {
		fields = fields.push(
			container(
				column![
					crate::ui::controls::field_label("Hidden", metrics.label()),
					crate::ui::controls::with_info(
						button(
							row![
								crate::ui::controls::toggler(checked).size(metrics.label() + 5.0),
								text("Hide from day view").size(metrics.label()).width(Fill),
							]
							.spacing(8)
							.align_y(Alignment::Center)
						)
						.width(Fill)
						.padding(0)
						.style(crate::ui::controls::ghost)
						.on_press(action),
						calendar::hidden::HELP,
						metrics.label(),
					),
				]
				.spacing(8),
			)
			.padding(iced::Padding::ZERO.top(8.0)),
		);
	}
	form_section("Other", fields, metrics)
}

pub(super) fn event_notifications<'a>(
	options: &'a calendar::event_options::EventOptions,
	metrics: &Metrics,
	message: fn(calendar::event_options::Action) -> Message,
) -> Element<'a, Message> {
	use calendar::event_options::{
		Action, CALENDAR_REMINDER_HELP, CATEGORY_REMINDER_HELP, Method, Unit,
	};
	let size = metrics.label();
	let settings = options.notifications();
	let toggle = |label: &'static str, checked: bool, help: &'static str, action| {
		crate::ui::controls::with_info(
			button(
				row![
					crate::ui::controls::toggler(checked).size(size + 5.0),
					text(label).size(size).width(Fill),
				]
				.spacing(8)
				.align_y(Alignment::Center),
			)
			.width(Fill)
			.padding(0)
			.style(crate::ui::controls::ghost)
			.on_press(message(action)),
			help,
			size,
		)
	};
	let mut notifications = column![
		crate::ui::controls::field_label("Notifications", size),
		toggle(
			"Enable default calendar reminder",
			settings.calendar,
			CALENDAR_REMINDER_HELP,
			Action::Defaults(!settings.calendar)
		),
		toggle(
			"Enable default category reminder",
			settings.category,
			CATEGORY_REMINDER_HELP,
			Action::CategoryDefault(!settings.category)
		),
	]
	.spacing(8)
	.width(Fill);
	if !settings.calendar && !settings.category && settings.additional.is_empty() {
		notifications =
			notifications.push(text("No notifications").size(size).style(text::secondary));
	}
	for (i, reminder) in options.additional_reminders().iter().enumerate() {
		notifications = notifications.push(
			column![
				row![
					crate::ui::controls::pick_list(
						[Method::Notification, Method::Email],
						Some(reminder.method),
						move |v| message(Action::Method(i, v))
					)
					.text_size(size)
					.width(Fill),
					button(text("×").size(size))
						.on_press(message(Action::Remove(i)))
						.style(crate::ui::controls::ghost),
				]
				.spacing(8)
				.align_y(Alignment::Center),
				row![
					crate::ui::controls::text_input(
						"10",
						&reminder.input.clone().unwrap_or_else(|| (reminder.minutes
							/ reminder.unit.factor())
						.to_string())
					)
					.on_input(move |v| message(Action::Minutes(i, v)))
					.size(size)
					.width(80),
					crate::ui::controls::pick_list(
						[Unit::Minutes, Unit::Hours, Unit::Days, Unit::Weeks],
						Some(reminder.unit),
						move |v| message(Action::Unit(i, v))
					)
					.text_size(size),
					text("before").size(size),
				]
				.spacing(8)
				.align_y(Alignment::Center),
			]
			.spacing(6),
		);
	}
	notifications = notifications.push(
		button(text("Add notification").size(size))
			.on_press_maybe(
				options
					.can_add_notification()
					.then_some(message(Action::Add)),
			)
			.style(crate::ui::controls::ghost),
	);
	notifications.into()
}

pub(super) fn event_presence<'a>(
	options: &'a calendar::event_options::EventOptions,
	metrics: &Metrics,
	message: fn(calendar::event_options::Action) -> Message,
) -> Element<'a, Message> {
	use calendar::event_options::{Action, Availability, Visibility};
	let size = metrics.label();
	row![
		column![
			crate::ui::controls::with_info(
				crate::ui::controls::field_label("Availability", size).width(Fill),
				calendar::event_options::AVAILABILITY_HELP,
				size
			),
			crate::ui::controls::pick_list(
				[Availability::Busy, Availability::Free],
				Some(options.transparency),
				move |v| message(Action::Availability(v))
			)
			.text_size(size)
			.width(Fill),
		]
		.spacing(6)
		.width(Fill),
		column![
			crate::ui::controls::with_info(
				crate::ui::controls::field_label("Visibility", size).width(Fill),
				calendar::event_options::VISIBILITY_HELP,
				size
			),
			crate::ui::controls::pick_list(
				[Visibility::Default, Visibility::Public, Visibility::Private],
				Some(options.visibility),
				move |v| message(Action::Visibility(v))
			)
			.text_size(size)
			.width(Fill),
		]
		.spacing(6)
		.width(Fill),
	]
	.spacing(10)
	.width(Fill)
	.into()
}

/// Split save button with independent pointer targets and an upward scope menu.
pub(super) fn event_save_control<'a>(
	state: &'a State,
	event: &Event,
	metrics: &Metrics,
) -> Element<'a, Message> {
	event_scope_control(state, event, metrics, false)
}

pub(super) fn event_scope_control<'a>(
	state: &'a State,
	event: &Event,
	metrics: &Metrics,
	deleting: bool,
) -> Element<'a, Message> {
	use crate::ui::section_icon::{ActionIcon, action as action_icon};

	let height = 40.0;
	if event.id == crate::habits::NEW_HABIT_ID && !deleting {
		return button(
			text(if state.habits.busy {
				"Saving…"
			} else {
				"Save"
			})
			.size(metrics.label())
			.center()
			.width(Fill),
		)
		.width(Fill)
		.height(height)
		.on_press_maybe(
			(!state.habits.busy)
				.then_some(Message::EventEdit(EventEditMessage::EventEditSaveRequested)),
		)
		.style(super::super::controls::primary)
		.into();
	}
	let saving = state
		.calendar
		.edit_draft
		.as_ref()
		.is_some_and(|draft| draft.saving);
	let busy = saving
		|| state
			.calendar
			.edit_draft
			.as_ref()
			.is_some_and(|draft| draft.loading);
	let request = if deleting {
		Message::Event(EventMessage::EventDeleteRequested(event.id.clone()))
	} else {
		Message::EventEdit(EventEditMessage::EventEditSaveRequested)
	};
	// "Current and future" and "all" only mean something for a series. Sleep
	// uses "current and future" to change its shared schedule, and a habit is
	// always a series even before its master has loaded.
	let scoped_choices =
		event.is_recurring() || event.details.habit || event.details.sleep.is_some();
	// A time block can take the tasks and habits planned in it along.
	let with_tasks = deleting && crate::timeblocking::is_block(event, &state.config.calendar);
	// A single block only offers that when something is planned in it.
	let single_with_tasks =
		with_tasks && !scoped_choices && !crate::timeblocking::assigned(state, event).is_empty();

	let trash_icon = || {
		container(action_icon(ActionIcon::Trash, 18.0, |theme| {
			theme.extended_palette().background.base.text
		}))
		.center_x(Fill)
		.center_y(Fill)
	};

	if !scoped_choices && !single_with_tasks {
		if deleting {
			let single = button(trash_icon())
				.width(44.0)
				.height(height)
				.padding(0)
				.on_press_maybe((!busy).then_some(request))
				.style(super::super::view_half_style(false));
			return container(single)
				.id(iced::widget::Id::new("event-delete"))
				.clip(true)
				.style(super::super::view_button_style(false))
				.into();
		}
		let single = button(
			text(if saving { "Saving…" } else { "Save" })
				.size(metrics.label())
				.center()
				.width(Fill),
		)
		.width(Fill)
		.height(height)
		.on_press_maybe((!busy).then_some(request))
		.style(super::super::view_half_style(true));
		return container(single)
			.id(iced::widget::Id::new("event-save"))
			.clip(true)
			.style(super::super::view_button_style(true))
			.into();
	}

	let toggle = if deleting {
		Message::EventEdit(EventEditMessage::EventEditDeleteMenuToggled)
	} else {
		Message::EventEdit(EventEditMessage::EventEditSaveMenuToggled)
	};
	let scoped = |scope| {
		if deleting {
			Message::Event(EventMessage::EventDeleteScoped(event.id.clone(), scope))
		} else {
			Message::EventEdit(EventEditMessage::EventEditSaveScoped(scope))
		}
	};

	let main: Element<'a, Message> = if deleting {
		container(
			button(trash_icon())
				.width(38.0)
				.height(height)
				.padding(0)
				.on_press_maybe((!busy).then_some(request.clone()))
				.style(super::super::view_half_style(false)),
		)
		.id(iced::widget::Id::new("event-delete"))
		.into()
	} else {
		container(
			button(
				text(if saving { "Saving…" } else { "Save" })
					.size(metrics.label())
					.center()
					.width(Fill),
			)
			.width(Fill)
			.height(height)
			.on_press_maybe((!busy).then_some(request.clone()))
			.style(super::super::view_half_style(true)),
		)
		.id(iced::widget::Id::new("event-save"))
		.width(Fill)
		.into()
	};

	let arrow_color: fn(&Theme) -> Color = if deleting {
		|theme| theme.extended_palette().background.base.text
	} else {
		|theme| theme.extended_palette().primary.base.text
	};
	let arrow = container(
		button(
			container(action_icon(ActionIcon::ChevronUp, 17.0, arrow_color))
				.center_x(Fill)
				.center_y(Fill),
		)
		.width(if deleting { 30.0 } else { 36.0 })
		.height(height)
		.padding(0)
		.on_press_maybe((!busy).then_some(toggle.clone()))
		.style(super::super::view_half_style(!deleting)),
	)
	.id(iced::widget::Id::new(if deleting {
		"event-delete-menu"
	} else {
		"event-save-menu"
	}));

	let divider = container(Space::new().height(22.0))
		.width(1.0)
		.style(move |theme: &Theme| container::Style {
			background: Some(
				if deleting {
					theme.extended_palette().background.stronger.color
				} else {
					theme.extended_palette().primary.base.text.scale_alpha(0.35)
				}
				.into(),
			),
			..Default::default()
		});

	let split = container(
		row![main, divider, arrow]
			.spacing(0)
			.align_y(Alignment::Center),
	)
	.width(if deleting { Length::Shrink } else { Fill })
	.clip(true)
	.style(super::super::view_button_style(!deleting));

	let open = state.calendar.edit_draft.as_ref().is_some_and(|draft| {
		if deleting {
			draft.delete_menu_open
		} else {
			draft.save_menu_open
		}
	});
	let choice = |label: &'static str, message: Message| {
		button(text(label).size(metrics.label()).width(Fill))
			.width(Fill)
			.padding(10)
			.on_press(message)
			.style(super::super::controls::secondary)
	};
	let with_tasks_choice = |label, scope| {
		with_tasks.then(|| {
			choice(
				label,
				Message::Event(EventMessage::EventDeleteWithTasks(event.id.clone(), scope)),
			)
		})
	};
	let choices = if single_with_tasks {
		column![
			choice("Delete current event", request),
			choice(
				"Delete including planned tasks",
				Message::Event(EventMessage::EventDeleteWithTasks(
					event.id.clone(),
					calendar::SaveScope::Current,
				)),
			),
		]
	} else {
		column![
			choice(
				if deleting {
					"Delete current event"
				} else {
					"Save current event"
				},
				request,
			),
			choice(
				if deleting {
					"Delete current and future events"
				} else {
					"Save current and future events"
				},
				scoped(calendar::SaveScope::CurrentAndFuture),
			),
		]
		.push(with_tasks_choice(
			"Delete current and future events including planned tasks",
			calendar::SaveScope::CurrentAndFuture,
		))
		.push(choice(
			if deleting {
				"Delete all events"
			} else {
				"Save all events"
			},
			scoped(calendar::SaveScope::All),
		))
		.push(with_tasks_choice(
			"Delete all events including planned tasks",
			calendar::SaveScope::All,
		))
	}
	.spacing(4);
	let menu = container(choices)
		.padding(6)
		.width(Fill)
		.style(super::super::controls::surface);
	let menu_width = (metrics.size.width - metrics.padding * 2.0).clamp(220.0, 320.0);
	super::super::anchored_menu::anchored_menu_above(
		split,
		menu,
		open,
		toggle,
		Some(menu_width),
		deleting,
	)
}

/// The same add/search/remove flow used for task projects, staged until Save.
pub(super) fn event_projects<'a>(
	state: &'a State,
	selection: &'a calendar::projects::Selection,
	metrics: &Metrics,
	message: fn(calendar::projects::Action) -> Message,
) -> Element<'a, Message> {
	use calendar::projects::Action;
	let mut content = column![crate::ui::controls::field_label(
		"Projects",
		metrics.label()
	)]
	.spacing(6)
	.width(Fill);
	if selection.ids.is_empty() {
		content = content.push(
			text("No projects")
				.size(metrics.label())
				.style(text::secondary),
		);
	}
	for id in &selection.ids {
		let project = state.config.projects.get(*id);
		let name = project
			.map(|p| state.config.projects.project_path(p))
			.unwrap_or_else(|| format!("Removed project ({id})"));
		let color = project
			.and_then(|p| p.color())
			.unwrap_or(Color::from_rgb8(0x9a, 0x9a, 0x9e));
		content = content.push(
			row![
				color_circle(color),
				text(name).size(metrics.label()).width(Fill),
				button(text("×").size(metrics.label()))
					.on_press(message(Action::Remove(*id)))
					.style(crate::ui::controls::ghost),
			]
			.spacing(6)
			.align_y(Alignment::Center),
		);
	}
	content = content.push(
		button(
			text(if selection.open {
				"Done"
			} else {
				"Add project"
			})
			.size(metrics.label())
			.center()
			.width(Fill),
		)
		.width(Fill)
		.on_press(message(Action::Toggle))
		.style(crate::ui::controls::secondary),
	);
	if selection.open {
		content = content.push(
			crate::ui::controls::text_input("Search projects…", &selection.query)
				.on_input(move |query| message(Action::Query(query)))
				.size(metrics.label())
				.width(Fill),
		);
		let query = selection.query.trim().to_lowercase();
		let available: Vec<_> = state
			.config
			.projects
			.sorted_paths()
			.into_iter()
			.filter(|(p, _)| !selection.ids.contains(&p.id))
			.filter(|(_, name)| name.to_lowercase().contains(&query))
			.collect();
		if available.is_empty() {
			content = content.push(
				text(if state.config.projects.items.is_empty() {
					"Create a project in Projects first"
				} else if query.is_empty() {
					"Every project is already added"
				} else {
					"No matching projects"
				})
				.size(metrics.label())
				.style(text::secondary),
			);
		}
		let mut choices = column![].spacing(4);
		for (project, name) in available {
			choices = choices.push(
				row![
					color_circle(
						project
							.color()
							.unwrap_or(Color::from_rgb8(0x9a, 0x9a, 0x9e))
					),
					button(text(name).size(metrics.label()).width(Fill))
						.width(Fill)
						.on_press(message(Action::Add(project.id)))
						.style(crate::ui::controls::ghost),
				]
				.spacing(6)
				.align_y(Alignment::Center),
			);
		}
		content = content.push(
			container(crate::ui::controls::scrollable(choices).height(Length::Shrink))
				.max_height(160),
		);
	}
	content.into()
}

/// The same add/search/remove flow as [`event_projects`], plus a "Create label"
/// button so a label that doesn't exist yet can always be created.
fn event_labels<'a>(
	state: &'a State,
	draft: &'a calendar::EditDraft,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let mut content = column![crate::ui::controls::field_label("Labels", metrics.label())]
		.spacing(6)
		.width(Fill);
	if draft.labels.is_empty() {
		content = content.push(
			text("No labels")
				.size(metrics.label())
				.style(text::secondary),
		);
	}
	for value in &draft.labels {
		content = content.push(
			row![
				text(value).size(metrics.label()).width(Fill),
				button(text("×").size(metrics.label()))
					.on_press(Message::Event(EventMessage::EventLabelRemove(
						value.clone()
					)))
					.style(crate::ui::controls::ghost),
			]
			.spacing(6)
			.align_y(Alignment::Center),
		);
	}
	content = content.push(
		button(
			text(if draft.label_picker_open {
				"Done"
			} else {
				"Add label"
			})
			.size(metrics.label())
			.center()
			.width(Fill),
		)
		.width(Fill)
		.on_press(Message::Event(EventMessage::EventLabelPickerToggled))
		.style(crate::ui::controls::secondary),
	);
	if draft.label_picker_open {
		content = content.push(
			crate::ui::controls::text_input("Search labels…", &draft.label_draft)
				.on_input(|v0| Message::Event(EventMessage::EventLabelDraft(v0)))
				.on_submit(Message::Event(EventMessage::EventLabelAdd))
				.size(metrics.label())
				.width(Fill),
		);
		let available =
			calendar::available_labels(&state.calendar.events, &draft.labels, &draft.label_draft);
		if available.is_empty() {
			content = content.push(
				text(if draft.label_draft.trim().is_empty() {
					"No other labels yet"
				} else {
					"No matching labels"
				})
				.size(metrics.label())
				.style(text::secondary),
			);
		} else {
			let mut choices = column![].spacing(4);
			for label in available {
				choices = choices.push(
					button(text(label.clone()).size(metrics.label()).width(Fill))
						.width(Fill)
						.on_press(Message::Event(EventMessage::EventLabelPicked(label)))
						.style(crate::ui::controls::ghost),
				);
			}
			content = content.push(
				container(crate::ui::controls::scrollable(choices).height(Length::Shrink))
					.max_height(160),
			);
		}
		content = content.push(
			button(
				text("Create label")
					.size(metrics.label())
					.center()
					.width(Fill),
			)
			.width(Fill)
			.on_press(Message::Event(EventMessage::EventLabelAdd))
			.style(crate::ui::controls::secondary),
		);
	}
	content.into()
}

/// A night has just two timestamps and independent confidence flags.
pub(super) fn sleep_editor<'a>(
	state: &'a State,
	event: &Event,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let Some(draft) = state.calendar.edit_draft.as_ref() else {
		return Space::new().into();
	};
	let Some(record) = draft.sleep.as_ref() else {
		return Space::new().into();
	};
	let mut preview = event.clone();
	preview.start = draft.start;
	preview.end = draft.end;
	let format = state.config.appearance.time_format;
	let size = metrics.label();
	// The days follow from the times, so they are shown rather than chosen.
	let end = |label: &'static str,
	           day: NaiveDate,
	           value: &'a str,
	           change: fn(String) -> EventEditMessage| {
		let key = format!("{}:{label}", draft.id);
		let open = crate::ui::controls::clock_state(state, &key);
		crate::ui::time_span::Endpoint {
			label,
			date: Some(
				text(crate::ui::controls::day_caption(day))
					.size(size)
					.style(text::secondary)
					.into(),
			),
			time: Some(crate::ui::controls::clock(
				format,
				value,
				key,
				open,
				!draft.saving,
				size,
				move |v| Message::EventEdit(change(v)),
			)),
		}
	};
	let times = crate::ui::time_span::view(
		end(
			"Bedtime",
			draft.start.date_naive(),
			&draft.start_text,
			EventEditMessage::EventEditStartChanged,
		),
		Some(crate::ui::time_span::length(
			(draft.end - draft.start).num_minutes(),
			// The clocks alone have to place the night within a day.
			Some(24 * 60 - calendar::span::STEP_MINUTES),
			!draft.saving,
			size,
			|minutes| Message::EventEdit(EventEditMessage::EventEditLengthChanged(minutes)),
		)),
		Some(end(
			"Wake-up",
			draft.end.date_naive(),
			&draft.end_text,
			EventEditMessage::EventEditEndChanged,
		)),
		None,
		metrics,
	);
	let mut body = column![
		titled(
			state,
			event,
			text("Sleep").size(metrics.label() + 6.0).font(Font {
				weight: Weight::Bold,
				..Font::DEFAULT
			}),
			None,
			metrics
		),
		text(calendar::sleep::duration(&preview)).size(metrics.label() + 10.0),
		item_section(Section::Occurrence, times, metrics,),
	]
	.spacing(metrics.spacing)
	.width(Fill);
	body = body.push(actual_sleep(state, draft, record, &preview, metrics));
	let mut save = crate::ui::controls::action_button(
		text(if draft.saving {
			"Saving…"
		} else {
			"Save sleep"
		})
		.center()
		.width(Fill),
	)
	.width(Fill);
	if !draft.saving {
		save = save.on_press(Message::Settings(SettingsMessage::SleepSaveRequested));
	}
	// The timer works from the saved night, so it is offered from what is on
	// Google rather than from unsaved edits.
	let timer = calendar::sleep::timer(event, crate::clock::now()).map(|timer| {
		let mut button =
			crate::ui::controls::action_button(text(timer.label()).center().width(Fill))
				.width(Fill);
		if !draft.saving {
			button = button.on_press(Message::Settings(SettingsMessage::SleepTimerPressed(
				event.id.clone(),
			)));
		}
		Element::from(button)
	});
	container(
		column![crate::ui::controls::scrollable(body).height(Fill),]
			.push(timer)
			.push(
				column![
					save,
					button(text("Close").center().width(Fill))
						.width(Fill)
						.on_press(Message::Event(EventMessage::EventClosed))
						.style(crate::ui::controls::secondary),
				]
				.spacing(metrics.spacing),
			)
			.spacing(metrics.spacing)
			.height(Fill),
	)
	.padding(metrics.padding)
	.width(Fill)
	.height(Fill)
	.style(crate::ui::controls::surface)
	.into()
}

/// The night's actual sleep, editable, and the wake-up times that would give
/// 6 to 9 hours and the planned amount.
fn actual_sleep<'a>(
	state: &'a State,
	draft: &'a calendar::EditDraft,
	record: &calendar::sleep::Record,
	planned: &Event,
	metrics: &Metrics,
) -> Element<'a, Message> {
	let format = state.config.appearance.time_format;
	let summary = match (record.actual_start, record.actual_end) {
		(Some(start), Some(end)) => format!(
			"Slept {} (planned {})",
			calendar::sleep::minutes_label((end - start).num_minutes()),
			calendar::sleep::duration(planned)
		),
		(Some(start), None) => format!(
			"Sleeping since {} · {} so far",
			calendar::time_format::clock(start, format),
			calendar::sleep::minutes_label((crate::clock::now() - start).num_minutes())
		),
		_ => "Not recorded yet. Use Go to bed at bedtime, or enter the times.".to_owned(),
	};
	let field = |label: &'static str, value: &'a str, change: fn(String) -> SettingsMessage| {
		let key = format!("{}:{label}", draft.id);
		let open = crate::ui::controls::clock_state(state, &key);
		let mut controls = row![crate::ui::controls::clock(
			format,
			value,
			key,
			open,
			!draft.saving,
			metrics.label(),
			move |v0| Message::Settings(change(v0)),
		)]
		.spacing(6)
		.align_y(Alignment::Center);
		if !value.is_empty() && !draft.saving {
			controls = controls.push(
				button(text("Clear").size(metrics.label() - 1.0))
					.on_press(Message::Settings(change(String::new())))
					.style(crate::ui::controls::ghost),
			);
		}
		column![
			crate::ui::controls::field_label(label, metrics.label()),
			controls
		]
		.spacing(4)
		.width(Fill)
	};
	let mut preview = planned.clone();
	preview.details.sleep = Some(record.clone());
	let mut predictions = column![].spacing(2);
	for (label, at) in calendar::sleep::wake_predictions(&preview) {
		predictions = predictions.push(
			row![
				text(label).size(metrics.label()).width(Fill),
				text(calendar::time_format::clock(at, format)).size(metrics.label()),
			]
			.spacing(6),
		);
	}
	let basis = if record.actual_start.is_some() {
		"Counted from when sleep actually started."
	} else {
		"Counted from the planned bedtime."
	};
	column![
		form_section(
			"Actual sleep",
			column![
				text(summary).size(metrics.label()).style(text::secondary),
				field(
					"Actual sleep start",
					&draft.actual_start_text,
					SettingsMessage::SleepActualStartChanged
				),
				field(
					"Actual wake-up",
					&draft.actual_end_text,
					SettingsMessage::SleepActualEndChanged
				),
			]
			.spacing(metrics.spacing)
			.width(Fill),
			metrics,
		),
		form_section(
			"Wake up at",
			column![
				predictions,
				text(basis)
					.size(metrics.label() - 1.0)
					.style(text::secondary),
			]
			.spacing(metrics.spacing)
			.width(Fill),
			metrics,
		),
	]
	.spacing(metrics.spacing)
	.width(Fill)
	.into()
}

/// A habit an event can count towards, in the event editor's picker.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HabitChoice {
	id: Option<String>,
	name: String,
}

impl std::fmt::Display for HabitChoice {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.name)
	}
}

/// Which habit this event counts towards. A new event with no choice gets the
/// habit named after it when it is saved, created if need be.
fn event_habit_picker<'a>(
	state: &'a State,
	event: &Event,
	metrics: &Metrics,
) -> Element<'a, Message> {
	if event.is_task() {
		return super::super::timeblocking::habit_link(state, event, metrics);
	}
	let new = is_new_habit(event);
	let mut options = vec![HabitChoice {
		id: None,
		name: if new {
			"Match the title".to_owned()
		} else {
			"None".to_owned()
		},
	}];
	options.extend(
		state
			.habits
			.library
			.habits
			.iter()
			.filter(|habit| !habit.archived && habit.kind != timeparagon_core::habits::Kind::No)
			.map(|habit| HabitChoice {
				id: Some(habit.id.clone()),
				name: habit.name.clone(),
			}),
	);
	let staged = state
		.calendar
		.edit_draft
		.as_ref()
		.filter(|draft| draft.id == event.id && draft.habit_changed);
	let current = if new {
		event.details.habit_id.clone()
	} else if let Some(draft) = staged {
		draft.habit_id.clone()
	} else {
		state.habits.habit_of(event).map(str::to_owned)
	};
	let selected = options
		.iter()
		.find(|option| option.id == current)
		.cloned()
		.or_else(|| options.first().cloned());
	column![
		crate::ui::controls::field_label("Habit", metrics.label()),
		crate::ui::controls::pick_list(options, selected, |choice: HabitChoice| {
			Message::Habits(crate::habits::Action::EventHabitChosen(choice.id))
		})
		.text_size(metrics.label())
		.width(Fill),
	]
	.spacing(6)
	.width(Fill)
	.into()
}

/// The diameter of a color swatch in an item's color controls.
pub(crate) const SWATCH_SIZE: f32 = 28.0;
pub(crate) const SWATCH_GAP: f32 = 8.0;
/// How tall the free color picker is, its hue strip included.
const PICKER_HEIGHT: f32 = 150.0;

/// Google Calendar's event colors, a picker for any other color, and a way
/// back to the default, shared by item editors. `changed` follows the picker
/// while it is dragged; a swatch, the end of a drag and the reset go to
/// `picked`. Both take a palette ID, a `#RRGGBB` color, or "" for the default.
pub(crate) fn item_color_picker<'a>(
	input: &'a str,
	metrics: &Metrics,
	changed: impl Fn(String) -> Message + 'a,
	picked: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
	let selected = calendar::colors::resolve(input);
	let mut swatches = column![].spacing(SWATCH_GAP);
	for chunk in calendar::colors::palette().chunks(6) {
		let row_of: Vec<Element<'a, Message>> = chunk
			.iter()
			.map(|&color| {
				let id = calendar::colors::event_id(color).unwrap();
				let name = calendar::colors::event_name(id).unwrap_or_default();
				color_swatch(color, name, selected == Some(color), picked(id.to_owned()))
			})
			.collect();
		swatches = swatches.push(row(row_of).spacing(SWATCH_GAP));
	}
	let default = input.trim().is_empty();
	let reset = button(
		text("Reset to default")
			.size(metrics.label() - 1.0)
			.center()
			.width(Fill),
	)
	.width(Fill)
	.on_press_maybe((!default).then(|| picked(String::new())))
	.style(crate::ui::controls::secondary);
	let hex = |color: Color| crate::hex::HexColor(color).to_string();
	let custom = super::super::color_picker::view(
		selected,
		PICKER_HEIGHT,
		move |color| changed(hex(color)),
		move |color| picked(hex(color)),
	);
	column![
		crate::ui::controls::field_label("Color", metrics.label()),
		swatches,
		custom,
		reset,
	]
	.spacing(10)
	.width(Fill)
	.into()
}

/// A round swatch of one of Google's colors, checked when it is the item's.
/// Pointing at it gives it the heavier edge an event on the grid takes, and
/// names the color.
fn color_swatch<'a>(
	color: Color,
	name: &'static str,
	selected: bool,
	on_press: Message,
) -> Element<'a, Message> {
	let swatch = button(
		text(if selected { "✓" } else { "" })
			.size(14)
			.center()
			.width(Fill)
			.height(Fill)
			.color(calendar::colors::on_color(color)),
	)
	.width(SWATCH_SIZE)
	.height(SWATCH_SIZE)
	.padding(0)
	.on_press(on_press)
	.style(move |_, status| button::Style {
		background: Some(color.into()),
		border: iced::Border {
			radius: 999.0.into(),
			..super::event_border(matches!(
				status,
				button::Status::Hovered | button::Status::Pressed
			))
		},
		..button::Style::default()
	});
	iced::widget::tooltip(
		swatch,
		container(text(name).size(12)).padding([2, 6]),
		iced::widget::tooltip::Position::Top,
	)
	.gap(4)
	.style(crate::ui::controls::surface)
	.into()
}
