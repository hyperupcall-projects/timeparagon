# TimeParagon

The mobile application has full pages for Do, Plan, Tasks, Habits and Settings,
with editors and other tools opening in sheets:

- In Day and Multi-day, hold a timed event or time block to select it. Drag
  its body to move it with its duration intact (including between visible days),
  or drag the circular top/bottom handles to change just the start/end. Times
  snap to five minutes; tap elsewhere to dismiss the handles. A gesture changes
  only that occurrence; use the editor to change a repeating series.
- In Do, Day and Multi-day, hold an empty part of the timed grid to draw a gray
  one-hour range. Drag it to move it (including between visible days) or drag its
  handles to change the start and end, then press **Confirm time** to add a task,
  event, time block or night at that time. **Cancel** or a tap on the grid discards
  it; scrolling and pinching keep it.
- Pinch with two fingers on the timed grid to zoom in or out, in Do, Day or
  Multi-day. The time under your fingers stays in place. Zoom changes the
  spacing between hours and is kept when switching days or views until the app
  closes; text and controls keep their normal size. **View → Other → Zoom**
  also offers **Zoom in**, **Reset zoom** and **Zoom out**.
- Adding tasks (with the desktop's quick-add keywords), events and time blocks.
- Notes, with Markdown, colors and connections, kept as Markdown files in the
  notes directory chosen on each device.
- Search and filters for the day.
- In an event’s **Other → Hidden** section, save **Hide from day view** to hide
  it from every calendar view until local midnight. **View → Other** lists all
  events hidden today, with **Unhide** buttons.
- **Do**, **Plan** (Day, Multi-day, Month or Schedule), **Tasks**
  with its **Unfinished**, **Inbox**, **Today** and **Backlog** lists,
  **More** and **Settings**.
- **Settings → Preferences** has the desktop's time formats, first day of the
  week, days shown in week view, end-of-day hour, distance units and themes.
  Settings fills the page below the navigation, just like Do and Tasks.
  Preference changes save immediately; theme is chosen separately on each device.
- Joining meetings and answering invitations.
- The notepad and daily brain dumps, shared through Turso. **More → Brain dump**
  lists every page newest first, with dated previews and search across text and
  dates. **Add today** opens today's page; tap a date or **Edit** to change an
  older page. The editor saves as you type and offers **Delete**.
- The habit tracker, with the desktop's features: the list with sections, sorting
  and filters (hold a row to drag it in manual order), each habit's page with its
  charts, notes and calendar events, the add and edit form, the day dialog with
  its logs, archiving, deleting and CSV export (to the Download folder).
- Alarms (**More → Alarms**): add, edit and delete dated alarms with a label and
  sound. **Actions → Set alarm**, or **Add alarm** in the Alarms sheet, opens a
  purple needle on the calendar. Drag it to the exact minute or tap a time,
  then press **Set alarm** in the bottom bar to confirm; **Cancel** discards the
  selection. One finger still scrolls away from the needle, and two fingers
  pinch to zoom while choosing. Saved alarms appear as purple needles on the
  calendar. Tap one to change its time, label, notification, sound and flash
  settings, or to delete it. Alarms sync through Turso and appear on the
  desktop calendar. Android
  delivers them as notifications, including while the app is closed; notification
  permission is required. Built-in sounds work on both devices; desktop audio
  files use Android’s default sound on the phone. Flash, volume, repeat and
  window-raising settings apply on desktop.
- Sleep, with the desktop's features: the weekly schedule (**Settings → Sleep**),
  adding a night (**+ → Sleep**), editing a night's times for that night, that
  weekday from then on, or all days of the week from then on, and its actual sleep.
  **Go to bed** and **Wake up** are on the night and in its editor. While
  sleep is being timed, a strip under the navigation says when you will wake up
  for your target; its **More info** shows how long you have slept, the wake-up
  times for 6 to 9 hours and the target, and **Wake up**. Android also shows an ongoing
  notification with a running clock, replaced by how long you slept once it is
  finished.
- **Settings → Sleep → Sleep alarms**, below the weekly schedule: multiple wake-up
  alarms with settings shared with the desktop and ringing on the phone. Each
  can ring before/on/after wake-up, with a device alarm tone or audio file and
  its own volume. Setup offers the required notification/exact-alarm
  access. Native Android scheduling works with the app closed and restores
  alarms after reboot. A ringing alarm shows a full-screen **Dismiss alarm**
  button on the lock screen when full-screen access is allowed. See [Sleep alarms](../docs/sleep-alarms.md).
- **Sleep automations** schedules Android mode changes separately for **Go to bed**
  and **Wake up**. Choose **TimeParagon Bedtime**, **Alarms only**, or **Off**.
- Reminders for events, tasks, time blocks, habits, sleep and travel, with
  multiple alarms and individual timing, sounds and enable switches (see [docs/reminders.md](../docs/reminders.md)).
- Travel (**More → Travel**), with the desktop's Travel page: the saved locations,
  which can be renamed, the day's connections and all connections. Each trip has a
  walk, bike or car method, and tapping it shows its route time, **Recalculate** and
  **Open in Maps**. Trips are worked out with Mapbox and shared with the desktop.
- People (**More → People**): search the contacts of the Google account the
  calendar is signed in with, and its Workspace directory, then edit a
  contact's name, company, emails, phones, addresses, websites, labels and
  notes. A directory entry can be added to your contacts. The desktop's extra
  Google accounts stay on the desktop, as the phone has no secure store for
  their tokens yet.

Alarms, habits, the notepad, brain dumps, projects, work sessions and most
settings (calendars, places, reminders, the sleep schedule, …) sync through the
Turso server configured in **Settings → Database sync** on each device. The URL
is the `database_sync.url` device setting, which stays on the device; a blank
URL disables sync. Each device needs network access to that server. Changes save locally
when offline and retry automatically. Local data stays in the data directory,
because Android may empty an app's cache.

On upgrade, existing records are enrolled transactionally in place. No phone
backup is created. `timeparagon.sqlite3` remains the app/widget database, and a
private `turso/replica.db` stores the native sync replica and its sidecars. Never
copy a replica or its sync metadata to another device; enroll that device's own
SQLite database instead. Edits and superseded versions remain in the SQLite
journal and on the server. Export them with:

```sh
cargo run -p timeparagon-core --example database_history -- /path/to/timeparagon.sqlite3 /new/path/history.json
```

Only one process per device opens the Turso replica. The desktop dock, panel
and Android widget service continue using SQLite; journal triggers capture
changes from every process. Credentials, theme, calendar/contacts/route
caches and fetch timestamps stay local. Google Calendar and Tasks remain their
own sources of truth. Settings that describe one device (its notes folder, sync
server, window layout and so on) stay on it; see
[Settings](../docs/data-model.md#settings).

These stay on the desktop: the dock and panel, global shortcuts, the
Pomodoro timer, the
extra Google accounts, and the Slack and browser integrations, which reach the phone as
ordinary tasks.

The Add sheet supports voice task input, taking a picture, pasting a copied image,
and choosing screenshots or photos. Recognition uses the desktop's model settings
format and extraction code; configure the servers and models in Settings → AI.
Android voice uses a reachable whisper.cpp server loaded with your desktop Whisper
model. See [Voice and picture input](../docs/voice-input.md#android-input).

Both apps share data and code via the `timeparagon-core` crate:

- the local database at `~/.local/share/timeparagon/timeparagon.sqlite3`, which holds
  the settings, tasks and time-block metadata, cached events, habits and the
  scratch data,
- notes as Markdown files in each device's notes directory,
- on the desktop, the OAuth token in `~/.local/state/timeparagon/secrets.json`,
  kept out of the database,
- the calendar sync and Google Tasks code in `core/`.
- the palettes, radii and shadows in `core/src/theme/`, which reach this app as
  CSS variables through `dioxus/src/style.rs`.

## Usage

Be sure to install the development dependencies:

```sh
sudo apt-get -y install webkit2gtk-4.1 gtk+-3.0 libxdo-dev
```

### Desktop

To test the desktop builds of Dioxus:

```sh
cargo run -p timeparagon-dioxus
```

### Android

```sh
./scripts/build-android.sh
```

Useful options:

```sh
# Emulator build
./scripts/build-android.sh --abi x86_64

# Release profile, signed with your own keystore (see below)
TIMEPARAGON_KEYSTORE_BASE64=$(base64 -w0 ~/keys/timeparagon.jks) \
TIMEPARAGON_KEYSTORE_PASSWORD=... \
./scripts/build-android.sh --release

# Build, install and launch on a connected device
./scripts/build-android.sh --install
```

The APK is copied to `dist/timeparagon-<abi>-<profile>.apk`. Its `versionName` is the
version in the root `Cargo.toml`, and its `versionCode` is
`major * 1000000 + minor * 1000 + patch`.

The default (debug) APK is debuggable and debug-signed: use it for development
only. `--release` builds Gradle's release variant, signs it with the keystore
given by `TIMEPARAGON_KEYSTORE_BASE64` (base64-encoded) and
`TIMEPARAGON_KEYSTORE_PASSWORD` with the fixed `timeparagon` key alias (the key
uses the keystore password), and fails
unless the result is non-debuggable and not signed with the Android debug key.
Create a keystore once with `keytool -genkeypair -v -keystore
~/keys/timeparagon.jks -alias timeparagon -keyalg RSA -keysize 4096 -validity
10000` and keep it outside the repository. Passwords must avoid the characters
`" ' \` $ \ & < > =`. The signing block is added to `dioxus/Dioxus.toml` only
while the build runs.

The manifest is `dioxus/AndroidManifest.xml`. It disables Auto Backup. Android
tokens are encrypted with AES-256-GCM using a non-exportable Android Keystore
key. Only ciphertext is stored in `getNoBackupFilesDir()`, which also excludes
tokens from device-to-device transfer independently of manufacturer backup
behavior. Plaintext tokens from older installations are migrated after the
encrypted replacement has been saved, then removed along with old temporary
files. Encryption/decryption failures never fall back to plaintext storage;
if the key becomes unavailable, connect Google again. Desktop token storage
continues to use the existing private token file.

Release verification checks that the APK's signer matches the configured
keystore certificate, and fails if APK inspection or signature verification
fails. Keystore settings must be single-line values. Signing configuration
and generated files are restricted to the build user while building, and
concurrent builds are rejected while signing settings are in use.

### Build requirements

- Android SDK with `platform-tools`, `platforms;android-34` and
  `build-tools;34.0.0`
- An Android NDK (`ANDROID_NDK_HOME`, `NDK_HOME`, or `$ANDROID_HOME/ndk/...`)
- Java 17 to 21 for `--release` (the Android Gradle plugin's lint fails on JDK 24+); any
  Java 17+ for debug builds
- Rust Android targets (installed by the script with `rustup` when needed)
- `dx` from Dioxus CLI 0.7:

  ```sh
  cargo binstall dioxus-cli@0.7.11
  ```

The Android build does **not** compile iced or any desktop-only crates; it uses
`timeparagon-core` only.

### Config on the device

Nothing is embedded in the APK: no config, client ID or secret. On first
launch the app asks for the Google OAuth client ID and secret and saves them to
the settings in its database, in private storage readable only by the app:

```text
/data/user/0/dev.kofler.timeparagon/files/data/timeparagon/timeparagon.sqlite3
```

After **Save and connect**, sign in with Google in the browser. Once database
sync is set up, the settings made on the desktop (the OAuth client, calendars,
task lists, places, reminders, …) arrive on their own. A `config.toml` an
older version left in `files/config/timeparagon/` is imported once and renamed
`config.toml.imported`.

The app sets `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME` and `XDG_CACHE_HOME` to
its Android internal storage before starting, so the shared data layer uses
the same relative layout as it does on desktop.

### Settings and data sync

Turso is required for shared data sync, including habits, projects and
settings. Notes are files and are not synced through Turso. Both apps notice
settings changed by another process or by sync and reload them; they do not
upload or download settings through Google Drive, and Google sign-in does not
request Drive access.

To remove a previously granted Drive permission, revoke the app's access in
[Google Account connections](https://myaccount.google.com/connections), then
connect Google again in the updated app on each device. Changing the requested
scopes does not revoke existing tokens.

### Layout

**Do** shows the day's calendar,
with the day picker, **View** (the Calendars, Filter and Other tabs) and **Actions**
(Sync now) at the left; the picker's ● goes back to today. **Filter** follows
the desktop's Search filters, Event filters and Detail filter sections,
including **Show details by visibility**, which draws non-public entries as
**Private**. **Plan** plans the
period named on it, and its ▾ chooses Day, Multi-day or Month. Planning
shows a day schedule, two or three schedules side by side, or the full month.
The compact date strip expands from one week to the whole month. Selecting a
date changes the schedules below it. In Month, tapping a date opens its day;
the Month button above the schedule returns to the full month. **Tasks** shows the Unfinished, Inbox, Today and Backlog
lists beneath the navigation. The lists take the same tasks as the desktop's and save the same
sort settings; Backlog has a picker on each task for its planning horizon in
place of dragging. At widths above 820px, Tasks keeps the grid beside
its list. **More** is a set of picture tiles: **Notepad**, **Habits** beside **Notes**,
**People**, **Travel** beside **Brain dump**, **Alarms**, and **Logs** (what database sync
did and each change sent to Google, and whether it was saved). Life stays on the desktop.

## What the day view shows

- **All-day events** from every visible calendar, in the left rail.
- **Every Google Task for the day** on a visible list, grouped by task list. Completed and
  ignored tasks stay visible with their status, estimate, and a link to the
  time block they belong to.
- **The timed grid** with calendar events and time blocks, using the same
  overlap packing and end-of-day boundary as the iced app.
- A live **current-time needle**, automatic scroll to now, day navigation,
  manual refresh, and a refresh every two minutes.
- Tapping a **time block** opens a popup listing **every task assigned to that
  block**, in planned order, with each task's list, status and estimate, and the
  block's total planned time against its capacity. Tasks can be opened, removed
  and added there, and **Edit block** edits the block itself.

Do, Plan and agenda sheets read their data from SQLite first. Successfully
fetched empty days are cached too; opening another date fetches its missing
range. Completed fetches save on the worker even if you leave the view, and
cached views remain available offline. The app checks every two minutes using
the desktop's Calendar sync tokens and Google Tasks `updatedMin` timestamps. Those checks update the local copy for all
covered dates, including dates outside the current view. The widget also saves
its fetched days to SQLite, whether or not reminders are enabled.

## Editing

Tapping anything else on the day opens a sheet with the same fields as the iced
details pane. It writes through the same code in `timeparagon-core`, so both apps
behave alike.

- **Tasks** save each field as it changes: title, description, projects, estimate,
  due date and time, deadline, labels, priority and location. A task with an
  estimate lasts that long, so its time asks only for a start. Complete, ignore,
  triage, move to inbox or backlog, and delete are at the foot of the sheet.
- **Events and time blocks** stage their title, description, times, projects,
  labels, repeat rule, notifications, availability and visibility until **Save**.
  A recurring event can save or delete one occurrence, that one and later ones,
  or the whole series. A block's tasks are laid out again from its new start.
- **Habits** edit like events, keep their length when moved, and can be marked done.
- **Sleep** edits its start, wake-up time and whether each is estimated.
- **Locations** apply at once, from saved places or a Mapbox search. Searching
  needs the Mapbox token from the iced app's settings, which arrives with the
  synced config. A newly chosen place is added to that config too.

The **↻** button lists every habit, whichever day it next falls on, and opens
each in the same sheet. Creating items, and managing the project list, stay in
the iced app.

Time blocks are read from the app's single TimeParagon calendar
(`calendar.app_calendar`, discovered from the calendar list). A block referenced
by a task's metadata is still recognized even if the id changes.

## Home-screen widget (Android)

Add **TimeParagon → Day** from the launcher's widget picker. It shows today's
timeline, scrolled to the current time, with a live now line. Overlapping items
share columns, and when too many overlap for the widget's width the rest collapse
into a **+N** box. A time block lists its tasks beside its title, or under it on a
narrow widget, with unfinished tasks first and **+N more** when they do not fit.
All-day events and tasks without a time or block are chips above the timeline.
Tapping anything, including **+**, opens the app for now.

A widget cannot host the WebView, so it is native Kotlin in `android/`. `dx` has no
option for extra Android sources, so `scripts/build-android.sh` copies them into
its generated project before building. A plain `dx build --android` fails on a
clean tree, because the manifest names the widget's resources.

- `src/widget.rs` writes `files/widget-day.json`. The app does so whenever it shows
  today, and `WidgetRefreshService` syncs about every 30 minutes while it is closed,
  in a separate `:widget` process.
- The snapshot includes the saved theme preference and is also updated on theme
  changes, retaining the cached day. Kotlin reads only this atomically replaced
  JSON file; all database access goes through Rust's SQLite library. System theme
  choices follow Android's current light/dark setting when the widget renders.
- `DayRenderer.kt` draws the day and hands the widget's `ListView` one bitmap per
  hour, because `RemoteViews` cannot place a view at a time of day on API 24.
- Without Google sign-in nothing is synced, and the widget asks you to open the app.

## Notes

- Only the Dioxus crate enables the desktop/mobile renderers; the root
  workspace defaults to the iced package (`default-members = ["."]`).
- **View → Calendars** which switches Google calendars,
  task lists and TimeParagon event kinds on or off. It saves to the shared
  `calendar.sources` settings. Tasks inside a time block's popup stay visible.
- **Settings** edits the theme, first day of the week, database sync,
  reminders and the Google client ID and secret. Other settings are edited
  in the iced application; this crate reloads the settings when they change.

## App structure

`src/app/mod.rs` composes the mobile app and provides small state handles for
sibling components. It does not read reactive values while rendering. Keep new
subscriptions in the component or service that uses them:

- `navigation.rs` owns page navigation, panel visibility and calendar selections.
- `polling.rs` observes local changes and runs the refresh/day-rollover timers.
- `calendar_state.rs` reconciles fetched and cached days, derives display models,
  follows event links and publishes widget/reminder updates.
- `calendar_view.rs` renders the day, planner, headers and warnings;
  `sheets.rs` composes calendar and auxiliary sheets.
- `authentication.rs`, `settings.rs` and `sleep_controls.rs` own their respective
  workflows. Form drafts live in the open form. Sign-in, full-sync and sleep
  callbacks have session lifetime so dismissing a sheet does not cancel them.

The state handles contain separate signals rather than a single app-wide signal.
A sync log update therefore wakes its consumers without redrawing navigation or
rebuilding the day model. Calendar data lives below the workspace boundary, so
settings and background status consumers do not subscribe to calendar fetching.
