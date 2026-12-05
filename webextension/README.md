# TimeParagon browser extension

The toolbar button opens a small form with **Add to inbox**. The title is
prefilled with the page's title, and you can edit it and add a description
before sending. The page's URL is always attached to the task. The extension
deliberately sets only the title and description: due dates, deadlines and
estimates are chosen in the app once the task is in the inbox.

The toolbar and extension icons use the same hourglass artwork as the Iced
application, resized from `../assets/noto-hourglass-done.png` to 16, 32, 48 and
128 pixels. Reload the extension after updating its icons.

The popup is painted with the colors of the theme the TimeParagon app is currently
using: it asks the native host for them (the `theme` command) and applies them
as CSS variables, so it matches the app even after you switch themes. Its
surfaces, edges, corner radii, shadows and filled-button shades follow the app's
shared controls, so it reads as another floating card from the same app.

The form sends the task to the `timeparagon webextension` native host. The host
reads a Gmail link for its subject (the same way a pasted link is read in the
app), then asks a running TimeParagon panel or dock to write the task. The shape
that is on screen is asked first, so the task appears there immediately; the
other shape catches up on its next sync. If no TimeParagon process is running,
the host writes to Google Tasks itself and waits for Google's answer before it
exits, so the task is not lost with the short-lived host.

The popup shows **Success!** with the new task, or the error and the complete
debug trace if anything fails.

## What each field becomes

| Field | Stored as |
| --- | --- |
| Title | The task's title (the page title is prefilled; a Gmail link's subject replaces a blank or bare-link title) |
| Description | The task's notes, with the page's URL appended |

## 1. Build TimeParagon

```sh
cargo build --release
```

## 2. Load the extension

### Chrome, Chromium, Brave, Edge, Vivaldi

1. Open `chrome://extensions` (or the equivalent page).
2. Turn on **Developer mode**.
3. Choose **Load unpacked** and select this `webextension/` directory.

The `key` in `manifest.json` pins the extension ID to
`ebhljjjdkfmgagkochllhjanjncnedlo`, so the native host manifest can name it
without asking Chrome for the ID.

### Firefox

1. Open `about:debugging#/runtime/this-firefox`.
2. Choose **Load Temporary Add-on** and select `manifest.json` in this
   directory.

Firefox identifies the add-on as `timeparagon@example.org`.

## 3. Register the native host

```sh
./webextension/install.sh
```

It writes:

- a wrapper at `~/.local/share/timeparagon/timeparagon-webextension` that runs
  `timeparagon webextension` (browsers cannot pass arguments to a native host);
- `com.timeparagon.webextension.json` under the Chrome-family
  `NativeMessagingHosts` directories and under
  `~/.mozilla/native-messaging-hosts`.

If the binary is not on `PATH`, set `TIMEPARAGON_BIN`:

```sh
TIMEPARAGON_BIN="$PWD/target/release/timeparagon" ./webextension/install.sh
```

Restart the browser after installing the host manifest. Chrome reads native
host manifests at startup.

## How it fits together

```
popup.js
  ├─ chrome.runtime.sendNativeMessage("com.timeparagon.webextension", {command:"theme"})
  │    └─ timeparagon webextension          (the app's chosen theme as hex colors)
  └─ chrome.runtime.sendNativeMessage("com.timeparagon.webextension", {command:"add-to-inbox", …})
       └─ timeparagon webextension          (length-prefixed JSON on stdin/stdout)
            ├─ integrations::recognize/fetch  (Gmail subject)
            ├─ ipc::SIDEBAR / DOCK            (running app writes the task)
            └─ inbox::add_blocking            (fallback when the app is closed)
```

The native host only talks to the main binary for the write; it never opens a
window or changes visibility. The main binary still owns the desktop panel and
dock.

## Troubleshooting

- **"Specified native messaging host not found"**: run `install.sh`, check that
  the manifest path exists, and restart the browser.
- **"Access to the specified native messaging host is forbidden"**: the
  extension ID in `native-messaging-host.chrome.json` does not match the loaded
  extension. The pinned ID is `ebhljjjdkfmgagkochllhjanjncnedlo`; if you
  replaced the `key`, pass `CHROME_EXTENSION_ID=...` to `install.sh`.
- **The popup shows an error and a trace**: the trace names every stage,
  including which IPC socket was tried and what Google answered. Copy it with
  the **Copy debug info** button.
