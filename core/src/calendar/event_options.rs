//! Google Calendar's writable notification, availability and privacy fields.
use serde::{Deserialize, Serialize};

pub(crate) const NOTIFICATIONS_PROPERTY: &str = "ttNotifications";

pub const AVAILABILITY_HELP: &str =
	"Busy blocks this time on your calendar. Free leaves it available for other events.";
pub const VISIBILITY_HELP: &str = "Controls who can see event details on your shared calendar. Default follows the calendar's sharing settings.";
pub const CALENDAR_REMINDER_HELP: &str = "Use the default reminders configured for this event's Google Calendar. Additional reminders below are kept too.";
pub const CATEGORY_REMINDER_HELP: &str = "Use the reminder configured for this item's category in Settings → Reminders, such as Events, Time Blocks or Habits. The category must be enabled there. Additional reminders below are kept too.";

macro_rules! choice {
    ($name:ident { $first:ident => ($value:literal, $label:literal), $( $variant:ident => ($v:literal, $l:literal) ),* $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
        pub enum $name {
            #[default]
            #[serde(rename = $value)]
            $first,
            $( #[serde(rename = $v)] $variant, )*
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(match self { Self::$first => $label, $( Self::$variant => $l, )* })
            }
        }
    };
}
choice!(Availability { Busy => ("opaque", "Busy"), Free => ("transparent", "Free") });
choice!(Visibility { Default => ("default", "Default visibility"), Public => ("public", "Public"), Private => ("private", "Private"), Confidential => ("confidential", "Confidential") });
choice!(Method { Notification => ("popup", "Notification"), Email => ("email", "Email") });

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Unit {
	#[default]
	Minutes,
	Hours,
	Days,
	Weeks,
}
impl Unit {
	pub fn factor(self) -> u32 {
		match self {
			Self::Minutes => 1,
			Self::Hours => 60,
			Self::Days => 1440,
			Self::Weeks => 10080,
		}
	}
}
impl std::fmt::Display for Unit {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(match self {
			Self::Minutes => "minutes",
			Self::Hours => "hours",
			Self::Days => "days",
			Self::Weeks => "weeks",
		})
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reminder {
	pub method: Method,
	pub minutes: u32,
	#[serde(skip)]
	pub unit: Unit,
	#[serde(skip)]
	pub input: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reminders {
	#[serde(rename = "useDefault")]
	pub use_default: bool,
	#[serde(default)]
	pub overrides: Vec<Reminder>,
}
impl Default for Reminders {
	fn default() -> Self {
		Self {
			use_default: true,
			overrides: Vec::new(),
		}
	}
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotificationSettings {
	pub calendar: bool,
	pub category: bool,
	pub additional: Vec<Reminder>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EventOptions {
	/// Calendar defaults returned by events.list, retained for display and caching.
	pub default_reminders: Vec<Reminder>,
	pub reminders: Reminders,
	/// Independent defaults and extra rows, also stored in Google's private
	/// properties so they survive syncing and reopening on another device.
	/// None preserves reminder behavior for events that have not been edited.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub notification_settings: Option<NotificationSettings>,
	pub transparency: Availability,
	pub visibility: Visibility,
}

#[derive(Debug, Clone)]
pub enum Action {
	Defaults(bool),
	CategoryDefault(bool),
	Add,
	Remove(usize),
	Method(usize, Method),
	Minutes(usize, String),
	Unit(usize, Unit),
	Availability(Availability),
	Visibility(Visibility),
}
impl EventOptions {
	pub fn notifications(&self) -> NotificationSettings {
		self.notification_settings
			.clone()
			.unwrap_or_else(|| NotificationSettings {
				calendar: self.reminders.use_default,
				category: true,
				additional: if self.reminders.use_default {
					Vec::new()
				} else {
					self.reminders.overrides.clone()
				},
			})
	}

	pub fn additional_reminders(&self) -> &[Reminder] {
		if let Some(settings) = &self.notification_settings {
			&settings.additional
		} else if self.reminders.use_default {
			&[]
		} else {
			&self.reminders.overrides
		}
	}

	/// Google supports either calendar defaults or overrides. When both are
	/// chosen, send their combined rows and retain the separate choices above.
	fn google_reminders(&self) -> Reminders {
		let Some(settings) = &self.notification_settings else {
			return self.reminders.clone();
		};
		if settings.calendar && settings.additional.is_empty() {
			return Reminders::default();
		}
		let mut overrides = if settings.calendar {
			self.default_reminders.clone()
		} else {
			Vec::new()
		};
		overrides.extend(settings.additional.iter().cloned());
		Reminders {
			use_default: false,
			overrides,
		}
	}

	pub fn can_add_notification(&self) -> bool {
		let reminders = self.google_reminders();
		if reminders.use_default {
			self.default_reminders.len() < 5
		} else {
			reminders.overrides.len() < 5
		}
	}

	pub fn update(&mut self, action: Action) {
		match action {
			Action::Availability(value) => {
				self.transparency = value;
				return;
			}
			Action::Visibility(value) => {
				self.visibility = value;
				return;
			}
			_ => {}
		}
		if matches!(action, Action::Add) && !self.can_add_notification() {
			return;
		}
		let mut settings = self.notifications();
		match action {
			Action::Defaults(value) => settings.calendar = value,
			Action::CategoryDefault(value) => settings.category = value,
			Action::Add => settings.additional.push(Reminder {
				method: Method::Notification,
				minutes: 10,
				unit: Unit::Minutes,
				input: None,
			}),
			Action::Remove(i) if i < settings.additional.len() => {
				settings.additional.remove(i);
			}
			Action::Method(i, method) => {
				if let Some(r) = settings.additional.get_mut(i) {
					r.method = method;
				}
			}
			Action::Minutes(i, text) => {
				if let Some(r) = settings.additional.get_mut(i) {
					if let Ok(n) = text.parse::<u32>()
						&& let Some(minutes) = n.checked_mul(r.unit.factor())
					{
						r.minutes = minutes;
					}
					r.input = Some(text);
				}
			}
			Action::Unit(i, unit) => {
				if let Some(r) = settings.additional.get_mut(i) {
					let count = r
						.input
						.as_deref()
						.and_then(|v| v.parse::<u32>().ok())
						.unwrap_or(r.minutes / r.unit.factor());
					r.unit = unit;
					r.minutes = count.saturating_mul(unit.factor());
					r.input = Some(count.to_string());
				}
			}
			_ => {}
		}
		self.notification_settings = Some(settings);
		self.reminders = self.google_reminders();
	}

	pub fn write(&self, body: &mut serde_json::Value) -> Result<(), String> {
		let reminders = self.google_reminders();
		if !reminders.use_default
			&& (reminders.overrides.len() > 5
				|| reminders.overrides.iter().any(|r| {
					r.minutes > 40320
						|| r.input.as_deref().is_some_and(|v| {
							v.parse::<u32>()
								.ok()
								.and_then(|n| n.checked_mul(r.unit.factor()))
								!= Some(r.minutes)
						})
				})) {
			return Err(
				"Use up to 5 notifications, each between 0 and 40320 minutes before the event"
					.into(),
			);
		}
		body["reminders"] = if reminders.use_default {
			serde_json::json!({"useDefault": true})
		} else {
			serde_json::to_value(&reminders).map_err(|e| e.to_string())?
		};
		body["transparency"] =
			serde_json::to_value(self.transparency).map_err(|e| e.to_string())?;
		body["visibility"] = serde_json::to_value(self.visibility).map_err(|e| e.to_string())?;
		if let Some(settings) = &self.notification_settings {
			body["extendedProperties"]["private"][NOTIFICATIONS_PROPERTY] =
				serde_json::to_string(settings)
					.map_err(|e| e.to_string())?
					.into();
		}
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn both_defaults_and_extra_reminders_can_be_controlled_independently() {
		let mut options = EventOptions::default();
		options.default_reminders.push(Reminder {
			method: Method::Notification,
			minutes: 30,
			unit: Unit::Minutes,
			input: None,
		});
		options.update(Action::Add);
		options.update(Action::Minutes(0, "5".into()));
		let mut body = serde_json::json!({});
		options.write(&mut body).unwrap();
		assert_eq!(body["reminders"]["overrides"].as_array().unwrap().len(), 2);
		assert_eq!(options.additional_reminders().len(), 1);
		assert!(options.notifications().calendar && options.notifications().category);
		options.update(Action::Defaults(false));
		assert!(options.notifications().category);
		assert_eq!(options.additional_reminders()[0].minutes, 5);
		options.update(Action::CategoryDefault(false));
		options.write(&mut body).unwrap();
		assert_eq!(body["reminders"]["overrides"].as_array().unwrap().len(), 1);
		let properties: NotificationSettings = serde_json::from_str(
			body["extendedProperties"]["private"][NOTIFICATIONS_PROPERTY]
				.as_str()
				.unwrap(),
		)
		.unwrap();
		assert!(!properties.calendar && !properties.category);
		assert_eq!(properties.additional[0].minutes, 5);
		options.update(Action::Remove(0));
		options.write(&mut body).unwrap();
		assert_eq!(
			body["reminders"],
			serde_json::json!({"useDefault": false, "overrides": []})
		);
	}

	#[test]
	fn calendar_defaults_count_toward_the_google_reminder_limit() {
		let mut options = EventOptions {
			default_reminders: (0..5)
				.map(|minutes| Reminder {
					method: Method::Notification,
					minutes,
					unit: Unit::Minutes,
					input: None,
				})
				.collect(),
			..Default::default()
		};
		assert!(!options.can_add_notification());
		options.update(Action::Add);
		assert!(options.additional_reminders().is_empty());
		options.update(Action::Defaults(false));
		assert!(options.can_add_notification());
		options.update(Action::Add);
		options.update(Action::Defaults(true));
		assert!(options.write(&mut serde_json::json!({})).is_err());
	}

	#[test]
	fn notification_limits_and_units_are_validated_before_writing() {
		let mut options = EventOptions::default();
		for _ in 0..6 {
			options.update(Action::Add);
		}
		assert_eq!(options.reminders.overrides.len(), 5);
		options.update(Action::Minutes(0, "2".into()));
		options.update(Action::Unit(0, Unit::Days));
		let mut body = serde_json::json!({});
		options.write(&mut body).unwrap();
		assert_eq!(body["reminders"]["overrides"][0]["minutes"], 2880);
		options.update(Action::Minutes(0, "29".into()));
		assert!(options.write(&mut body).is_err());
		options.update(Action::Minutes(0, "".into()));
		assert!(options.write(&mut body).is_err());
		options.update(Action::Minutes(0, "0".into()));
		options.write(&mut body).unwrap();
	}
}
