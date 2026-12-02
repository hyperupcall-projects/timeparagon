# Sleep alarms

**Sleep alarms** is a subsection of **Settings → Sleep**, below the weekly
schedule, in both apps.
Alarm settings sync between desktop and phone through database sync. Alarms
ring on the phone, following its sleep schedule or current sleep target;
ordinary bedtime reminders are separate.

On desktop, add or edit alarms to change their timing, sound, volume and
enabled state, or delete them. Changes take effect on the phone after sync.
Choose phone alarm sounds and audio files, grant permissions, and test alarms
on the phone. Audio files stay on the phone where they were selected; another
phone that cannot open a selected sound uses its default alarm sound.
Existing phone-local alarm settings are imported automatically once, keeping
their timing, sound and volume. The old file is retained with `.imported` added
to its name.

The **ⓘ** beside the title opens a short note about scheduling, recording
wake-up times and phone volume. This information stays hidden until opened.

Each alarm has one compact row, such as *At T-20m, play Morning* or *At T-0,
play Mobile device default*, with **Edit** on the right. T is the wake-up time:
*T-20m* is 20 minutes before it, *T-0* is on wake-up and *T+5m* is 5 minutes after.
Press **Add sleep alarm** to add an alarm and open its editor. **Edit** opens
the same popup, with timing, sound, volume, enable/disable and delete controls.
On the phone it also has a **Test alarm** button. Changes save immediately; **Done** closes the popup. Disabled alarms
show **Off** in their row. Choose from TimeParagon's tones, the
phone's alarm sounds, or **Choose audio file…** to open Android's file picker.
Selected files (up to 32 MB) are copied into private app storage, so moving the
original file or losing access to its provider does not break playback. No
permission to read the whole music library is needed.

The volume slider controls that alarm's volume independently of the phone's
system alarm volume. While an alarm is ringing, TimeParagon temporarily raises
Android's alarm stream to full scale and scales each ringing sound with a
perceptual curve, then restores the phone's previous alarm volume once playback
stops (or on restart/sync if the service was interrupted). **Test alarm** plays it
for ten seconds. While any sleep alarm is ringing, that same button turns
primary and reads **Stop ringing**; press it to silence the alarm. It follows
what the phone reports, so it returns to **Test alarm** when a test ends by
itself. **Dismiss alarm** on the full-screen alarm, **Stop** in the notification,
and **Stop ringing** in the alarm editor all silence currently ringing sleep
alarms and record the press as the night's actual wake-up time, rounded down to
the minute. This works with the app closed and without a widget. The phone saves
the timestamp immediately. A background job applies it to the sleep record and
syncs it when a connection is available.
Later alarms for that night are cancelled immediately. An existing actual
wake-up time is preserved. If you did not press **Go to bed**, the scheduled
bedtime is used and remains marked as estimated. Alarms stopped before the
night's sleep start do not record a wake-up.

Test alarms and unattended timeouts do not record wake-up times. Unattended
ringing stops after ten minutes.
Playback uses Android's alarm audio stream, so silent/vibrate ringer modes
do not silence it. Grant **Modes access** (access to Do Not Disturb, so
alarms can ring through it) and keep **Alarms** allowed
in every DND, bedtime or other mode you use. During the alarm-access flow,
TimeParagon enables alarm interruptions where Android permits it and requests
DND bypass for the ringing notification. Other interruption categories and
the DND on/off state are preserved. The notification bypass alone does not
unmute the service's audio stream.

The access check reads the effective policy, including active automatic modes
on Android 11+. When an alarm is added or re-enabled, or from Setup, the access
flow also opens DND settings if alarms are still blocked. Apps
targeting Android 15+ cannot relax the global DND policy with this API, so
the user must allow alarms in system settings. Total silence, denied access,
a silent sound selection or a zero per-alarm volume
can still prevent audible playback. No Android app can guarantee sound under
every system configuration. A sound that cannot be opened falls back to the
phone's default alarm sound.

Wake-up follows the weekly sleep schedule, dated weekday changes, and edits
to an individual night. When sleep is being timed, it follows the time shown
in the sleep strip: the actual start plus the night's target duration.
Finishing sleep cancels the remaining alarms for that night. Each alarm fires
at most once for that wake-up date, even after a clock edit or reboot.

## Permissions and background delivery

Setup's **Notifications** page includes **Sleep alarm access**. Press **Allow
sleep alarms** to grant notification access, **Modes access** and,
where required, **Alarms & reminders** access. Adding or re-enabling an alarm automatically checks for
missing access and opens Android's permission prompt or system settings as
needed. The same flow offers full-screen alarm access on Android 14 or later
when it is off. Existing grants are retained. A ready status requires confirmed DND
access, an alarm-allowing policy, notification
access and exact-alarm access. These checks describe the current settings;
they cannot predict a future mode with different restrictions. There is no
permission-check button: the phone's access is checked automatically while
Settings is open, and again when you return from Android's settings. When an
enabled alarm lacks access, a warning under **Sleep alarms** lists what is
missing and how to fix it in Android's settings; the alarm editor shows the same
warning. It disappears once everything is confirmed.
Android 13+ grants the existing calendar-app `USE_EXACT_ALARM` declaration;
Android 12 uses the special `SCHEDULE_EXACT_ALARM` settings page when needed.

The native scheduler uses `AlarmManager.setAlarmClock` with a `PendingIntent`
per alarm, arms its next occurrence, and advances it when it fires. Weekly
recurrence and dated changes remain available without the UI, a network,
widget or background sync job. A foreground audio service and bounded wake
lock keep the sound playing until Stop or timeout. While it rings, the service
keeps a small file with the time its last alarm ends, which the editor's
**Test alarm** button follows; a file left behind by a crash simply expires. Alarms are restored after
reboot, app updates, clock/timezone changes and exact-alarm permission grants.
There is no inexact fallback for sleep alarms. Delivery up to five minutes
late is allowed after a restart; older missed alarms are skipped.

The widget's normal sync also refreshes nights edited on other devices.
Those remote edits need to reach the phone before the native plan can use
them. Android cannot deliver alarms with the phone powered off, after the app
has been force-stopped until reopened, or when the required access is denied.
See Android's [alarm scheduling documentation](https://developer.android.com/develop/background-work/services/alarms).

## Full-screen dismiss screen

A ringing sleep alarm can wake the display and show **Dismiss alarm** above the
lock screen. The screen closes when the alarm stops or times out. When the
phone is unlocked, Android normally shows a notification. Tap it to open the
alarm screen, or use **Stop** directly. See Android's
[time-sensitive notifications](https://developer.android.com/develop/ui/views/notifications/time-sensitive).

On Android 14 or later, use **Allow full-screen alarms** under **Settings → Sleep →
Sleep alarms** if access is off. The notification's **Stop** action works with
full-screen access off. See
[Android 14's full-screen intent restrictions](https://developer.android.com/about/versions/14/behavior-changes-14#secure-fsi-notifications).

## Verification

Run the mobile Rust suite with `cargo test -p timeparagon-dioxus`. Native
recurrence has standalone JVM tests for offsets across midnight, independent
alarms, completed nights, dated changes, long-term recurrence, DST and timezone
changes. Run `scripts/test-sleep-alarms.sh` with Kotlin's `kotlinc` on PATH, or
set `KOTLINC` to its executable. Build Android with `scripts/build-android.sh`.

On a phone, verify grants and denials, pick a device tone and an audio file,
set different volumes on two alarms, then schedule alarms with the app closed
and screen locked. Verify that **Dismiss alarm** closes the screen and stops
playback, and that notification **Stop** and the timeout close an open screen.
On Android 14 or later, turn off full-screen access and verify the notification
still shows **Stop**. While unlocked, tap the ringing notification to open the
alarm screen. Also verify reboot restoration, revoked exact access,
and finishing or editing a night before its pending alarm fires. Test with
Do Not Disturb enabled, silent and vibrate ringer modes, and an active bedtime
mode while the screen is locked and the app closed. With alarms disallowed
or Total silence enabled, verify that the warning under Sleep alarms reports
the restriction and that re-enabling an alarm opens DND settings; allow alarms
and repeat the sound test. Revoke DND
access and verify that it shows in the warning and is not reported ready. Mute
or lower the phone's system alarm volume, verify that a sleep alarm still rings
at its configured slider volume, and confirm the system alarm volume is restored
when the alarm stops. Press **Test alarm**,
verifying that it turns primary as **Stop ringing**, that pressing it silences
the sound, and that an unattended test returns the button after ten seconds. Check that enabling alarm interruptions preserves
call/message/conversation exceptions and visual suppression settings.
On a target-35+ build, verify the flow uses system settings rather than
creating an app-owned DND rule. Stop a real
alarm with the app closed (also while offline), then verify the original Stop
time appears as actual wake-up after syncing. Verify that test alarms,
timeouts, and Stop with nothing ringing do not finish sleep, and that later
alarms for the finished night stay cancelled.

## Sleep automations

Under **Settings → Sleep → Sleep automations**, use **Add sleep automation** in
**Go to bed** or **Wake up**. For example, set **TimeParagon Bedtime** at
*T-20m* under **Go to bed**, and set **Off** at *T-0* under **Wake up**. Use
**Edit** to change the mode, move the action before or after its sleep time, or
disable or delete it. The settings sync between desktop and phone.

The automations follow the weekly sleep schedule, edits to individual nights,
and recorded sleep times. Finishing sleep or stopping a real wake-up alarm can
move a pending wake-up automation to the recorded wake-up time. Each rule runs
at most once for the night.

On Android 10 and later, **TimeParagon Bedtime** applies a Do Not Disturb rule
that allows alarms. **Alarms only** uses Android's alarms-only filter.
**Off** clears TimeParagon's rules. Digital Wellbeing controls Android's
built-in Bedtime mode. Use **Allow sleep automations** if **Modes access** or
**Alarms & reminders** access is missing. Android runs the schedule while the
app is closed and may defer closely spaced changes while idle.
