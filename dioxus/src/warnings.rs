//! Calendar failures and notices stay out of the day grid, listed in the log.
use chrono::{DateTime, Local};
use dioxus::prelude::*;

#[derive(Clone, PartialEq)]
struct Issue {
	title: &'static str,
	message: String,
}

#[derive(Default)]
struct State {
	current: Vec<Issue>,
	dismissed: Vec<Issue>,
	first_seen: Vec<(Issue, DateTime<Local>)>,
}

impl State {
	fn visible(&self) -> Vec<Issue> {
		self.current
			.iter()
			.filter(|issue| !self.dismissed.contains(issue))
			.cloned()
			.collect()
	}

	fn dismiss(&mut self, issue: Issue) {
		self.dismissed.push(issue);
	}

	fn reconcile(&mut self, issues: Vec<Issue>) {
		self.reconcile_at(issues, Local::now());
	}

	fn reconcile_at(&mut self, issues: Vec<Issue>, now: DateTime<Local>) {
		self.first_seen.retain(|(issue, _)| issues.contains(issue));
		for issue in &issues {
			if self.observed_at(issue).is_none() {
				self.first_seen.push((issue.clone(), now));
			}
		}
		self.dismissed.retain(|issue| issues.contains(issue));
		self.current = issues;
	}

	fn observed_at(&self, issue: &Issue) -> Option<DateTime<Local>> {
		self.first_seen
			.iter()
			.find_map(|(seen, at)| (seen == issue).then_some(*at))
	}
}

/// The calendar's failures and notices, kept while the workspace lives so
/// the footer can point at them and the log can list them.
#[derive(Clone, Copy)]
pub struct Issues(Signal<State>);

impl Issues {
	pub fn provide() -> Self {
		use_context_provider(|| Self(Signal::new(State::default())))
	}

	/// What the footer says instead of Logs while something needs a look.
	pub fn summary(&self) -> Option<String> {
		let visible = self.0.read().visible();
		match visible.as_slice() {
			[] => None,
			[issue] => Some(issue.title.to_owned()),
			many => Some(format!("{} warnings and errors", many.len())),
		}
	}
}

/// Follows the current failures and notices, rendering nothing itself.
#[component]
pub fn IssueTracker(
	sync_error: Option<String>,
	connect_error: Option<String>,
	notice: Option<String>,
) -> Element {
	let Issues(mut state) = use_context::<Issues>();
	let issues: Vec<_> = [
		("Sync failed", sync_error),
		("Google connection failed", connect_error),
		("Calendar warning", notice),
	]
	.into_iter()
	.filter_map(|(title, message)| message.map(|message| Issue { title, message }))
	.collect();
	use_effect(use_reactive((&issues,), move |(issues,)| {
		state.write().reconcile(issues);
	}));
	rsx! {}
}

/// The failures and notices at the top of the log, each dismissable.
#[component]
pub fn IssueList(
	pending: bool,
	connecting: bool,
	on_retry: EventHandler,
	on_connect: EventHandler,
) -> Element {
	let Some(Issues(mut state)) = try_use_context::<Issues>() else {
		return rsx! {};
	};
	let visible = state.read().visible();
	if visible.is_empty() {
		return rsx! {};
	}
	let has_error = visible
		.iter()
		.any(|issue| issue.title != "Calendar warning");

	rsx! {
		section { class: "warning-list", aria_label: "Warnings and errors",
			for issue in visible {
				article { key: "{issue.title}", class: "warning-item",
					div { class: "warning-item-heading",
						h3 { "{issue.title}" }
						if let Some(at) = state.read().observed_at(&issue) {
							time {
								class: "warning-time",
								datetime: at.to_rfc3339(),
								{at.format("%H:%M").to_string()}
							}
						}
					}
					p { "{issue.message}" }
					button {
						class: "btn small",
						aria_label: "Dismiss {issue.title}",
						onclick: move |_| state.write().dismiss(issue.clone()),
						"Dismiss"
					}
				}
			}
			if has_error {
				div { class: "warning-actions",
					button { class: "btn small", disabled: pending, onclick: move |_| on_retry.call(()),
						if pending { "Retrying…" } else { "Retry" }
					}
					button { class: "btn small", disabled: connecting, onclick: move |_| on_connect.call(()),
						if connecting { "Connecting…" } else { "Connect Google" }
					}
				}
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn issue(message: &str) -> Issue {
		Issue {
			title: "Sync failed",
			message: message.into(),
		}
	}

	#[test]
	fn dismissing_one_issue_keeps_other_and_new_issues_available() {
		let mut state = State::default();
		state.reconcile(vec![issue("Old failure"), issue("New failure")]);
		state.dismiss(issue("Old failure"));
		let visible = state.visible();
		assert_eq!(visible.len(), 1);
		assert_eq!(visible[0].message, "New failure");
		state.reconcile(vec![issue("Old failure")]);
		assert!(state.visible().is_empty());
	}

	#[test]
	fn resolved_issues_can_be_reported_again_later() {
		let mut state = State::default();
		state.reconcile(vec![issue("Failure")]);
		state.dismiss(issue("Failure"));
		state.reconcile(vec![]);
		state.reconcile(vec![issue("Failure")]);
		assert_eq!(state.visible().len(), 1);
	}

	#[test]
	fn timestamps_stay_fixed_until_an_issue_changes_or_returns() {
		let mut state = State::default();
		let first = DateTime::parse_from_rfc3339("2026-11-29T09:05:00-08:00")
			.unwrap()
			.with_timezone(&Local);
		let later = first + chrono::Duration::minutes(10);
		let failure = issue("Failure");
		let warning = Issue {
			title: "Calendar warning",
			message: "Notice".into(),
		};
		state.reconcile_at(vec![failure.clone(), warning.clone()], first);
		state.dismiss(failure.clone());
		state.reconcile_at(vec![failure.clone(), warning.clone()], later);
		assert_eq!(state.observed_at(&failure), Some(first));
		assert_eq!(state.observed_at(&warning), Some(first));
		let changed = issue("Changed failure");
		state.reconcile_at(vec![changed.clone(), warning.clone()], later);
		assert_eq!(state.observed_at(&changed), Some(later));
		assert_eq!(state.observed_at(&warning), Some(first));
		state.reconcile_at(vec![], later);
		state.reconcile_at(vec![failure.clone()], later);
		assert_eq!(state.observed_at(&failure), Some(later));
	}

	#[test]
	fn the_summary_names_one_issue_and_counts_several() {
		fn summary(issues: Vec<Issue>) -> Option<String> {
			let mut dom = VirtualDom::new(|| rsx! {});
			dom.rebuild_in_place();
			dom.in_runtime(|| {
				let mut state = State::default();
				state.reconcile(issues);
				Issues(Signal::new_in_scope(state, ScopeId::ROOT)).summary()
			})
		}
		assert_eq!(summary(vec![]), None);
		assert_eq!(
			summary(vec![issue("Failure")]).as_deref(),
			Some("Sync failed")
		);
		let warning = Issue {
			title: "Calendar warning",
			message: "Notice".into(),
		};
		assert_eq!(
			summary(vec![issue("Failure"), warning]).as_deref(),
			Some("2 warnings and errors")
		);
	}

	#[test]
	fn the_log_lists_issues_with_remedies_and_dismisses_them() {
		use dioxus::core::{AttributeValue, ElementId, Mutation};
		use std::{any::Any, rc::Rc};
		set_event_converter(Box::new(dioxus::html::SerializedHtmlEventConverter));

		fn app() -> Element {
			Issues::provide();
			rsx! {
				IssueTracker {
					sync_error: Some("Empty calendar failed".into()),
					connect_error: None, notice: None,
				}
				IssueList {
					pending: false, connecting: false,
					on_retry: move |_| {}, on_connect: move |_| {},
				}
			}
		}
		let mut dom = VirtualDom::new(app);
		dom.rebuild_in_place();
		let edits = dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(html.contains("Empty calendar failed"));
		assert!(html.contains("class=\"warning-time\""));
		let time_start = html.find("<time ").expect("Issue has a timestamp");
		let time = &html[time_start..];
		let time = time
			.split_once('>')
			.unwrap()
			.1
			.split_once("</time>")
			.unwrap()
			.0;
		assert!(
			chrono::NaiveTime::parse_from_str(time, "%H:%M").is_ok(),
			"{time}"
		);
		assert!(html.contains("Retry"));
		assert!(html.contains("Connect Google"));
		let dismiss: ElementId = edits
			.edits
			.iter()
			.find_map(|edit| match edit {
				Mutation::SetAttribute {
					name: "aria-label",
					value: AttributeValue::Text(label),
					id,
					..
				} if label == "Dismiss Sync failed" => Some(*id),
				_ => None,
			})
			.expect("Dismiss button is labelled");
		let event = Event::new(
			Rc::new(PlatformEventData::new(Box::<SerializedMouseData>::default())) as Rc<dyn Any>,
			true,
		);
		dom.runtime().handle_event("click", event, dismiss);
		dom.render_immediate_to_vec();
		let html = dioxus_ssr::render(&dom);
		assert!(!html.contains("Empty calendar failed"));
		assert!(!html.contains("Retry"));
	}
}
