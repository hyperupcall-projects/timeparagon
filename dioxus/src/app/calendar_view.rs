//! The calendar scope: cache selection, day models and independently rendered surfaces.
use super::authentication::CalendarUnavailable;
use super::calendar_state::{CalendarEffects, DayData, use_day_data};
use super::*;
use timeparagon_core::footer;
use timeparagon_core::more_menu::Shape;

#[component]
pub(super) fn Workspace() -> Element {
	let data = use_day_data();
	use_context_provider(|| data);
	warnings::Issues::provide();
	rsx! {
		navigation::SelectionLifetime {}
		IssueTracker {}
		CalendarEffects {}
		sleep_controls::SleepStatus {}
		PageContent {}
		PanelFooter {}
		sheets::CalendarSheets {}
		sheets::AuxiliarySheets {}
		sheets::LogSheet { Warnings {} }
		sheets::ViewSheet {}
	}
}

#[component]
pub(super) fn PageContent() -> Element {
	let Navigation { page, .. } = use_context::<Navigation>();
	rsx! {
		if page() == Page::Settings {
			settings::SettingsPage {}
		} else if page() == Page::Life {
			LifePage {}
		} else {
			DayScreen {}
		}
	}
}

/// The synced Life areas and their goals, in the order they appear on desktop.
#[component]
fn LifePage() -> Element {
	let Session { config, .. } = use_context::<Session>();
	let config = config.read();
	rsx! {
		main { class: "life-page",
			h1 { class: "life-page-title", "Life" }
			div { class: "life-areas",
				for area in &config.projects.areas {
					section { class: "life-area", key: "{area.id}",
						h2 { "{area.name}" }
						if !area.summary.is_empty() {
							p { "{area.summary}" }
						}
						if !area.goals.is_empty() {
							ul {
								for goal in &area.goals {
									li { key: "{goal.id}", "{goal.name}" }
								}
							}
						}
					}
				}
			}
		}
	}
}

#[component]
pub(super) fn HeaderActions() -> Element {
	let Session { mut revision, .. } = use_context::<Session>();
	let Panels {
		mut show_actions,
		mut view_sheet,
		..
	} = use_context::<Panels>();
	let Selection { search_state, .. } = use_context::<Selection>();
	let Auth { signed_in, .. } = use_context::<Auth>();
	let DayData {
		snapshot: snapshot_memo,
		loaded: data,
		..
	} = use_context::<DayData>();
	let begin_alarm = navigation::use_begin_alarm();
	let pending = matches!(*data.state().read(), UseResourceState::Pending);
	let searching = search_state.read().is_modified();
	// View (Calendars and Filter) and Actions, beside the picker.
	let view_lit = view_sheet().is_some() || searching;
	let can_place_alarm = snapshot_memo.read().is_some();

	rsx! {
		button {
			class: if view_lit { "btn primary" } else { "btn" },
			aria_expanded: view_sheet().is_some().to_string(),
			onclick: move |_| {
				show_actions.set(false);
				view_sheet.set(Some(ViewTab::Calendars));
			},
			"View"
		}
		div { class: "month-anchor",
			button {
				class: if show_actions() { "btn primary" } else { "btn" },
				aria_expanded: show_actions().to_string(),
				onclick: move |_| show_actions.set(!show_actions()),
				"Actions"
			}
			if show_actions() {
				div { class: "month-dismiss", onclick: move |_| show_actions.set(false) }
				div { class: "actions-menu", role: "menu", aria_label: "Actions",
					button {
						class: "btn",
						disabled: pending || !signed_in(),
						onclick: move |_| {
							show_actions.set(false);
							revision.set(revision() + 1);
						},
						if pending { "Syncing…" } else { "Sync now" }
					}
					button { class: "btn", disabled: !can_place_alarm,
						onclick: move |_| begin_alarm.call(()), "Set alarm"
					}
				}
			}
		}
	}
}

#[component]
pub(super) fn DayHeader() -> Element {
	let Session { config, .. } = use_context::<Session>();
	let Navigation {
		current_day,
		page,
		month_open,
		month_shown,
		scrolled,
		follow_today,
		pending_open,
		..
	} = use_context::<Navigation>();
	let Selection { selected_block, .. } = use_context::<Selection>();
	let day_nav = DayNav {
		current_day,
		selected_block,
		scrolled,
		follow_today,
		pending_open,
	};
	let settings = config.read().calendar.clone();
	let selected_day = current_day();
	let today = day::today(&settings);
	// The day's picker is labelled with the day in view, and is the way to
	// move between days.
	// Tasks keeps the grid beside its lists where there is room.
	let day_header_class = if page() == Page::Tasks {
		"wide-only"
	} else {
		""
	};

	rsx! {
		div { class: "day-header {day_header_class}",
			div { class: "day-controls",
				{month_picker(
					calendar::weekday_month_day_label(selected_day),
					selected_day,
					Vec::new(),
					selected_day == today,
					today,
					settings.first_day_of_week,
					month_open,
					month_shown,
					Pick::Day(day_nav),
				)}
				{day_steps(selected_day, today, day_nav)}
				HeaderActions {}
			}
		}
	}
}
#[component]
pub(super) fn DayBody() -> Element {
	let Session {
		config,
		mut revision,
		..
	} = use_context::<Session>();
	let Navigation { page, task_tab, .. } = use_context::<Navigation>();
	let Panels {
		show_create,
		create_capture,
		..
	} = use_context::<Panels>();
	let Selection {
		selected_block,
		editing,
		search_state,
		calendar_zoom,
		..
	} = use_context::<Selection>();
	let Auth { signed_in, .. } = use_context::<Auth>();
	let DayData {
		snapshot: snapshot_memo,
		display,
		loaded: data,
		..
	} = use_context::<DayData>();
	let settings = config.read().calendar.clone();
	let notes_store = use_context::<notes::NotesStore>();
	let habits::EventNames(habit_names) = use_context();
	let snapshot = snapshot_memo();
	let (model, travel) = display();
	let time_format = config.read().appearance.time_format;
	let pending = matches!(*data.state().read(), UseResourceState::Pending);
	let fetch_error = data
		.read()
		.as_ref()
		.and_then(|result| result.as_ref().err())
		.cloned();

	let SleepControl {
		sleep_busy,
		press_sleep,
		..
	} = use_context::<SleepControl>();
	let sleep_timer = SleepTimer {
		busy: sleep_busy(),
		press: press_sleep,
	};
	match &model {
		Some(model) => {
			// Tasks shows its list, with the grid beside it on wide windows.
			let lists = (page() == Page::Tasks)
				.then_some(snapshot.as_ref())
				.flatten()
				.map(|snapshot| {
					task_list(
						task_tab(),
						snapshot,
						config,
						signed_in(),
						revision,
						editing,
						show_create,
						create_capture,
					)
				});
			let view = if lists.is_some() { "tasks" } else { "calendar" };
			rsx! {
				div { class: "day-body", "data-view": view,
					if let Some(lists) = lists {
						aside { id: "tasks-pane", class: "sidebar", aria_label: "Tasks",
							div { class: "sidebar-scroll", {lists} }
						}
					}
					{timeline(model, &travel, &settings, crate::Marks { notes: &notes_store.library.read(), habits: &habit_names.read(), travel: &config.read().travel }, time_format, selected_block, editing, sleep_timer, calendar_zoom(), &search_state.read())}
					if let Some(snapshot) = &snapshot {
						calendar_gestures::Gestures {
							context: EditContext::new(&config.read(), snapshot),
							zoom: calendar_zoom,
							on_saved: move |_| revision.set(revision() + 1),
						}
					}
				}
			}
		}
		None => rsx! { CalendarUnavailable { pending, fetch_error } },
	}
}
/// Follows the calendar's failures and notices for the footer and the log.
#[component]
fn IssueTracker() -> Element {
	let Auth { connect_error, .. } = use_context::<Auth>();
	let DayData {
		snapshot: snapshot_memo,
		loaded: data,
		..
	} = use_context::<DayData>();
	let fetch_error = data
		.read()
		.as_ref()
		.and_then(|result| result.as_ref().err())
		.cloned();
	let notice = snapshot_memo
		.read()
		.as_ref()
		.and_then(|snapshot| snapshot.notice.clone());
	rsx! {
		warnings::IssueTracker {
			sync_error: fetch_error,
			connect_error: connect_error(),
			notice,
		}
	}
}

/// The failures and notices at the top of the log, with their remedies.
#[component]
fn Warnings() -> Element {
	let Session {
		config,
		mut revision,
		..
	} = use_context::<Session>();
	let Auth {
		connect_google,
		connecting,
		..
	} = use_context::<Auth>();
	let DayData { loaded: data, .. } = use_context::<DayData>();
	let pending = matches!(*data.state().read(), UseResourceState::Pending);
	rsx! {
		warnings::IssueList {
			pending,
			connecting: connecting(),
			on_retry: move |_| revision.set(revision() + 1),
			on_connect: move |_| connect_google.call(config.read().calendar.clone()),
		}
	}
}
#[component]
pub(super) fn DayScreen() -> Element {
	let Session {
		config, revision, ..
	} = use_context::<Session>();
	let Navigation {
		current_day,
		page,
		plan_view,
		plan_anchor,
		scrolled,
		follow_today,
		mut pending_open,
		..
	} = use_context::<Navigation>();
	let Panels {
		mut agenda_filter,
		mut show_create,
		mut create_capture,
		mut show_agenda,
		mut create_range,
		..
	} = use_context::<Panels>();
	let Selection {
		mut selected_block,
		mut editing,
		mut draft_range,
		search_state,
		calendar_zoom,
		..
	} = use_context::<Selection>();
	let Auth { signed_in, .. } = use_context::<Auth>();
	let DayData {
		snapshot: snapshot_memo,
		..
	} = use_context::<DayData>();
	let day_nav = DayNav {
		current_day,
		selected_block,
		scrolled,
		follow_today,
		pending_open,
	};
	let settings = config.read().calendar.clone();
	let today = day::today(&settings);
	let snapshot = snapshot_memo();
	let time_format = config.read().appearance.time_format;
	let range_page = (page() == Page::Plan).then(|| {
		rsx! {
			schedule::Planner {
				config,
				zoom: calendar_zoom,
				settings: settings.clone(),
				view: plan_view,
				anchor: plan_anchor,
				today,
				revision,
				time_format,
				search: search_state.read().clone(),
				header_actions: rsx! { HeaderActions {} },
				on_day: move |day| day_nav.go_to(day, day == day::today(&config.peek().calendar)),
				on_block: move |event: Event| {
					let day = day::event_day(&event, &config.peek().calendar);
					day_nav.go_to(day, day == day::today(&config.peek().calendar));
					selected_block.set(Some(event.id));
				},
				on_open: move |event: Event| {
					let day = day::event_day(&event, &config.peek().calendar);
					day_nav.go_to(day, day == day::today(&config.peek().calendar));
					pending_open.set(Some(event.id));
				},
			}
		}
	});
	rsx! {
			if page() == Page::Habits {
				habits::HabitsScreen {
					today,
					time_format,
					settings: settings.clone(),
					signed_in: signed_in(),
					revision,
					day_events: snapshot.as_ref().map(|snapshot| snapshot.events.clone()).unwrap_or_default(),
					on_open_event: move |event| editing.set(Some(event)),
					on_show_calendar: move |filter| {
						agenda_filter.set(Some(filter));
						show_agenda.set(true);
					},
				}
			} else if let Some(range_page) = range_page {
				{range_page}
			} else {
				DayHeader {}
				DayBody {}
			}
			alarms::PlacementControls { config }
			calendar_gestures::RangeControls {
				on_confirm: move |range| {
					create_capture.set(crate::ai_input::Capture::Manual);
					create_range.set(Some(range));
					draft_range.set(None);
					show_create.set(true);
				},
			}
	}
}

/// What the background work says at the foot of every page. Saving and
/// loading briefly replace Logs, then the warning or error waiting in the
/// log, or Logs itself, comes back.
fn activity_label(sending: usize, loading: bool, issue: Option<String>) -> String {
	if sending > 0 {
		"Saving...".to_owned()
	} else if loading {
		"Loading...".to_owned()
	} else if let Some(issue) = issue {
		format!("⚠ {issue}")
	} else {
		"Logs".to_owned()
	}
}

/// Logs is tinted when a failed line newer than `seen` is waiting and the
/// log itself is closed.
fn logs_tinted(open: bool, log: &[calendar::operations::LogEntry], seen: u64) -> bool {
	!open
		&& log
			.iter()
			.any(|entry| entry.failed && entry.sequence > seen)
}

/// While the log is open, the newest failure in it has been looked at.
fn failure_seen(open: bool, log: &[calendar::operations::LogEntry], seen: u64) -> Option<u64> {
	if !open {
		return None;
	}
	let latest = log
		.iter()
		.filter(|entry| entry.failed)
		.map(|entry| entry.sequence)
		.max()
		.unwrap_or(0);
	(latest > seen).then_some(latest)
}

fn activity_class(busy: bool, attention: bool, unseen_error: bool) -> &'static str {
	match (busy, attention, unseen_error) {
		(true, _, true) => "panel-activity busy error",
		(true, _, false) => "panel-activity busy",
		(false, true, true) => "panel-activity attention error",
		(false, true, false) => "panel-activity attention",
		(false, false, true) => "panel-activity error",
		(false, false, false) => "panel-activity",
	}
}

/// The foot of every page, as on the desktop: what is happening in the
/// background, or Logs when nothing is, which opens the log either way, and
/// the two New buttons, a picture for multimedia entry and a hand for manual
/// entry. The picture opens a list of the ways to add, rising from the
/// footer, and the sheet opens on the one chosen. Choosing a time or an
/// alarm's minute brings a bar of its own, which takes the footer's place.
#[component]
pub(super) fn PanelFooter() -> Element {
	let SyncState {
		google_sending,
		google_log,
		mut seen_log_failure,
		..
	} = use_context::<SyncState>();
	let Panels {
		show_create,
		create_capture,
		mut show_log,
		..
	} = use_context::<Panels>();
	let Selection {
		alarm_placement,
		draft_range,
		..
	} = use_context::<Selection>();
	let DayData {
		snapshot: snapshot_memo,
		loaded: data,
		..
	} = use_context::<DayData>();
	let mut new_menu = use_signal(|| false);
	// Opening the log, from this button or from More, clears the tint. A
	// failure that arrives while the log is already open is on show, so it
	// does not tint the button after the log closes.
	use_effect(move || {
		if let Some(seen) = failure_seen(show_log(), &google_log(), seen_log_failure()) {
			seen_log_failure.set(seen);
		}
	});
	if alarm_placement().is_some() || draft_range().is_some() {
		return rsx! {};
	}
	let loading = matches!(*data.state().read(), UseResourceState::Pending);
	let sending = google_sending();
	let issue = use_context::<warnings::Issues>().summary();
	let attention = issue.is_some();
	let label = activity_label(sending, loading, issue);
	let busy = sending > 0 || loading;
	let unseen_error = logs_tinted(show_log(), &google_log(), seen_log_failure());
	let can_create = snapshot_memo.read().is_some();

	let mut media_capture = create_capture;
	let mut media_create = show_create;
	let mut manual_capture = create_capture;
	let mut manual_create = show_create;
	let menu_open = new_menu() && can_create;
	rsx! {
		footer {
			id: "panel-footer",
			class: if menu_open { "panel-footer menu-open" } else { "panel-footer" },
			button {
				class: "{activity_class(busy, attention, unseen_error)}",
				title: footer::LOGS_TIP,
				aria_label: "{label}. {footer::LOGS_TIP}",
				onclick: move |_| show_log.set(true),
				{footer_picture("logs", footer::LOGS)}
				span { "{label}" }
			}
			button {
				class: "panel-add",
				title: footer::MULTIMEDIA_TIP,
				aria_label: "New multimedia entry",
				aria_haspopup: "menu",
				aria_expanded: menu_open.to_string(),
				disabled: !can_create,
				onclick: move |_| new_menu.set(!new_menu()),
				{footer_picture("multimedia", footer::MULTIMEDIA)}
				span { {footer::NEW_LABEL} }
			}
			button {
				class: "panel-add",
				title: footer::MANUAL_TIP,
				aria_label: "New manual entry",
				disabled: !can_create,
				onclick: move |_| {
					manual_capture.set(crate::ai_input::Capture::Manual);
					manual_create.set(true);
				},
				{footer_picture("manual", footer::MANUAL)}
				span { {footer::NEW_LABEL} }
			}
			if menu_open {
				NewMenu {
					on_choose: move |capture| {
						new_menu.set(false);
						media_capture.set(capture);
						media_create.set(true);
					},
					on_close: move |()| new_menu.set(false),
				}
			}
		}
	}
}

/// The list the multimedia New button opens, over the middle of the footer:
/// each way to take an item in from voice, text or a picture.
#[component]
fn NewMenu(
	on_choose: EventHandler<crate::ai_input::Capture>,
	on_close: EventHandler<()>,
) -> Element {
	rsx! {
		div { class: "menu-dismiss", onclick: move |_| on_close.call(()) }
		div { class: "new-menu", role: "menu", aria_label: footer::MULTIMEDIA_TIP,
			for option in crate::ai_input::Capture::MULTIMEDIA {
				button {
					key: "{option.label()}",
					class: "capture-option",
					r#type: "button",
					role: "menuitem",
					onclick: move |_| on_choose.call(option),
					span { class: "capture-icon-slot", {option.icon()} }
					"{option.label()}"
				}
			}
		}
	}
}

/// One of the footer's pictures, in the ink its `kind` picks out in the
/// stylesheet. The hand is filled in, the way an emoji's is.
fn footer_picture(kind: &'static str, picture: &'static [Shape]) -> Element {
	let palm = (kind == "manual").then(|| {
		let points = footer::outline(footer::MANUAL_PALM).into_iter().enumerate();
		let mut d: String = points
			.map(|(index, (x, y))| format!("{}{x} {y} ", if index == 0 { "M" } else { "L" }))
			.collect();
		d.push('Z');
		d
	});
	rsx! {
		svg {
			class: "panel-footer-icon {kind}", width: "20", height: "20", view_box: "0 0 24 24",
			fill: "none", stroke: "currentColor", stroke_width: "2",
			stroke_linecap: "round", stroke_linejoin: "round",
			"aria-hidden": "true", "focusable": "false",
			if let Some(d) = palm {
				path { class: "panel-footer-fill", d, stroke: "none" }
			}
			for shape in picture {
				path { d: crate::more::svg_path(*shape) }
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::activity_label;
	use crate::ai_input::Capture;
	use dioxus::prelude::*;
	use std::{cell::Cell, rc::Rc};
	use timeparagon_core::calendar::operations::LogEntry;

	/// What the New list was last told: a way to add, or to close.
	type Outcome = Rc<Cell<Option<Option<Capture>>>>;

	fn new_menu(outcome: Outcome) -> Element {
		let chosen = outcome.clone();
		rsx! {
			super::NewMenu {
				on_choose: move |capture| chosen.set(Some(Some(capture))),
				on_close: move |()| outcome.set(Some(None)),
			}
		}
	}

	#[test]
	fn the_new_list_offers_each_way_to_add_and_reports_the_one_tapped() {
		use dioxus::core::Mutation;
		use dioxus::html::{
			PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData,
			set_event_converter,
		};
		use std::any::Any;

		let mut dom = VirtualDom::new_with_props(new_menu, Outcome::default());
		dom.rebuild_in_place();
		let html = dioxus_ssr::render(&dom);
		let mut from = 0;
		for capture in Capture::MULTIMEDIA {
			let at = html[from..].find(capture.label()).expect(capture.label());
			from += at;
		}

		// Tap each listener in turn, without leaning on the renderer's order.
		set_event_converter(Box::new(SerializedHtmlEventConverter));
		let mut outcomes = Vec::new();
		for index in 0.. {
			let outcome = Outcome::default();
			let mut dom = VirtualDom::new_with_props(new_menu, outcome.clone());
			let clicks: Vec<_> = dom
				.rebuild_to_vec()
				.edits
				.into_iter()
				.filter_map(|edit| match edit {
					Mutation::NewEventListener { name, id } if name == "click" => Some(id),
					_ => None,
				})
				.collect();
			let Some(&target) = clicks.get(index) else {
				break;
			};
			let event = dioxus::core::Event::new(
				Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default()))
					as Rc<dyn Any>,
				true,
			);
			dom.runtime().handle_event("click", event, target);
			outcomes.push(outcome.get().expect("every tap answers"));
		}
		assert_eq!(outcomes.len(), Capture::MULTIMEDIA.len() + 1);
		assert!(outcomes.contains(&None), "tapping outside closes the list");
		for capture in Capture::MULTIMEDIA {
			assert!(outcomes.contains(&Some(capture)), "{capture:?}");
		}
	}

	#[test]
	fn the_footer_says_logs_unless_work_is_under_way() {
		assert_eq!(activity_label(0, false, None), "Logs");
		assert_eq!(activity_label(0, true, None), "Loading...");
		assert_eq!(activity_label(2, true, None), "Saving...");
	}

	#[test]
	fn the_footer_points_at_waiting_issues_when_idle() {
		let issue = || Some("Sync failed".to_owned());
		assert_eq!(activity_label(0, false, issue()), "⚠ Sync failed");
		assert_eq!(activity_label(0, true, issue()), "Loading...");
	}

	fn failed(sequence: u64) -> LogEntry {
		LogEntry {
			sequence,
			at: chrono::Local::now(),
			text: "Save refused".into(),
			failed: true,
		}
	}

	#[test]
	fn a_failed_log_line_tints_logs_until_the_log_is_opened() {
		let log = vec![failed(3)];
		assert!(super::logs_tinted(false, &log, 0));
		assert!(!super::logs_tinted(true, &log, 0));
		assert_eq!(super::failure_seen(false, &log, 0), None);
		assert_eq!(super::failure_seen(true, &log, 0), Some(3));
		assert!(!super::logs_tinted(false, &log, 3));
		assert_eq!(super::failure_seen(true, &log, 3), None);

		let later = vec![failed(3), failed(4)];
		assert!(super::logs_tinted(false, &later, 3));
		assert_eq!(super::failure_seen(true, &later, 3), Some(4));
		assert_eq!(
			super::activity_class(false, false, true),
			"panel-activity error"
		);
		assert_eq!(super::activity_class(false, false, false), "panel-activity");
	}
}
