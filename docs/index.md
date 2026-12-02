# Documentation

## Overview

TimeParagon is a super app for managing your life. The app is designed to:

- Improve life satisfaction.
- Maximize flow state.
- Minimize friction points within productivity workflows.
- Minimize context-switching between apps.

It:

- Encodes some of the [most popular](https://www.todoist.com/productivity-methods) [productivity methods](https://www.todoist.com/inspiration/personal-productivity-methods#biological-primetime) in its interface.
- Implements ideas from [Sunsama](https://www.sunsama.com), [Loop Habits](https://github.com/isoron/uhabits) and [Griply](https://griply.app).

## Basic Requirements

To use this app effectively, you must:

- Use [KDE Plasma Linux](https://kde.org/plasma-desktop) and Android.
- Have an "always-on" Linux server connected to both desktop and phone.
- Tolerate using a 200,000 SLOC vibe-coded monstrosity.
- Attend to events complete tasks that have been scheduled.

## Installation

There's currently two implementations of TimeParagon:

- An [Iced](https://iced.rs) desktop application.
- A [Dioxus](https://dioxuslabs.com) mobile application.

Grab a release binary from GitHub or build it yourself:

```sh
# Iced desktop app.
cargo run -p timeparagon --release

# Install Iced desktop app.
./scripts/install.sh

# Dioxus mobile app.
./scripts/build-android.sh

# Dioxus desktop app.
cargo run -p timeparagon-dioxus
```

It is recommended to use [Obtainium](https://github.com/ImranR98/Obtainium) to download the Android app.

CI automatically publishes both the native and Android app when versions are pushed to the repository.

## Setup

To use all features, a bit of setup is required. See [Setup](./setup.md) for step-by-step instructions; the Android app also walks through it on first start.

- [Google Cloud Account](https://cloud.google.com)
	- Required for syncing calendar, tasks, and contact data.
	- Has usable free tier.
- [Turso](https://turso.tech)
	- Required to sync habit, goal, and all other data including cached calendar, tasks, and contact data.
	- Run `turso --sync-server localhost:<INTERNAL_PORT>`; be careful, only bind to localhost since there's no authentication.
	- Has free tier, but project uses free "development mode" sync server.
- [Tailscale](https://tailscale.com)
	- Highly recommended for creating VPN to connect devices with Turso for syncing.
	- Run it like `sudo tailscale serve --bg --https <TAILNET_PORT> <INTERNAL_PORT>`
	- Has very usable free tier.
- [Syncthing](https://syncthing.net)
	- Highly recommended to sync markdown notes between devices.
	- Completely free.
- Google Accounts
	- Highly recommended to fetch metadata from Gmail URLs.
	- Completely free.
- [Mapbox account](https://mapbox.com)
	- Highly recommended to select locations and calculate travel times.
	- Has usable free tier.
- [OpenRouter](https://openrouter.ai)
	- Optional for translating voice and image input to text and extracting calendar/task metadata from text.
	- Costs money.
- [whisper.cpp](https://github.com/ggml-org/whisper.cpp)
	- Optional for translating voice input to text.
	- If used, recommended to compile from source to use machine GPU/NPU.
	- The `ggml-medium.en-q8_0.bin` [model file](https://github.com/ggml-org/whisper.cpp/blob/master/models/README.md) works well for me.
	- Is free, but can be slow, especially on phones.
- [Ollama](https://ollama.com)
	- Optional for translating voice and image input to text and extracting calendar/task metadata from text.
	- Not generally recommended.
	- Is generally free, but can pay for cloud service
- Slack account & Slack app
	- Recommended for adding Slack messages into the inbox.
- Browser extension
	- Recommended for adding website URLs to the inbox
- [Zoom for Google Workspace](https://workspace.google.com/u/0/marketplace/app/zoom_for_google_workspace/364750910244).
	- Highly recommended if you use Zoom.
	- Creating Zoom meetings with API generally not possible, so it opens calendar link in default browser, to be created with Zoom Google Workspace extension

## Product Documentation

AI-generated product documentation:

- [Meeetings](./docs/meetings.md)
- [Notes](./docs/notes.md)
- [Reminders](./docs/reminders.md)
- [Routines](./docs/routines.md)
- [Shortcut Daemon](./docs/shortcut-daemon.md)
- [Voice input](./docs/voice-input.md)

## Technical Documentation

AI-generated technical documentation:

- [Design Internals](./docs/design-internals.md)
- [Data model](./docs/data-model.md): what is stored where, identifiers, and the shape of every record.
- [Database schema](./docs/database-schema.md): every SQLite table, trigger and JSON column, plus sync internals.
