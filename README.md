# TimeParagon

Easily manage and track your life with a single app. It is designed to improve life satisfaction and minimize friction points in productivity workflows

## Tour

This section shows the main user interfaces. The screenshots are oudated.

First, docked mode:

![Dock view](./assets/timeparagon-dock.png)

It's the feature that I love the most. Your day is always at a glance. You can still hover over and view information about events and tasks.

But, you'll typically plan the day within the larger panel:

![Day view](./assets/timeparagon-schedule.png)

Editing details for events, tasks, time blocks, and more is done within a popup overlay:

![Day view](./assets/timeparagon-overlay.png)

Of course, there's also week, 2-week, and month views:

![Week view](./assets/timeparagon-week.png)

## Feature Summary

- Intuitive to use.
- Connect the calendar's events, tasks, time blocks, habits with both your life's goals and objectives, and your current projects.
- Special _time block_ and _habit_ "events" to group tasks for deep work and to manage recurring chores on the calendar.
- UI to intentionally plan and reflect the day, week, or month.
- Opens/closes applications in desktop based on current event/task (TODO). 

## Features

- Stays out of your way during work, but is easily accessible when needed.
	- Toggle between "docked" and "panel" mode as shown above (<kbd>Super+F</kbd>).
	- Toggle between fully hiding and showing the app (<kbd>Super+Shift+F</kbd>).
	- Takes up full screen when showing lots of data.
	- Configure dock or panel to either show above existing apps or take up space.
	- Configure widths of dock, panel, and side overlays.
- **View your time:**
	- By day, week, 2 weeks, or month.
	- Allow zoom in and zoom out on day/week views.
	- Toggle visibility of Google Calendars, Google Task Lists, and TimeParagon-specific event categories.
	- Hide individual events from every calendar view until midnight; restore them sooner from View → Other.
	- Apply custom search or filter:
		- Show only events that satisfy a filter, like string search, time of day, project, availability, public visibility, location, and more.
- **Manage your calendar:**
	- Manage the standard event metdata, plus projects, tags, and notes.
	- _All event types support an "All-day combined" option._
	- Improved location handling:
		- Estimate and visualize travel time and distance based on event locations.
		- Open locations or trip in Google Maps or OpenStreetMap.
	- **Events:**
		- Create Google Meet and Zoom meetings; manage guest lists.
		- Show join buttons for Google Meet and Zoom meetings.
		- Send replies to [event invitations](https://support.google.com/calendar/answer/37135?hl=en&co=GENIE.Platform%3DDesktop).
	- **Time blocks:**
		- Like a regular event, but has special interface for planning and focusing for many tasks or deep work.
		- Easily add/remove tasks to the time block.
		- Drag a task or habit on the calendar onto a time block to put it in. One that repeats asks whether this one, this and following, or all of them go in.
		- Has special focus mode:
			- Area to brain dump.
			- Automatic pomodoro timer.
			- Record distractions into chosen "negative" habits.
	- **Sleep:**
		- Plan sleep times, just like events.
		- Record and visualize sleep duration and quality (TODO) over time.
		- Link wake-up alarms directly to sleep event; customize offset and alarm around.
		- Includes automations to change phone mode (ie. Do not Disturb), on sleep or wake times.
- **Capture and manage tasks**:
	- Manage standard task metaddata like priorities, projects, and estimated duration.
	- Create tasks:
		- By text input
			- Supports [Todoist keywords](https://www.todoist.com/help/todoist/features/use-task-quick-add-in-todoist-va4Lhpzz).
			- Supports pasting Gmail URLs
		- By speaking.
		- By uploading, pasting, or taking a picture.
		- By pasting text, such as an email or message, to find every event in it.
		- From the browser extension, when on a web page
		- From the Slack app, for a specific message
	- Inbox section for new tasks that have yet to be triaged.
	- Unfinished section for uncompleted, past tasks that need to be reprioritized or rescheduled.
	- Today section for current-day tasks without a due time.
	- Segmented backlog section for deferring tasks to next week, next month, and so on.
	- Schedule tasks:
		- Manually assign tasks to a day, time, or time blocks.
		- _Automatically project tasks from a non-temporal, grouped and ordered list of tasks to the day's available time blocks (TODO)._
	- Handle long-running or multi-step/subtasks (TODO).
		- Plan to do one task, but turns out, I have to do something smaller, and defer the original task. Easily do that.
		- Tasks that may be done over multiple days/time blocks (TODO).
		- When recording during time block, already have multiple recorded sessions. Can cancel which removes task from todo, but keeps history (TODO).
		- But, also keep track of subtasks (TODO?).
		- Waiting for reply email (waiting-for tag), once reply, put back in to-do but if not, wait until date to do so. or AI to detect.
- **Track and direct your life:**
	- Organize goals, objectives, and projects under a life area, each with a Markdown vision.
	- **Set goals:**
		- Aspirational or high-level goals, not bound to a particular way of achieving them.
		- Record why each one matters, and mark it achieved, paused or dropped.
	- **Set objectives:**
		- Connected to a goal, specifying specifically how it will be achieved, usually like SMART goals, or OKRs.
		- Give them a start and due date, or pick "by end of week/month/quarter/year".
		- Measure them by a number with data entry, by milestones, or by the strength of their habits.
		- Pin them, see when they are due in timeline (???).
		- See whether each is on track, behind or overdue.
  - **Manage and track habits:**
  	- Like a regular calendar event, but colored differently and supports data tracking.
  	- Distinguish between habits that should be done, or avoided.
  	- Allow adding data to habits.
  	- Allow connecting habit to specific objectives like weight loss.
  - **Built-in routines:**
    - Purpuse-built UIs for planning, reflection, and reorienting.
    - Plan the day, week, or month; connect planned tasks to daily, weekly, and monthly objectives.
    - Reflect on the day, week or month; view highlights and statistics like tasks done, focus time, mettings, and habits.
    - Reorient on the day's tasks, recognize what got done, and what's left. Triage, assign, or sort the unfinished, inbox, and today's tasks.
    - Grounding (meditation), Briefing (new email, slack) (TODO)
  - **Focus:**
    - See what the focus of the day/week/month is (TODO).
- **Manage projects:**
	- Groups related events, tasks, notes, autolaunchers, objectives, and goals.
	- View as list, kanban, or calendar (TODO).
	- During events and tasks associated with a project, easily launch and position the apps/windows necesssary to do the work (TODO).
	- Connect folders and files on file system to project (TODO).
	- Allow voice recording ideas related to project, and AI process into summary that might be general idea, or actual task (TODO).
- **Notes:**
	- Associate notes with any entity.
	- Stored locally for syncing with [Syncthing](https://syncthing.net).
- **Project sessions:** (TODO)
	- _Configure presets of applications and their positions for easy launching per project (TODO)._
- **Remember people:**
	- Browse and edit contacts from Google accounts and Google workspace directories.
	- Associate people with events, tasks, and projects (TODO).
	- One-click contact methos for email, Slack (TODO).
- **Integrations:**
	- Slack
	- WebExtension
	- Gmail
- **Track data:** (TODO)
	- Journaling (voice to text)
	- Project allocation
	- Deep deep work/Distractions
	- locations been
	- Location and exercise
	- Food?

## Documentation

See [Documentation](./docs/index.md) for more details.
