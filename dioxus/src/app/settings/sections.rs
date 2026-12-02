//! Calendar ordering, task destinations and distraction habits share desktop's data.
use super::*;
use timeparagon_core::habits::store::Storage;

#[derive(Clone)]
enum Change {
	MoveSource(Vec<calendar::Calendar>, String, bool),
	Estimate(bool),
	Project(bool),
	Priority(bool),
	Destination(Destination, Option<String>),
}

#[derive(Clone, Copy)]
enum Destination {
	Backlog,
	Triaged,
	Inbox,
}

impl Destination {
	const ALL: [Self; 3] = [Self::Backlog, Self::Triaged, Self::Inbox];

	fn field(self) -> (&'static str, &'static str, &'static str) {
		match self {
			Self::Backlog => (
				"settings-backlog-list",
				"Google Tasks list for backlog tasks",
				CalendarSettings::DEFAULT_BACKLOG_LIST,
			),
			Self::Triaged => (
				"settings-triaged-list",
				"Google Tasks list for triaged tasks",
				CalendarSettings::DEFAULT_TRIAGED_LIST,
			),
			Self::Inbox => (
				"settings-inbox-list",
				"Google Tasks list for new tasks (the Inbox)",
				calendar::scheduled::DEFAULT_LIST,
			),
		}
	}

	fn value(self, settings: &CalendarSettings) -> &Option<String> {
		match self {
			Self::Backlog => &settings.backlog_list,
			Self::Triaged => &settings.triaged_list,
			Self::Inbox => &settings.inbox_list,
		}
	}
}

impl Change {
	fn save(self, path: &std::path::Path) -> Result<Config, String> {
		timeparagon_core::settings::update(path, |config: &mut Config| {
			let settings = &mut config.calendar;
			match self {
				Self::MoveSource(calendars, id, up) => {
					let mut ids: Vec<_> = calendar::display_sources(&calendars, settings)
						.into_iter()
						.map(|source| source.id)
						.collect();
					if let Some(index) = ids.iter().position(|source| source == &id) {
						let next = if up {
							index.checked_sub(1)
						} else {
							index.checked_add(1).filter(|next| *next < ids.len())
						};
						if let Some(next) = next {
							ids.swap(index, next);
							// Preserve positions for sources temporarily absent from Google.
							for saved in &settings.source_order {
								if !ids.contains(saved) {
									ids.push(saved.clone());
								}
							}
							settings.source_order = ids;
						}
					}
				}
				Self::Estimate(value) => settings.triage.estimate = value,
				Self::Project(value) => settings.triage.project = value,
				Self::Priority(value) => settings.triage.priority = value,
				Self::Destination(destination, value) => match destination {
					Destination::Backlog => settings.backlog_list = value,
					Destination::Triaged => settings.triaged_list = value,
					Destination::Inbox => settings.inbox_list = value,
				},
			}
			config.clone()
		})
		.map_err(|error| format!("Could not save settings: {error}"))
	}
}

fn use_save(mut config: Signal<Config>) -> (Callback<Change>, Signal<Option<String>>) {
	let mut error = use_signal(|| None);
	let save = use_callback(move |change: Change| {
		let result = timeparagon_core::task_db::path()
			.ok_or_else(|| "Cannot locate the settings database".to_owned())
			.and_then(|path| change.save(&path));
		match result {
			Ok(saved) => {
				config.set(saved);
				error.set(None);
			}
			Err(message) => error.set(Some(message)),
		}
	});
	(save, error)
}

#[component]
pub(super) fn CalendarOrder(config: Signal<Config>, calendars: Vec<calendar::Calendar>) -> Element {
	let (save, error) = use_save(config);
	let sources = calendar::display_sources(&calendars, &config.read().calendar);
	let count = sources.len();
	rsx! {
		section { class: "settings-section", aria_label: "Calendar view order",
			h3 { class: "settings-heading", "Calendar view order" }
			p { class: "hint", "Top to bottom sets left to right when events overlap. App-managed task lists are omitted." }
			for (index, source) in sources.into_iter().enumerate() {
				div { class: "settings-field", key: "{source.id}",
					span { "{source.name}" }
					div { class: "state-actions",
						button { class: "btn", r#type: "button", disabled: index == 0,
							aria_label: "Move {source.name} up",
							onclick: {
								let id = source.id.clone(); let calendars = calendars.clone();
								move |_| save.call(Change::MoveSource(calendars.clone(), id.clone(), true))
							}, "Up"
						}
						button { class: "btn", r#type: "button", disabled: index + 1 == count,
							aria_label: "Move {source.name} down",
							onclick: {
								let id = source.id.clone(); let calendars = calendars.clone();
								move |_| save.call(Change::MoveSource(calendars.clone(), id.clone(), false))
							}, "Down"
						}
					}
				}
			}
			if let Some(message) = error() { p { class: "error-text", role: "alert", "{message}" } }
		}
	}
}

// Keep the named default available even before Google has created that list.
fn task_list_options(
	calendars: &[calendar::Calendar],
	default: &str,
	configured: &Option<String>,
) -> (Vec<(String, String)>, String) {
	let lists: Vec<_> = calendars
		.iter()
		.filter(|source| source.is_task_list())
		.collect();
	let selected = configured
		.as_ref()
		.filter(|id| {
			!lists
				.iter()
				.any(|list| &list.id == *id && list.name == default)
		})
		.cloned()
		.unwrap_or_default();
	let mut options = vec![(String::new(), default.to_owned())];
	options.extend(
		lists
			.into_iter()
			.filter(|list| list.name != default)
			.map(|list| (list.id.clone(), list.name.clone())),
	);
	if !selected.is_empty() && !options.iter().any(|(id, _)| id == &selected) {
		options.push((selected.clone(), "Saved task list (unavailable)".to_owned()));
	}
	(options, selected)
}

#[component]
pub(super) fn Tasks(config: Signal<Config>, calendars: Vec<calendar::Calendar>) -> Element {
	let (save, error) = use_save(config);
	let settings = config.read();
	let triage = &settings.calendar.triage;
	rsx! {
		section { class: "settings-section", aria_label: "Tasks",
			h3 { class: "settings-heading", "Tasks" }
			p { class: "hint", "A task cannot leave the Inbox until every required field is filled in." }
			for (label, checked, change) in [
				("Require an estimated time", triage.estimate, Change::Estimate as fn(bool) -> Change),
				("Require a project", triage.project, Change::Project as fn(bool) -> Change),
				("Require a priority", triage.priority, Change::Priority as fn(bool) -> Change),
			] {
				label { class: "settings-field", key: "{label}",
					span { "{label}" }
					input { r#type: "checkbox", checked, onchange: move |event| save.call(change(event.checked())) }
				}
			}
			h4 { class: "settings-subheading", "Google Tasks" }
			for destination in Destination::ALL {
				{
					let (id, label, default) = destination.field();
					let (options, selected) = task_list_options(&calendars, default, destination.value(&settings.calendar));
					rsx! {
						div { class: "settings-field", key: "{id}",
							label { r#for: id, "{label}" }
							select { id, class: "client-input", value: selected.clone(),
								onchange: move |event: FormEvent| { let value = event.value(); save.call(Change::Destination(destination, (!value.is_empty()).then_some(value))); },
								for (value, name) in options {
									option { key: "{value}", value: value.clone(), selected: value == selected, "{name}" }
								}
							}
						}
					}
				}
			}
			if let Some(message) = error() { p { class: "error-text", role: "alert", "{message}" } }
		}
	}
}

fn set_distraction(
	path: Option<std::path::PathBuf>,
	id: &str,
	value: bool,
) -> Result<timeparagon_core::habits::Library, String> {
	let (storage, mut library) = Storage::load(path)?;
	let habit = library
		.habits
		.iter_mut()
		.find(|habit| habit.id == id)
		.ok_or("This habit no longer exists")?;
	habit.distraction = value;
	storage.save(&library)?;
	Ok(library)
}

#[component]
pub(super) fn DistractionHabits() -> Element {
	let SyncState {
		mut habit_names, ..
	} = use_context::<SyncState>();
	let mut error = use_signal(|| None::<String>);
	let update = use_callback(move |(id, value): (String, bool)| {
		match set_distraction(timeparagon_core::task_db::path(), &id, value) {
			Ok(library) => {
				habit_names.set(library);
				error.set(None);
			}
			Err(message) => error.set(Some(message)),
		}
	});
	let library = habit_names.read();
	let chosen = library.distraction_habits();
	let available: Vec<_> = library
		.habits
		.iter()
		.filter(|habit| !habit.distraction && !habit.archived)
		.collect();
	rsx! {
		section { class: "settings-section", aria_label: "Distraction habits",
			h3 { class: "settings-heading", "Distraction habits" }
			p { class: "hint", "\"I got distracted\" in a time block asks which of these it was, then records it on that habit." }
			for habit in chosen.iter() {
				div { class: "settings-field", key: "{habit.id}",
					span { "{habit.name}" }
					button { class: "btn", r#type: "button", aria_label: "Remove {habit.name} from distraction habits",
						onclick: { let id = habit.id.clone(); move |_| update.call((id.clone(), false)) }, "Remove"
					}
				}
			}
			if !available.is_empty() {
				label { r#for: "settings-add-distraction", "Add a habit" }
				select { id: "settings-add-distraction", class: "client-input", value: "",
					onchange: move |event: FormEvent| { let id = event.value(); if !id.is_empty() { update.call((id, true)); } },
					option { value: "", selected: true, disabled: true, "Add a habit" }
					for habit in available { option { key: "{habit.id}", value: "{habit.id}", "{habit.name}" } }
				}
			} else if chosen.is_empty() {
				p { class: "hint", "Create a habit on the Habits page to add it here." }
			}
			if let Some(message) = error() { p { class: "error-text", role: "alert", "{message}" } }
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn ordering_and_task_changes_survive_reopening_without_resetting_preferences() {
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("settings.sqlite3");
		let mut config = Config::default();
		config.calendar.client_id = "keep-client".into();
		config.calendar.source_order = vec!["temporarily-unavailable".into()];
		timeparagon_core::settings::update(&path, |saved: &mut Config| *saved = config).unwrap();
		let calendars = calendar::sample_snapshot().calendars;
		let sources = calendar::display_sources(&calendars, &Config::default().calendar);
		let first = sources[0].id.clone();
		Change::MoveSource(calendars.clone(), first.clone(), false)
			.save(&path)
			.unwrap();
		Change::Estimate(false).save(&path).unwrap();
		Change::Project(false).save(&path).unwrap();
		Change::Priority(false).save(&path).unwrap();
		for destination in Destination::ALL {
			let saved = Change::Destination(destination, Some("tasks:custom".into()))
				.save(&path)
				.unwrap();
			assert_eq!(
				destination.value(&saved.calendar).as_deref(),
				Some("tasks:custom")
			);
		}
		let saved = timeparagon_core::settings::load::<Config>(&path, |_| {})
			.unwrap()
			.value;
		assert_eq!(saved.calendar.client_id, "keep-client");
		assert_eq!(saved.calendar.source_order[1], first);
		assert_eq!(
			saved.calendar.source_order.last().unwrap(),
			"temporarily-unavailable"
		);
		assert!(!saved.calendar.triage.estimate);
		assert!(!saved.calendar.triage.project);
		assert!(!saved.calendar.triage.priority);
		let saved = Change::MoveSource(calendars, first.clone(), true)
			.save(&path)
			.unwrap();
		assert_eq!(saved.calendar.source_order[0], first);
		for destination in Destination::ALL {
			let saved = Change::Destination(destination, None).save(&path).unwrap();
			assert_eq!(*destination.value(&saved.calendar), None);
		}
	}

	#[test]
	fn distraction_selection_preserves_other_habits_and_can_be_removed() {
		use timeparagon_core::habits::{Habit, Library};
		let directory = tempfile::tempdir().unwrap();
		let path = directory.path().join("habits.sqlite3");
		let (storage, _) = Storage::load(Some(path.clone())).unwrap();
		let mut library = Library::default();
		library.habits.push(Habit::new("phone", "Phone"));
		library.habits.push(Habit::new("walk", "Walk"));
		storage.save(&library).unwrap();
		set_distraction(Some(path.clone()), "phone", true).unwrap();
		let (_, saved) = Storage::load(Some(path.clone())).unwrap();
		assert_eq!(saved.distraction_habits()[0].id, "phone");
		assert_eq!(saved.habits[1], library.habits[1]);
		set_distraction(Some(path.clone()), "phone", false).unwrap();
		assert!(
			Storage::load(Some(path))
				.unwrap()
				.1
				.distraction_habits()
				.is_empty()
		);
		assert!(set_distraction(None, "phone", true).is_err());
	}

	#[test]
	fn task_destinations_keep_defaults_and_unavailable_selections() {
		let mut list = calendar::sample_snapshot().calendars[0].clone();
		list.id = "tasks:backlog".into();
		list.name = "Backlog".into();
		let (options, selected) =
			task_list_options(&[list], "Backlog", &Some("tasks:backlog".into()));
		assert_eq!(options, vec![(String::new(), "Backlog".into())]);
		assert!(selected.is_empty());
		let (options, selected) = task_list_options(&[], "Inbox", &Some("tasks:missing".into()));
		assert_eq!(selected, "tasks:missing");
		assert_eq!(options[1].0, selected);
	}
}
