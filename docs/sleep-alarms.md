# Sleep Alarms on Android

**Settings → Sleep Alarms** is between **Sleep** and **Travel**. These alarms
are only active on the phone where they are configured. Their settings and
chosen audio files stay on that device, independently of database sync and
ordinary bedtime reminders.

The **ⓘ** beside the title opens a short note about scheduling, recording
wake-up times and phone volume. This information stays hidden until opened.

Each alarm has one compact row, such as **20 minutes before wake up, play
Morning** or **On wake up, play Device default**, with **Edit** on the right.
Press **Add sleep alarm** to add an alarm and open its editor. **Edit** opens
the same popup, with timing, sound, volume, enable/disable, test and delete
controls. Changes save immediately; **Done** closes the popup. Disabled alarms
show **Off** in their row. Choose from TimeParagon's tones, the
phone's alarm sounds, or **Choose audio file…** to open Android's file picker.
Selected files (up to 32 MB) are copied into private app storage, so moving the
original file or losing access to its provider does not break playback. No
permission to read the whole music library is needed.

The volume slider scales that sound against the phone's system alarm volume;
it does not change other alarms or the system volume. **Test alarm** plays it
for ten seconds. The ringing notification has **Stop**, which silences all
currently ringing sleep alarms and records the time you pressed it as that
night's actual wake-up time, rounded down to the minute. **Stop ringing** in
the alarm editor does the same. This works with the app closed and without
a widget. The Stop timestamp is saved on the phone immediately; a background
job applies it to the sleep record and syncs it when a connection is available.
Later alarms for that night are cancelled immediately. An existing actual
wake-up time is preserved. If you did not press **Go to bed**, the scheduled
bedtime is used and remains marked as estimated. Alarms stopped before the
night's sleep start do not record a wake-up.

Test alarms and unattended timeouts do not record wake-up times. Unattended
ringing stops after ten minutes.
Android's alarm volume and Do Not Disturb settings still apply. A sound that
cannot be opened falls back to the phone's default alarm sound.

Wake-up follows the weekly sleep schedule, dated weekday changes, and edits
to an individual night. When sleep is being timed, it follows the time shown
in the sleep strip: the actual start plus the night's target duration.
Finishing sleep cancels the remaining alarms for that night. Each alarm fires
at most once for that wake-up date, even after a clock edit or reboot.

## Permissions and background delivery

Setup's **Notifications** page includes **Sleep alarm access**. Press **Allow
sleep alarms** to grant notification access and, where required, **Alarms &
reminders** access. Adding or re-enabling an alarm automatically checks for
missing access and opens Android's permission prompt or system settings as
needed. Permissions already granted are left alone. The Sleep Alarms list
has no permission status panel or permission-check button.
Android 13+ grants the existing calendar-app `USE_EXACT_ALARM` declaration;
Android 12 uses the special `SCHEDULE_EXACT_ALARM` settings page when needed.

The native scheduler uses `AlarmManager.setAlarmClock` with a `PendingIntent`
per alarm, arms its next occurrence, and advances it when it fires. Weekly
recurrence and dated changes remain available without the UI, a network,
widget or background sync job. A foreground audio service and bounded wake
lock keep the sound playing until Stop or timeout. Alarms are restored after
reboot, app updates, clock/timezone changes and exact-alarm permission grants.
There is no inexact fallback for sleep alarms. Delivery up to five minutes
late is allowed after a restart; older missed alarms are skipped.

The widget's normal sync also refreshes nights edited on other devices.
Those remote edits need to reach the phone before the native plan can use
them. Android cannot deliver alarms with the phone powered off, after the app
has been force-stopped until reopened, or when the required access is denied.
See Android's [alarm scheduling documentation](https://developer.android.com/develop/background-work/services/alarms).

## Can the alarm screen be customized?

Yes. Android supports a full-screen notification intent pointing to a native
Activity with our own layout: colors, background, wake-up information, and
large Stop/Snooze controls. That activity can appear above the lock screen
and turn the display on. This does not require permission to draw arbitrary
overlays on other apps. When the device is unlocked, Android generally shows
an expanded notification instead of taking over the screen. See
[time-sensitive notifications](https://developer.android.com/develop/ui/views/notifications/time-sensitive).

A full-screen alarm UI would additionally declare `USE_FULL_SCREEN_INTENT`.
On Android 14+, check `NotificationManager.canUseFullScreenIntent()` and offer
`Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT` if it is disabled. Users
control that access, and Google Play restricts automatic grants to eligible
calling/alarm apps. Keep the notification's Stop action as the fallback.
See [Android 14's full-screen intent restrictions](https://developer.android.com/about/versions/14/behavior-changes-14#secure-fsi-notifications).

This implementation provides the ringing notification and Stop action; a
custom full-screen activity and screen customization controls are not included.

## Verification

Run the mobile Rust suite with `cargo test -p timeparagon-dioxus`. Native
recurrence has standalone JVM tests for offsets across midnight, independent
alarms, completed nights, dated changes, long-term recurrence, DST and timezone
changes. Run `scripts/test-sleep-alarms.sh` with Kotlin's `kotlinc` on PATH, or
set `KOTLINC` to its executable. Build Android with `scripts/build-android.sh`.

On a phone, verify grants and denials, pick a device tone and an audio file,
set different volumes on two alarms, then schedule alarms with the app closed
and screen locked. Also verify Stop, reboot restoration, revoked exact access,
and finishing or editing a night before its pending alarm fires. Stop a real
alarm with the app closed (also while offline), then verify the original Stop
time appears as actual wake-up after syncing. Verify that test alarms,
timeouts, and Stop with nothing ringing do not finish sleep, and that later
alarms for the finished night stay cancelled.
