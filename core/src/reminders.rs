//! Reminders for what is coming up on the calendar.
//!
//! Both apps share the reminder settings and the planning here. Each one
//! delivers the result its platform's way: the desktop posts a freedesktop
//! notification and plays the sound itself; Android hands the plan to
//! `AlarmManager` and posts on a notification channel whose sound is the
//! one chosen here.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use chrono::{DateTime, Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::calendar::event_options::Method;
use crate::calendar::sources::TimeParagonSource;
use crate::calendar::time_format::{self, TimeFormat};
use crate::calendar::{self, Event};
use crate::config::CalendarSettings;
use crate::places::{self, PlaceSettings};
use crate::sounds::Tone;

/// How far ahead a plan looks. Android re-plans at least this often through
/// the widget's refresh job, and the desktop re-plans every poll.
pub const HORIZON_HOURS: i64 = 36;

/// A reminder may still be delivered this long after its time, for a desktop
/// that was asleep or a poll that ran late. Older ones are dropped quietly.
pub const LATE_GRACE_MINUTES: i64 = 5;

/// The kinds of things a reminder can be about, matching the TimeParagon rows of
/// the calendar list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
	Events,
	Tasks,
	TimeBlocks,
	Habits,
	Sleep,
	Travel,
}

impl Category {
	pub const ALL: [Self; 6] = [
		Self::Events,
		Self::Tasks,
		Self::TimeBlocks,
		Self::Habits,
		Self::Sleep,
		Self::Travel,
	];

	/// The stable name used in config, notification channel ids and files.
	pub fn id(self) -> &'static str {
		match self {
			Self::Events => "events",
			Self::Tasks => "tasks",
			Self::TimeBlocks => "time_blocks",
			Self::Habits => "habits",
			Self::Sleep => "sleep",
			Self::Travel => "travel",
		}
	}

	pub fn from_id(id: &str) -> Option<Self> {
		Self::ALL.into_iter().find(|category| category.id() == id)
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::Events => "Events",
			Self::Tasks => "Tasks",
			Self::TimeBlocks => "Time Blocks",
			Self::Habits => "Habits",
			Self::Sleep => "Sleep",
			Self::Travel => "Travel",
		}
	}

	/// What the lead time is measured from, for the settings label.
	pub fn lead_label(self) -> &'static str {
		match self {
			Self::Travel => "Before leaving",
			Self::Sleep => "Before bedtime",
			_ => "Before it starts",
		}
	}

	/// The color of the matching calendar row.
	pub fn color(self, settings: &CalendarSettings) -> crate::Color {
		match self {
			Self::Events => settings.event_color(),
			Self::Tasks => TimeParagonSource::Tasks.color(settings),
			Self::TimeBlocks => TimeParagonSource::TimeBlocks.color(settings),
			Self::Habits => TimeParagonSource::Habits.color(settings),
			Self::Sleep => TimeParagonSource::Sleep.color(settings),
			Self::Travel => calendar::colors::TRAVEL,
		}
	}

	/// Which kind of reminder an event gets. Anything not made by TimeParagon is
	/// an event.
	pub fn of(event: &Event, app_calendar: &str) -> Self {
		match TimeParagonSource::of(event, app_calendar) {
			Some(TimeParagonSource::Tasks) => Self::Tasks,
			Some(TimeParagonSource::TimeBlocks) => Self::TimeBlocks,
			Some(TimeParagonSource::Habits) => Self::Habits,
			Some(TimeParagonSource::Sleep) => Self::Sleep,
			None => Self::Events,
		}
	}
}

impl std::fmt::Display for Category {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(self.label())
	}
}

/// What a reminder sounds like.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Sound {
	/// Whatever the device plays for a notification by default.
	#[default]
	Default,
	/// One of the device's own notification sounds: a file in the sound
	/// theme on the desktop, a ringtone URI on Android.
	Device { name: String, uri: String },
	/// One of the tones TimeParagon generates.
	Tone { tone: Tone },
	/// The notification is posted without any sound.
	Silent,
}

impl Sound {
	pub fn label(&self) -> String {
		match self {
			Self::Default => "Mobile device default".to_owned(),
			Self::Device { name, .. } => name.clone(),
			Self::Tone { tone } => tone.to_string(),
			Self::Silent => "Silent".to_owned(),
		}
	}

	/// A short, filesystem- and id-safe name that changes whenever the sound
	/// does. Android needs a fresh channel for every sound, because a channel's
	/// sound cannot be changed once it exists.
	pub fn key(&self) -> String {
		match self {
			Self::Default => "default".to_owned(),
			Self::Silent => "silent".to_owned(),
			Self::Tone { tone } => format!("tone_{}", tone.name()),
			Self::Device { uri, .. } => format!("device_{:016x}", fnv1a(uri.as_bytes())),
		}
	}

	/// The choices offered everywhere, before the device's own sounds.
	pub fn builtin_choices() -> Vec<Self> {
		let mut choices = vec![Self::Default, Self::Silent];
		choices.extend(Tone::ALL.into_iter().map(|tone| Self::Tone { tone }));
		choices
	}
}

impl std::fmt::Display for Sound {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str(&self.label())
	}
}

/// A stable hash, so a key survives restarts and builds.
fn fnv1a(bytes: &[u8]) -> u64 {
	bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
		(hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
	})
}

/// One independently enabled alarm. Positive minutes are before the reference
/// time, negative minutes are after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alarm {
	pub enabled: bool,
	pub minutes_before: i32,
	pub sound: Sound,
}

impl Default for Alarm {
	fn default() -> Self {
		Self {
			enabled: true,
			minutes_before: 0,
			sound: Sound::Default,
		}
	}
}

impl Alarm {
	pub fn timing_label(&self) -> String {
		if self.minutes_before >= 0 {
			format!("T-{}", self.minutes_before)
		} else {
			format!("T+{}", self.minutes_before.unsigned_abs())
		}
	}
}

/// The settings for one kind of reminder. Old single-alarm settings are
/// accepted on read; new writes always contain the alarm list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StoredCategorySettings")]
pub struct CategorySettings {
	pub enabled: bool,
	pub alarms: Vec<Alarm>,
}

#[derive(Deserialize)]
#[serde(default)]
struct StoredCategorySettings {
	enabled: bool,
	alarms: Option<Vec<Alarm>>,
	minutes_before: i32,
	sound: Sound,
}

impl Default for StoredCategorySettings {
	fn default() -> Self {
		Self {
			enabled: true,
			alarms: None,
			minutes_before: 0,
			sound: Sound::Default,
		}
	}
}

impl From<StoredCategorySettings> for CategorySettings {
	fn from(stored: StoredCategorySettings) -> Self {
		Self {
			enabled: stored.enabled,
			alarms: stored.alarms.unwrap_or_else(|| {
				vec![Alarm {
					minutes_before: stored.minutes_before,
					sound: stored.sound,
					..Alarm::default()
				}]
			}),
		}
	}
}

impl CategorySettings {
	fn with_lead(minutes_before: i32) -> Self {
		Self {
			enabled: true,
			alarms: vec![Alarm {
				minutes_before,
				..Alarm::default()
			}],
		}
	}

	/// Calendar and per-event reminders use the first enabled alarm's sound.
	pub fn default_sound(&self) -> Sound {
		self.alarms
			.iter()
			.find(|alarm| alarm.enabled)
			.map(|alarm| alarm.sound.clone())
			.unwrap_or_default()
	}
}

impl Default for CategorySettings {
	fn default() -> Self {
		Self::with_lead(0)
	}
}

/// The shared `reminders.*` settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReminderSettings {
	/// The master switch. Off until the user turns reminders on, so nobody
	/// is surprised by notifications after an upgrade.
	pub enabled: bool,
	/// Whether an event's own notification reminders from Google Calendar
	/// decide when it is reminded, instead of the Events alarms.
	pub use_calendar_reminders: bool,
	pub events: CategorySettings,
	pub tasks: CategorySettings,
	pub time_blocks: CategorySettings,
	pub habits: CategorySettings,
	pub sleep: CategorySettings,
	pub travel: CategorySettings,
}

impl Default for ReminderSettings {
	fn default() -> Self {
		Self {
			enabled: false,
			use_calendar_reminders: true,
			events: CategorySettings::with_lead(10),
			tasks: CategorySettings::with_lead(0),
			time_blocks: CategorySettings::with_lead(0),
			habits: CategorySettings::with_lead(0),
			sleep: CategorySettings::with_lead(30),
			travel: CategorySettings::with_lead(5),
		}
	}
}

impl ReminderSettings {
	pub fn get(&self, category: Category) -> &CategorySettings {
		match category {
			Category::Events => &self.events,
			Category::Tasks => &self.tasks,
			Category::TimeBlocks => &self.time_blocks,
			Category::Habits => &self.habits,
			Category::Sleep => &self.sleep,
			Category::Travel => &self.travel,
		}
	}

	pub fn get_mut(&mut self, category: Category) -> &mut CategorySettings {
		match category {
			Category::Events => &mut self.events,
			Category::Tasks => &mut self.tasks,
			Category::TimeBlocks => &mut self.time_blocks,
			Category::Habits => &mut self.habits,
			Category::Sleep => &mut self.sleep,
			Category::Travel => &mut self.travel,
		}
	}

	pub fn is_default(&self) -> bool {
		*self == Self::default()
	}

	/// Whether to plan reminders. Events may have their own reminders even
	/// when every category's default is switched off.
	pub fn any_enabled(&self) -> bool {
		self.enabled
	}
}

/// "At start", "5 min", "1 h 30 min".
pub fn lead_label(minutes: u32) -> String {
	match minutes {
		0 => "At the time".to_owned(),
		m if m < 60 => format!("{m} min"),
		m if m % 60 == 0 => format!("{} h", m / 60),
		m => format!("{} h {} min", m / 60, m % 60),
	}
}

/// One reminder to deliver.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Due {
	pub sound: Sound,
	/// Unique per event, occurrence, offset and sound, so a reminder is never
	/// delivered twice and a moved event gets a fresh one.
	pub key: String,
	pub category: Category,
	pub event_id: String,
	pub title: String,
	pub body: String,
	pub at: DateTime<Local>,
}

/// Everything [`plan`] needs to know besides the events.
pub struct Context<'a> {
	pub settings: &'a ReminderSettings,
	pub calendar: &'a CalendarSettings,
	pub places: &'a PlaceSettings,
	/// The id of TimeParagon's own calendar, which tells time blocks and habits
	/// apart from ordinary events.
	pub app_calendar: &'a str,
	pub time_format: TimeFormat,
}

/// The reminders due in `(from, until]`, soonest first.
///
/// `events` should be what the user can see: events from hidden calendars
/// or kinds are not reminded. Duplicates (the same occurrence loaded for two
/// days) are tolerated.
pub fn plan(
	events: &[Event],
	context: &Context<'_>,
	from: DateTime<Local>,
	until: DateTime<Local>,
) -> Vec<Due> {
	let settings = context.settings;
	if !settings.enabled {
		return Vec::new();
	}

	let mut seen = HashSet::new();
	let timed: Vec<&Event> = events
		.iter()
		.filter(|event| reminds(event))
		.filter(|event| seen.insert((event.id.as_str(), event.start)))
		.collect();

	let mut due = Vec::new();
	let mut push = |due_item: Due| {
		if due_item.at > from && due_item.at <= until {
			due.push(due_item);
		}
	};

	for event in &timed {
		let category = Category::of(event, context.app_calendar);
		for (minutes, sound) in event_alarms(event, category, settings) {
			push(Due {
				key: format!(
					"{}:{}:{}:{minutes}:{}",
					category.id(),
					event.id,
					event.start.timestamp(),
					sound.key()
				),
				category,
				event_id: event.id.clone(),
				title: event.title.clone(),
				body: event_body(event, category, minutes, context.time_format),
				sound,
				at: event.start - Duration::minutes(minutes),
			});
		}
	}

	if settings.travel.enabled {
		for trip in trips(&timed, context.places) {
			for alarm in settings.travel.alarms.iter().filter(|alarm| alarm.enabled) {
				let minutes = alarm.minutes_before;
				let depart = trip.arrive - Duration::seconds(i64::from(trip.seconds));
				push(Due {
					key: format!(
						"travel:{}:{}:{}:{minutes}:{}",
						trip.event_id,
						trip.arrive.timestamp(),
						trip.seconds,
						alarm.sound.key()
					),
					category: Category::Travel,
					event_id: trip.event_id.clone(),
					title: format!("Leave for {}", trip.to_title),
					body: travel_body(&trip, minutes, context.time_format),
					sound: alarm.sound.clone(),
					at: depart - Duration::minutes(i64::from(minutes)),
				});
			}
		}
	}

	let mut keys = HashSet::new();
	due.retain(|item| keys.insert(item.key.clone()));
	due.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.key.cmp(&b.key)));
	due
}

/// Only timed, unfinished things with a real date get a reminder.
fn reminds(event: &Event) -> bool {
	!event.all_day
		&& !event.completed
		&& event.start.date_naive() != crate::timeblocking::UNDATED
		&& !event.title.trim().is_empty()
}

/// Category alarms retain their individual sounds. Calendar and additional
/// reminders share the category's default sound and are deduplicated with it.
fn event_alarms(
	event: &Event,
	category: Category,
	settings: &ReminderSettings,
) -> Vec<(i64, Sound)> {
	let options = &event.details.options;
	let current = settings.get(category);
	let custom = || {
		current
			.alarms
			.iter()
			.filter(|alarm| current.enabled && alarm.enabled)
			.map(|alarm| (i64::from(alarm.minutes_before), alarm.sound.clone()))
			.collect::<Vec<_>>()
	};
	let sound = current.default_sound();
	if let Some(notifications) = &options.notification_settings {
		let mut alarms = if notifications.category {
			custom()
		} else {
			Vec::new()
		};
		let calendar = notifications
			.calendar
			.then_some(options.default_reminders.iter())
			.into_iter()
			.flatten();
		alarms.extend(
			calendar
				.chain(notifications.additional.iter())
				.filter(|reminder| reminder.method == Method::Notification)
				.map(|reminder| (i64::from(reminder.minutes), sound.clone())),
		);
		return alarms;
	}
	if !current.enabled {
		return Vec::new();
	}
	if category == Category::Events && settings.use_calendar_reminders {
		let reminders = if options.reminders.use_default {
			&options.default_reminders
		} else {
			&options.reminders.overrides
		};
		let alarms: Vec<_> = reminders
			.iter()
			.filter(|reminder| reminder.method == Method::Notification)
			.map(|reminder| (i64::from(reminder.minutes), sound.clone()))
			.collect();
		if !options.reminders.use_default || !alarms.is_empty() {
			return alarms;
		}
	}
	custom()
}

fn when(minutes: i64) -> String {
	match minutes {
		0 => "Now".to_owned(),
		m if m > 0 => format!("In {}", lead_label(m as u32)),
		m => format!("Started {} ago", lead_label((-m) as u32)),
	}
}

fn event_body(event: &Event, category: Category, minutes: i64, format: TimeFormat) -> String {
	let span = time_format::event(event, format);
	match category {
		Category::Sleep => format!("{} · bedtime {span}", when(minutes)),
		_ => format!("{} · {span}", when(minutes)),
	}
}

fn travel_body(trip: &Trip, minutes: i32, format: TimeFormat) -> String {
	let leave = if minutes == 0 {
		"Leave now".to_owned()
	} else if minutes > 0 {
		format!("Leave in {}", lead_label(minutes as u32))
	} else {
		format!("Departure was {} ago", lead_label(minutes.unsigned_abs()))
	};
	format!(
		"{leave} · {} · {} from {} · arrive by {}",
		trip.mode,
		places::duration_label(trip.seconds),
		trip.from_title,
		time_format::clock(trip.arrive, format)
	)
}

/// A trip the travel settings have a time for.
struct Trip {
	event_id: String,
	from_title: String,
	to_title: String,
	mode: places::TravelMode,
	arrive: DateTime<Local>,
	seconds: u32,
}

/// The trips between the day's events, found the same way the calendar
/// draws them. Trips without a worked-out duration have no departure time,
/// so they get no reminder.
fn trips(timed: &[&Event], travel: &PlaceSettings) -> Vec<Trip> {
	if travel.places.is_empty() {
		return Vec::new();
	}
	let mut days: BTreeMap<NaiveDate, Vec<&Event>> = BTreeMap::new();
	for event in timed {
		days.entry(event.start.date_naive())
			.or_default()
			.push(event);
	}

	let mut found = Vec::new();
	for events in days.values_mut() {
		events.sort_by_cached_key(|event| places::stop_order(event));
		let stops: Vec<places::Stop> = events
			.iter()
			.map(|event| places::Stop {
				id: event.id.clone(),
				title: event.title.clone(),
				place: places::place_of(&travel.places, &travel.event_places, event),
			})
			.collect();
		for hop in places::hops(&travel.places, travel.home, &stops) {
			let Some(route) = travel.route(hop.leg) else {
				continue;
			};
			let Some(event) = events.iter().find(|event| event.id == hop.before) else {
				continue;
			};
			found.push(Trip {
				event_id: hop.before.clone(),
				from_title: hop.from_title,
				to_title: hop.to_title,
				mode: travel.mode_for(hop.leg.from, hop.leg.to),
				arrive: event.start,
				seconds: route.seconds,
			});
		}
	}
	found
}

/// Reads the calendar the way the apps last cached it and plans from it.
///
/// Both apps write every day they sync into the day cache, so this sees the
/// same events whether the desktop is showing the week or the phone's widget
/// job is running with the app closed.
pub fn plan_from_cache(
	database: &Path,
	settings: &ReminderSettings,
	calendar_settings: &CalendarSettings,
	places: &PlaceSettings,
	time_format: TimeFormat,
	from: DateTime<Local>,
	until: DateTime<Local>,
) -> Vec<Due> {
	if !settings.any_enabled() {
		return Vec::new();
	}
	let day_end_hour = calendar_settings.day_start_hour();
	let first = calendar::day_at(from, day_end_hour)
		.pred_opt()
		.unwrap_or(from.date_naive());
	let last = calendar::day_at(until, day_end_hour)
		.succ_opt()
		.unwrap_or(until.date_naive());
	let dates: Vec<_> = first.iter_days().take_while(|day| *day <= last).collect();
	let read = match calendar::repository::read(database, &dates, day_end_hour) {
		Ok(read) => read,
		Err(error) => {
			log::warn!("could not read reminders' calendar: {error}");
			return Vec::new();
		}
	};
	let calendars = read.snapshot.calendars;
	let events: Vec<_> = read
		.snapshot
		.events
		.into_iter()
		.filter(|event| calendar::event_enabled(&calendars, event, calendar_settings))
		.collect();

	let app_calendar = calendar_settings
		.app_calendar
		.clone()
		.or_else(|| {
			calendars
				.iter()
				.find(|calendar| calendar.is_app_calendar(calendar_settings))
				.map(|calendar| calendar.id.clone())
		})
		.unwrap_or_default();

	plan(
		&events,
		&Context {
			settings,
			calendar: calendar_settings,
			places,
			app_calendar: &app_calendar,
			time_format,
		},
		from,
		until,
	)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::calendar::Details;
	use crate::calendar::event_options::{Reminder, Reminders, Unit};
	use chrono::TimeZone;

	const APP: &str = "app-calendar";

	fn at(hour: u32, minute: u32) -> DateTime<Local> {
		Local
			.from_local_datetime(
				&NaiveDate::from_ymd_opt(2026, 11, 5)
					.unwrap()
					.and_hms_opt(hour, minute, 0)
					.unwrap(),
			)
			.single()
			.unwrap()
	}

	fn event(id: &str, calendar_id: &str, start: DateTime<Local>) -> Event {
		Event {
			id: id.to_owned(),
			calendar_id: calendar_id.to_owned(),
			title: id.to_owned(),
			start,
			end: start + Duration::minutes(30),
			all_day: false,
			color: calendar::colors::DEFAULT_EVENT,
			completed: false,
			details: Details::default(),
		}
	}

	fn enabled() -> ReminderSettings {
		ReminderSettings {
			enabled: true,
			..ReminderSettings::default()
		}
	}

	fn run(events: &[Event], settings: &ReminderSettings, places: &PlaceSettings) -> Vec<Due> {
		plan(
			events,
			&Context {
				settings,
				calendar: &CalendarSettings::default(),
				places,
				app_calendar: APP,
				time_format: TimeFormat::TwentyFourHour,
			},
			at(8, 0),
			at(23, 59),
		)
	}

	#[test]
	fn nothing_is_planned_while_reminders_are_off() {
		let events = [event("standup", "work", at(9, 0))];
		assert!(
			run(
				&events,
				&ReminderSettings::default(),
				&PlaceSettings::default()
			)
			.is_empty()
		);
	}

	#[test]
	fn an_event_is_reminded_its_lead_time_ahead() {
		let events = [event("standup", "work", at(9, 0))];
		let due = run(&events, &enabled(), &PlaceSettings::default());

		assert_eq!(due.len(), 1);
		assert_eq!(due[0].category, Category::Events);
		assert_eq!(due[0].at, at(8, 50));
		assert_eq!(due[0].body, "In 10 min · 09:00 – 09:30");
	}

	#[test]
	fn google_reminders_replace_the_lead_time_for_events() {
		let mut standup = event("standup", "work", at(9, 0));
		standup.details.options.reminders = Reminders {
			use_default: false,
			overrides: vec![
				Reminder {
					method: Method::Notification,
					minutes: 30,
					unit: Unit::Minutes,
					input: None,
				},
				Reminder {
					method: Method::Email,
					minutes: 5,
					unit: Unit::Minutes,
					input: None,
				},
				Reminder {
					method: Method::Notification,
					minutes: 0,
					unit: Unit::Minutes,
					input: None,
				},
			],
		};
		let due = run(&[standup.clone()], &enabled(), &PlaceSettings::default());
		let times: Vec<_> = due.iter().map(|due| due.at).collect();
		assert_eq!(times, [at(8, 30), at(9, 0)]);

		let mut settings = enabled();
		settings.use_calendar_reminders = false;
		let due = run(&[standup], &settings, &PlaceSettings::default());
		assert_eq!(due.len(), 1);
		assert_eq!(due[0].at, at(8, 50));
	}

	#[test]
	fn calendar_category_and_extra_reminders_are_independent_and_deduplicated() {
		use crate::calendar::event_options::Action;
		let mut standup = event("standup", "work", at(9, 0));
		standup.details.options.default_reminders.push(Reminder {
			method: Method::Notification,
			minutes: 30,
			unit: Unit::Minutes,
			input: None,
		});
		standup.details.options.update(Action::Add);
		standup
			.details
			.options
			.update(Action::Minutes(0, "5".into()));
		let mut settings = enabled();
		for (calendar, category, expected) in [
			(true, true, vec![at(8, 30), at(8, 50), at(8, 55)]),
			(false, true, vec![at(8, 50), at(8, 55)]),
			(true, false, vec![at(8, 30), at(8, 55)]),
			(false, false, vec![at(8, 55)]),
		] {
			standup.details.options.update(Action::Defaults(calendar));
			standup
				.details
				.options
				.update(Action::CategoryDefault(category));
			let times: Vec<_> = run(&[standup.clone()], &settings, &PlaceSettings::default())
				.iter()
				.map(|due| due.at)
				.collect();
			assert_eq!(times, expected);
		}
		// Category settings may be off without suppressing the extra reminder.
		for category in Category::ALL {
			settings.get_mut(category).enabled = false;
		}
		assert!(settings.any_enabled());
		assert_eq!(
			run(&[standup.clone()], &settings, &PlaceSettings::default()).len(),
			1
		);
		settings.events.enabled = true;
		standup
			.details
			.options
			.update(Action::CategoryDefault(true));
		standup
			.details
			.options
			.update(Action::Minutes(0, "10".into()));
		assert_eq!(
			run(&[standup.clone()], &settings, &PlaceSettings::default()).len(),
			1
		);
		standup
			.details
			.options
			.update(Action::CategoryDefault(false));
		standup.details.options.update(Action::Remove(0));
		assert!(run(&[standup], &settings, &PlaceSettings::default()).is_empty());
	}

	#[test]
	fn categories_follow_what_the_event_is_and_can_be_switched_off() {
		let block = event("deep work", APP, at(10, 0));
		let mut habit = event("stretch", APP, at(11, 0));
		habit.details.habit = true;
		let mut settings = enabled();
		settings.habits.enabled = false;

		let due = run(&[block, habit], &settings, &PlaceSettings::default());

		assert_eq!(due.len(), 1);
		assert_eq!(due[0].category, Category::TimeBlocks);
		assert_eq!(due[0].at, at(10, 0));
		assert_eq!(due[0].body, "Now · 10:00 – 10:30");
	}

	#[test]
	fn past_all_day_finished_and_duplicate_events_are_skipped() {
		let past = event("past", "work", at(7, 0));
		let mut all_day = event("holiday", "work", at(0, 0));
		all_day.all_day = true;
		let mut done = event("done", "work", at(12, 0));
		done.completed = true;
		let lunch = event("lunch", "work", at(12, 0));

		let due = run(
			&[past, all_day, done, lunch.clone(), lunch],
			&enabled(),
			&PlaceSettings::default(),
		);

		assert_eq!(due.len(), 1);
		assert_eq!(due[0].event_id, "lunch");
	}

	#[test]
	fn travel_is_reminded_before_leaving() {
		use crate::places::{Place, SavedRoute, TravelMode};

		let place = |id: u64, name: &str| Place {
			id,
			name: name.to_owned(),
			address: format!("{name} street"),
			place_id: String::new(),
			lat: 0.0,
			lng: 0.0,
			favorite: false,
		};
		let mut places = PlaceSettings {
			home: Some(1),
			places: vec![place(1, "Home"), place(2, "Gym")],
			..PlaceSettings::default()
		};
		places.routes.push(SavedRoute {
			from: 1,
			to: 2,
			mode: TravelMode::default(),
			seconds: 20 * 60,
			meters: 5000,
		});
		places.event_places.insert("gym".to_owned(), 2);

		let due = run(&[event("gym", "work", at(18, 0))], &enabled(), &places);
		let travel: Vec<_> = due
			.iter()
			.filter(|due| due.category == Category::Travel)
			.collect();

		assert_eq!(travel.len(), 1);
		assert_eq!(travel[0].title, "Leave for gym");
		// 20 minutes on the road and five more to get going.
		assert_eq!(travel[0].at, at(17, 35));
	}

	#[test]
	fn multiple_alarms_keep_their_times_sounds_and_switches() {
		let mut settings = enabled();
		settings.use_calendar_reminders = false;
		let alarm = |minutes_before, tone, enabled| Alarm {
			minutes_before,
			sound: Sound::Tone { tone },
			enabled,
		};
		settings.events.alarms = vec![
			alarm(60, Tone::Bell, true),
			alarm(0, Tone::Knock, true),
			alarm(-60, Tone::Kalimba, true),
			alarm(5, Tone::Bell, false),
			alarm(0, Tone::Knock, true), // Exact duplicates notify only once.
			alarm(0, Tone::Bell, true),  // Different sounds at the same time survive.
		];
		let due = run(
			&[event("standup", "work", at(10, 0))],
			&settings,
			&PlaceSettings::default(),
		);
		assert_eq!(due.len(), 4);
		assert_eq!(due[0].at, at(9, 0));
		assert_eq!(due[0].sound, Sound::Tone { tone: Tone::Bell });
		assert_eq!(due[3].at, at(11, 0));
		assert_eq!(
			due[3].sound,
			Sound::Tone {
				tone: Tone::Kalimba
			}
		);
		assert!(due[3].body.starts_with("Started 1 h ago"));
		// Desktop polls after the event has already started too.
		let later = plan(
			&[event("standup", "work", at(10, 0))],
			&Context {
				settings: &settings,
				calendar: &CalendarSettings::default(),
				places: &PlaceSettings::default(),
				app_calendar: APP,
				time_format: TimeFormat::TwentyFourHour,
			},
			at(10, 59),
			at(11, 0),
		);
		assert_eq!(later.len(), 1);
		assert_eq!(later[0].at, at(11, 0));
	}

	#[test]
	fn single_alarm_settings_migrate_and_empty_lists_stay_empty() {
		let old: CategorySettings = serde_json::from_value(serde_json::json!({
			"enabled": false, "minutes_before": 90, "sound": {"kind": "tone", "tone": "knock"}
		}))
		.unwrap();
		assert!(!old.enabled);
		assert_eq!(old.alarms.len(), 1);
		assert_eq!(old.alarms[0].minutes_before, 90);
		assert_eq!(old.alarms[0].sound, Sound::Tone { tone: Tone::Knock });
		let json = serde_json::to_value(&old).unwrap();
		assert!(json.get("minutes_before").is_none());
		assert_eq!(json["alarms"][0]["sound"]["tone"], "knock");
		let empty: CategorySettings =
			serde_json::from_str(r#"{"enabled":true,"alarms":[]}"#).unwrap();
		assert!(empty.alarms.is_empty());
		let mut settings = enabled();
		settings.use_calendar_reminders = false;
		settings.events = empty;
		assert!(
			run(
				&[event("standup", "work", at(9, 0))],
				&settings,
				&PlaceSettings::default()
			)
			.is_empty()
		);
	}

	#[test]
	fn sound_keys_change_with_the_sound_and_are_safe_ids() {
		let a = Sound::Device {
			name: "A".into(),
			uri: "content://media/1".into(),
		};
		let b = Sound::Device {
			name: "A".into(),
			uri: "content://media/2".into(),
		};
		assert_ne!(a.key(), b.key());
		for sound in Sound::builtin_choices().into_iter().chain([a, b]) {
			assert!(
				sound
					.key()
					.chars()
					.all(|c| c.is_ascii_alphanumeric() || c == '_')
			);
		}
	}

	#[test]
	fn settings_round_trip_through_toml() {
		let mut settings = enabled();
		settings.events.alarms[0].sound = Sound::Tone {
			tone: Tone::Kalimba,
		};
		settings.sleep.alarms[0].sound = Sound::Device {
			name: "Bell".into(),
			uri: "/usr/share/sounds/bell.oga".into(),
		};
		settings.habits.alarms[0].sound = Sound::Silent;

		let text = toml::to_string(&settings).unwrap();
		let parsed: ReminderSettings = toml::from_str(&text).unwrap();
		assert_eq!(parsed, settings);

		let partial: ReminderSettings = toml::from_str(
			"enabled = true\n[events]\nsound = { kind = \"tone\", tone = \"rise\" }",
		)
		.unwrap();
		assert!(partial.enabled);
		assert_eq!(
			partial.events.alarms[0].sound,
			Sound::Tone { tone: Tone::Rise }
		);
		assert!(partial.events.enabled);
		assert_eq!(partial.sleep.alarms[0].minutes_before, 30);
	}
}
