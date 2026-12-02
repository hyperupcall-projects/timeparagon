# Design Internals

## Architecture

- Desktop app uses [Iced](https://iced.rs) for GUI and mobile app mostly uses [Dioxus](https://dioxuslabs.com).
- Local-first approach; each device has own SQLite database, synced with [Turso](https://turso.tech), which is ran on a separate server.
	- SQLite database contains cache of calendar, task, and other cloud data, and also app-specific data like habit information.
- Uses Google to back calendar, tasks, and contact data.

## Design Constraints

The design of this app is, in part, constrainted by the fact that:

- Google Task API does not allow for reading/writing the time of day of a due date or deadline (only day).
- Google Task API does not allow writing the deadline field (only due date).
- Integrates only with the KDE Plasma desktop environment on Linux.
- The Zoom API is typically completely restricted for organization-managed accounts by administrators.
