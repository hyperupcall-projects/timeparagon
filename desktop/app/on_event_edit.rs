//! The form for editing an event.

use super::*;

/// The event behind the draft being edited, which need not be the one open:
/// something new is filled in by the creation form, over whatever is.
fn edited_event(state: &State) -> Option<&calendar::Event> {
	let draft = state.calendar.edit_draft.as_ref()?;
	state
		.inbox
		.draft
		.as_ref()
		.and_then(|form| form.entry.as_ref())
		.filter(|entry| entry.id == draft.id)
		.or_else(|| state.calendar.event(&draft.id))
}

pub(super) fn update(state: &mut State, message: EventEditMessage) -> Task<Message> {
	match message {
		EventEditMessage::EventEditHiddenToggled(hidden) => {
			if let Some(draft) = &mut state.calendar.edit_draft
				&& !draft.loading
				&& !draft.saving
			{
				draft.hidden_today = Some(hidden);
			}
			Task::none()
		}
		EventEditMessage::ColorChanged(value) => {
			if let Some(draft) = &mut state.calendar.edit_draft
				&& !draft.saving
			{
				draft.color_input = value;
			}
			Task::none()
		}
		EventEditMessage::ColorMenuToggled(id) => {
			state.color_menu = (state.color_menu.as_deref() != Some(id.as_str())).then_some(id);
			Task::none()
		}
		EventEditMessage::ColorMenuClosed => {
			state.color_menu = None;
			Task::none()
		}
		EventEditMessage::EventEditDeadlineChanged(value) => {
			if let Some(draft) = &mut state.calendar.edit_draft {
				draft.deadline_text = value;
			}
			Task::none()
		}
		EventEditMessage::EventEditMeeting(action) => {
			let Some(draft) = state
				.calendar
				.edit_draft
				.as_mut()
				.filter(|draft| !draft.loading && !draft.saving)
			else {
				return Task::none();
			};
			enum SearchOp {
				None,
				EnsureContacts,
				Query(String),
			}
			let search = match &action {
				calendar::meeting::Action::Query(query)
				| calendar::meeting::Action::OrganizerQuery(query) => SearchOp::Query(query.clone()),
				calendar::meeting::Action::OrganizerToggle => {
					if !draft.meeting.changing_organizer {
						SearchOp::EnsureContacts
					} else {
						SearchOp::None
					}
				}
				_ => SearchOp::None,
			};
			draft.meeting.update(action);
			match search {
				SearchOp::Query(query) => crate::people::search_guests(state, &query),
				SearchOp::EnsureContacts => crate::people::ensure_contacts_loaded(state),
				SearchOp::None => Task::none(),
			}
		}
		EventEditMessage::EventEditOptions(action) => {
			if let Some(draft) = &mut state.calendar.edit_draft
				&& !draft.loading
				&& !draft.saving
			{
				draft.options.update(action);
			}
			Task::none()
		}
		EventEditMessage::EventEditRequested(id) => {
			state.calendar.begin_edit(&id);
			state.close_calendar_popup();
			Task::none()
		}
		EventEditMessage::EventEditProjects(action) => {
			if let calendar::projects::Action::Add(id) = &action
				&& state.config.projects.get(*id).is_none()
			{
				return Task::none();
			}
			if let Some(draft) = &mut state.calendar.edit_draft {
				draft.projects.update(action);
			}
			Task::none()
		}
		EventEditMessage::EventEditTitleChanged(title) => {
			// A habit event is named after its habit, unless it is still being added.
			if crate::inbox::creation::entry(state).is_none()
				&& edited_event(state)
					.and_then(|event| state.habits.habit_of(event))
					.is_some()
			{
				return Task::none();
			}
			if let Some(draft) = state.calendar.edit_draft.as_mut() {
				draft.title = title;
			}
			Task::none()
		}
		EventEditMessage::EventEditDescriptionChanged(description) => {
			if let Some(draft) = state.calendar.edit_draft.as_mut() {
				draft.description = description;
			}
			Task::none()
		}
		EventEditMessage::EventEditDateChanged(text) => {
			if let Some(draft) = state.calendar.edit_draft.as_mut() {
				draft.set_date_text(text);
			}
			Task::none()
		}
		EventEditMessage::EventEditRecurrence(action) => {
			if let Some(draft) = state.calendar.edit_draft.as_mut() {
				draft.recurrence_changed = true;
				draft.rule.apply_action(action, draft.start.date_naive());
			}
			Task::none()
		}
		EventEditMessage::EventEditRepeatPreview(month) => {
			if let Some(draft) = state.calendar.edit_draft.as_mut() {
				draft.repeat_preview = month;
			}
			Task::none()
		}
		EventEditMessage::EventEditStartChanged(text) => {
			if let Some(draft) = state.calendar.edit_draft.as_mut() {
				draft.set_start_text(text);
				draft.all_day = false;
			}
			Task::none()
		}
		EventEditMessage::EventEditAllDayMode(mode) => {
			if let Some(draft) = state
				.calendar
				.edit_draft
				.as_mut()
				.filter(|draft| !draft.saving && !draft.loading)
			{
				draft.set_all_day_mode(mode);
			}
			Task::none()
		}
		EventEditMessage::EventEditEndChanged(text) => {
			if let Some(draft) = state.calendar.edit_draft.as_mut() {
				draft.set_end_text(text);
				draft.all_day = false;
			}
			Task::none()
		}
		EventEditMessage::EventEditLengthChanged(minutes) => {
			if let Some(draft) = state
				.calendar
				.edit_draft
				.as_mut()
				.filter(|draft| !draft.saving && !draft.loading)
			{
				draft.set_duration(minutes);
			}
			Task::none()
		}
		EventEditMessage::EventEditCalendarSelected(id) => {
			let allowed = state
				.calendar
				.edit_draft
				.as_ref()
				.filter(|draft| !draft.saving && !draft.loading)
				.and_then(|_| edited_event(state))
				.is_some_and(|event| {
					state
						.calendar
						.move_targets(event, &state.config.calendar)
						.iter()
						.any(|calendar| calendar.id == id)
				});
			if let Some(draft) = state.calendar.edit_draft.as_mut() {
				draft.calendar_dropdown_open = false;
				if allowed {
					draft.calendar_id = id;
				}
			}
			Task::none()
		}
		EventEditMessage::EventEditCalendarDropdownToggled => {
			if let Some(draft) = state.calendar.edit_draft.as_mut() {
				draft.calendar_dropdown_open = !draft.calendar_dropdown_open;
			}
			Task::none()
		}
		EventEditMessage::EventEditCancelled => {
			state.calendar.edit_draft = None;
			Task::none()
		}
		EventEditMessage::EventEditDeleteMenuToggled => {
			if let Some(draft) = &mut state.calendar.edit_draft {
				draft.delete_menu_open = !draft.delete_menu_open;
				draft.save_menu_open = false;
			}
			Task::none()
		}
		EventEditMessage::EventEditSaveMenuToggled => {
			if let Some(draft) = &mut state.calendar.edit_draft {
				draft.save_menu_open = !draft.save_menu_open;
				draft.delete_menu_open = false;
			}
			Task::none()
		}

		request @ (EventEditMessage::EventEditSaveRequested
		| EventEditMessage::EventEditSaveScoped(_)) => {
			let scope = match request {
				EventEditMessage::EventEditSaveScoped(scope) => scope,
				_ => calendar::SaveScope::Current,
			};
			if let Some(draft) = &mut state.calendar.edit_draft {
				draft.save_menu_open = false;
				draft.delete_menu_open = false;
				draft.meeting.add_typed_address();
				if let Err(error) = draft.ensure_pair_key() {
					state.calendar.error = Some(error);
					return Task::none();
				}
			}
			let Some(draft) = state.calendar.edit_draft.clone() else {
				return Task::none();
			};

			if draft.loading || draft.saving {
				return Task::none();
			}
			if let Err(error) = draft.validate() {
				state.calendar.error = Some(error);
				return Task::none();
			}

			if draft.id == crate::inbox::NEW_EVENT_ID {
				if draft.calendar_id.is_empty() {
					state.calendar.error =
						Some("Connect Google Calendar in Settings to add events".into());
					return Task::none();
				}
				state.calendar.error = None;
				if let Some(draft) = &mut state.calendar.edit_draft {
					draft.saving = true;
				}
				let settings = state.config.calendar.clone();
				let color = state.calendar.calendar_color(&draft.calendar_id);
				return blocking::run(move || {
					crate::inbox::creation::write_entry(
						&settings,
						draft,
						calendar::DraftKind::Event,
						None,
						color,
					)
				})
				.map(|result| {
					Message::EventEdit(EventEditMessage::EventEditCreated(result.map(Box::new)))
				});
			}

			if draft.id == crate::habits::NEW_HABIT_ID {
				if state.habits.busy {
					return Task::none();
				}
				let color_id = match calendar::colors::selection(&draft.color_input) {
					Ok(choice) => choice,
					Err(error) => {
						state.calendar.error = Some(error);
						return Task::none();
					}
				};
				let (habit_id, created) = crate::habits::habit_for_new_event(state, &draft.title);
				state.habits.busy = true;
				state.habits.writing.insert(habit_id.clone());
				state.calendar.error = None;
				let write = blocking::run(move || {
					calendar::create_habit(&draft, color_id.as_deref(), &habit_id)
				})
				.map(|result| Message::Habits(crate::habits::Action::Saved(result)));
				return Task::batch([created, write]);
			}

			let is_block = state
				.calendar
				.event(&draft.id)
				.is_some_and(|event| crate::timeblocking::is_block(event, &state.config.calendar));
			let description = if is_block {
				calendar::event_description(&draft.description)
			} else {
				draft.description.clone()
			};
			let Some(original) = state.calendar.event(&draft.id).cloned() else {
				return Task::none();
			};
			if let Err(error) = draft.deadline() {
				state.calendar.error = Some(error);
				return Task::none();
			}
			state.calendar.error = None;
			let local = save_local(state, &original, &draft, scope);
			if let Some(draft) = &mut state.calendar.edit_draft {
				draft.saving = true;
			}
			let partner = draft.partner_in(&original, &state.calendar.events).cloned();
			// A save that only connects notes leaves Google alone.
			let write = blocking::run(move || {
				calendar::all_day::save_scope(
					&original,
					partner.as_ref(),
					&draft,
					scope,
					&description,
				)
			})
			.map(|v0| Message::EventEdit(EventEditMessage::EventEditSaved(v0)));
			Task::batch([local, write])
		}
		EventEditMessage::EventEditCreated(Ok(event)) => {
			let new = state
				.calendar
				.edit_draft
				.as_ref()
				.filter(|draft| draft.id == crate::inbox::NEW_EVENT_ID);
			let zoom =
				new.is_some_and(|d| crate::inbox::creation::wants_zoom(&state.config.calendar, d));
			if new.is_some() {
				state.calendar.edit_draft = None;
			}
			if state.calendar.open_event.as_deref() == Some(crate::inbox::NEW_EVENT_ID) {
				state.calendar.open_event = None;
				state.calendar.detail_event = None;
			}
			if zoom {
				open_zoom_setup(state, &event.details.link);
			}
			state.calendar.add_event(*event);
			refresh_week_after_write(state)
		}
		EventEditMessage::EventEditCreated(Err(error)) => {
			if let Some(draft) = &mut state.calendar.edit_draft {
				draft.saving = false;
			}
			// The pane stays open so the half-filled event is not lost.
			log::warn!("could not create the event: {error}");
			state.calendar.error = Some(error);
			Task::none()
		}
		EventEditMessage::EventEditSaved(Ok(saved)) => {
			let hidden = state
				.calendar
				.edit_draft
				.as_ref()
				.filter(|draft| draft.saving)
				.and_then(|draft| {
					Some((
						state.calendar.event(&draft.id)?.clone(),
						draft.clone(),
						draft.hidden_today?,
					))
				});
			let mut visibility = Task::none();
			let close_hidden = hidden.as_ref().is_some_and(|(_, _, hide)| *hide);
			if let Some((mut event, draft, hide)) = hidden {
				state.config.calendar.set_event_hidden(&event, false);
				event.calendar_id = draft.calendar_id;
				event.title = draft.title;
				event.start = draft.start;
				event.all_day = draft.all_day;
				state.config.calendar.set_event_hidden(&event, hide);
				visibility = queue_save(state);
			}
			// Only the draft still marked as saving is the one Google just
			// wrote; another event may have been opened in the meantime.
			let mut moved = None;
			if let Some(draft) = &mut state.calendar.edit_draft {
				if draft.saving {
					moved = Some((draft.id.clone(), draft.calendar_id.clone()));
					draft.meeting.mark_saved();
					// Saved: what the event now has is shown from the event.
					draft.place = None;
					draft.habit_changed = false;
					draft.habit_id = None;
					draft.hidden_today = None;
				}
				draft.editing_title = false;
				draft.saving = false;
			}
			if let Some((id, calendar_id)) = moved {
				state.calendar.event_moved(&id, &calendar_id);
				if saved.zoom_needed {
					open_zoom_setup(state, &saved.link);
				}
			}
			if close_hidden {
				visibility = Task::batch([
					visibility,
					crate::timeblocking::close(state),
					dispatch(state, Message::Event(EventMessage::EventClosed)),
				]);
			}
			// Keep the inline draft as the user left it until the calendar
			// sync brings the saved event back, so fields do not flicker.
			if state.screen == Screen::Habits {
				Task::batch([
					visibility,
					Task::done(Message::Habits(crate::habits::Action::Refresh)),
					refresh_week_after_write(state),
				])
			} else {
				Task::batch([visibility, refresh_week_after_write(state)])
			}
		}
		EventEditMessage::EventEditSaved(Err(error)) => {
			if let Some(draft) = &mut state.calendar.edit_draft {
				draft.saving = false;
			}
			// The popup stays open so the half-filled edit is not lost.
			log::warn!("could not update the event: {error}");
			state.calendar.error = Some(error);
			Task::none()
		}
	}
}

/// What an event's editor holds besides the event's own fields, applied
/// with the save's scope: the notes connected there, and at once, before
/// Google's copy comes back, the place and habit it was given.
fn save_local(
	state: &mut State,
	original: &calendar::Event,
	draft: &calendar::EditDraft,
	scope: calendar::SaveScope,
) -> Task<Message> {
	let mut tasks = Vec::new();
	if let Some(target) = crate::notes::target_of(state, original) {
		tasks.push(crate::notes::apply_staged(
			state,
			&draft.notes,
			&target,
			scope.into(),
		));
	}
	if let Some(live) = &mut state.calendar.edit_draft {
		live.notes.clear();
	}
	if let Some(pick) = &draft.place {
		tasks.push(crate::travel::remember_event_place(
			state,
			&original.id,
			pick.id,
			&pick.location,
		));
	}
	if draft.habit_changed {
		crate::habits::habit_saved(state, original, draft.habit_id.clone(), scope);
	}
	Task::batch(tasks)
}

/// Zoom for Google Workspace only runs inside Google Calendar, so the user is
/// taken to the event there, signed in as the account that holds it.
pub(crate) fn open_zoom_setup(state: &mut State, link: &str) {
	let account = state
		.calendar
		.calendars
		.iter()
		.find(|calendar| calendar.primary && !calendar.is_task_list())
		.map(|calendar| calendar.id.as_str());
	let opened = calendar::meeting::zoom_setup_url(link, account)
		.ok_or_else(|| "Could not find this event on Google Calendar to add Zoom".to_owned())
		.and_then(|url| calendar::oauth::open_in_browser(&url));
	if let Err(error) = opened {
		state.calendar.error = Some(error);
	}
}
