use dioxus::prelude::*;
use timeparagon_core::{
	config::Config,
	sleep_alarms::{AUTOMATIONS_INFO, Automation, Automations, PhoneMode, SleepAnchor},
};

use crate::{reminders::DeviceInfo, sleep_alarms::SleepTiming};

#[component]
pub fn SleepAutomations(mut config: Signal<Config>, device: Option<DeviceInfo>) -> Element {
	let mut editing = use_signal(|| None::<u64>);
	let mut error = use_signal(|| None::<String>);
	let settings = config.read().sleep_automations.clone();
	let selected = settings
		.rules
		.iter()
		.find(|rule| Some(rule.id) == editing())
		.cloned();
	let needs_access = settings.rules.iter().any(|rule| rule.enabled)
		&& device.as_ref().is_some_and(|state| {
			state.alarm_dnd_access == Some(false) || state.exact_alarms_enabled == Some(false)
		});
	let mut save = move |change: Box<dyn FnOnce(&mut Automations) -> Option<u64>>| {
		match timeparagon_core::config::update(|config| change(&mut config.sleep_automations)) {
			Ok(next) => {
				config.set(Config::load());
				crate::reminders::republish(&config.peek());
				editing.set(next);
				error.set(None);
			}
			Err(message) => error.set(Some(format!("Could not save sleep automations: {message}"))),
		}
	};
	rsx! {
		crate::sleep::InfoTitle { title: "Sleep automations", info: AUTOMATIONS_INFO, sub: true }
		if device.as_ref().is_some_and(|state| state.sleep_automations_supported == Some(false)) {
			p { class: "warning-text", "Sleep automations require Android 10 or later." }
		} else if needs_access {
			p { class: "warning-text", "Sleep automations need Modes and Alarms & reminders access." }
			div { class: "state-actions sleep-alarm-actions",
				button { class: "btn", r#type: "button", onclick: move |_| request_access(), "Allow sleep automations" }
			}
		}
		if selected.is_none() {
			if let Some(message) = error() { p { class: "error-text", role: "alert", "{message}" } }
		}
		for anchor in SleepAnchor::ALL {
			div { class: "sleep-automation-group", role: "group", aria_label: anchor.label(),
				h5 { "{anchor.label()}" }
				div { class: "sleep-alarm-list",
					for rule in settings.rules.iter().filter(|rule| rule.anchor == anchor) {
						AutomationRow { key: "{rule.id}", rule: rule.clone(), on_edit: move |id| {
							error.set(None);
							editing.set(Some(id));
						} }
					}
				}
				div { class: "state-actions sleep-alarm-actions",
					button { class: "btn primary", r#type: "button", aria_label: "Add sleep automation for {anchor.label()}",
						onclick: move |_| save(Box::new(move |settings| Some(settings.add(anchor)))),
						"Add sleep automation"
					}
				}
			}
		}
		if let Some(rule) = selected {
			AutomationEditor {
				key: "{rule.id}", rule: rule.clone(), error: error(),
				on_change: move |change: AutomationEdit| {
					let id = rule.id;
					save(Box::new(move |settings| {
						let rule = settings.rules.iter_mut().find(|rule| rule.id == id)?;
						change(rule);
						Some(id)
					}));
				},
				on_delete: move |_| {
					let id = rule.id;
					save(Box::new(move |settings| {
						settings.rules.retain(|rule| rule.id != id);
						None
					}));
				},
				on_close: move |_| { error.set(None); editing.set(None); }
			}
		}
	}
}

fn request_access() {
	#[cfg(target_os = "android")]
	crate::reminders::send(
		None,
		&[("automations", "true")],
		Some("dev.kofler.timeparagon.sleepalarms.AlarmPermissionActivity"),
	);
}

#[component]
fn AutomationRow(rule: Automation, on_edit: EventHandler<u64>) -> Element {
	let timing = rule.timing_label();
	let mode = rule.mode.label();
	let summary = format!("At {timing}, set mode to {mode}");
	rsx! {
		div { class: "sleep-alarm-row", "data-enabled": "{rule.enabled}",
			span { class: "sleep-alarm-summary", title: "{summary}", "At " em { "{timing}" } ", set mode to " em { "{mode}" } }
			if !rule.enabled { span { class: "sleep-alarm-off", "Off" } }
			button { class: "btn small", r#type: "button", aria_label: "Edit {summary}", aria_haspopup: "dialog",
				onclick: move |_| on_edit.call(rule.id), "Edit"
			}
		}
	}
}

type AutomationEdit = Box<dyn FnOnce(&mut Automation)>;

#[component]
fn AutomationEditor(
	rule: Automation,
	error: Option<String>,
	on_change: EventHandler<AutomationEdit>,
	on_delete: EventHandler<()>,
	on_close: EventHandler<()>,
) -> Element {
	let selected = PhoneMode::ALL
		.iter()
		.position(|mode| *mode == rule.mode)
		.unwrap_or(0);
	rsx! {
		div { class: "modal-backdrop", onclick: move |_| on_close.call(()),
			div { class: "modal sleep-alarm-editor", role: "dialog", aria_modal: "true", aria_labelledby: "sleep-automation-title",
				onclick: move |event| event.stop_propagation(),
				onkeydown: move |event| { if event.key() == Key::Escape { on_close.call(()); } },
				div { class: "modal-head",
					h2 { id: "sleep-automation-title", class: "modal-title", "Sleep automation · {rule.anchor.label()}" }
					button { class: "modal-close", r#type: "button", aria_label: "Close sleep automation", title: "Close",
						onmounted: move |mounted| async move { let _ = mounted.set_focus(true).await; },
						onclick: move |_| on_close.call(()), "×"
					}
				}
				div { class: "modal-body",
					if let Some(message) = error { p { class: "error-text", role: "alert", "{message}" } }
					button { class: "source-row", r#type: "button", role: "switch", aria_checked: "{rule.enabled}",
						onclick: move |_| on_change.call(Box::new(|rule| rule.enabled = !rule.enabled)),
						span { class: "source-name", "Enabled" }
						span { class: "source-switch", aria_hidden: "true", span { class: "source-knob" } }
					}
					SleepTiming { anchor: rule.anchor, minutes: rule.offset_minutes,
						on_change: move |offset| on_change.call(Box::new(move |rule| rule.offset_minutes = offset))
					}
					label { class: "alarm-field",
						span { "Phone mode" }
						select { class: "client-input", value: "{selected}",
							onchange: move |event: FormEvent| {
								if let Some(&mode) = event.value().parse::<usize>().ok().and_then(|i| PhoneMode::ALL.get(i)) {
									on_change.call(Box::new(move |rule| rule.mode = mode));
								}
							},
							for (i, mode) in PhoneMode::ALL.into_iter().enumerate() {
								option { value: "{i}", selected: i == selected, "{mode.label()}" }
							}
						}
					}
				}
				div { class: "editor-footer",
					button { class: "btn danger", r#type: "button", onclick: move |_| on_delete.call(()), "Delete" }
					button { class: "btn primary", r#type: "button", onclick: move |_| on_close.call(()), "Done" }
				}
			}
		}
	}
}
