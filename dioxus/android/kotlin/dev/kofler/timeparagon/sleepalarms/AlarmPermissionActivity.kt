package dev.kofler.timeparagon.sleepalarms

import android.app.Activity
import android.app.NotificationManager
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import dev.kofler.timeparagon.reminders.Reminders

/** Requests sleep alarm access in sequence, then re-arms. */
class AlarmPermissionActivity : Activity() {
    private var notificationAsked = false
    private var channelAsked = false
    private var exactAsked = false
    private var dndAsked = false
    private var dndSettingsAsked = false
    private var fullScreenAsked = false
    private var waiting = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        notificationAsked = savedInstanceState?.getBoolean("notificationAsked") ?: false
        channelAsked = savedInstanceState?.getBoolean("channelAsked") ?: false
        exactAsked = savedInstanceState?.getBoolean("exactAsked") ?: false
        dndAsked = savedInstanceState?.getBoolean("dndAsked") ?: false
        dndSettingsAsked = savedInstanceState?.getBoolean("dndSettingsAsked") ?: false
        fullScreenAsked = savedInstanceState?.getBoolean("fullScreenAsked") ?: false
        waiting = savedInstanceState?.getBoolean("waiting") ?: false
        if (!waiting) advance()
    }

    override fun onSaveInstanceState(out: Bundle) {
        out.putBoolean("notificationAsked", notificationAsked)
        out.putBoolean("channelAsked", channelAsked)
        out.putBoolean("exactAsked", exactAsked)
        out.putBoolean("dndAsked", dndAsked)
        out.putBoolean("dndSettingsAsked", dndSettingsAsked)
        out.putBoolean("fullScreenAsked", fullScreenAsked)
        out.putBoolean("waiting", waiting)
        super.onSaveInstanceState(out)
    }

    private fun advance() {
        if (waiting) return
        if (intent.getStringExtra("automations") == "true") {
            if (requestSchedulingAccess()) return
            complete()
            return
        }
        SleepAlarms.ensureChannel(this)
        val notifications = getSystemService(NotificationManager::class.java)
        if (!notificationAsked && !notifications.areNotificationsEnabled()) {
            notificationAsked = true; waiting = true
            if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission("android.permission.POST_NOTIFICATIONS") != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(arrayOf("android.permission.POST_NOTIFICATIONS"), 1)
                return
            }
            if (openSettings(notificationSettings())) return
        }
        if (Build.VERSION.SDK_INT >= 26 && !channelAsked && notifications.areNotificationsEnabled() &&
            notifications.getNotificationChannel(SleepAlarms.CHANNEL)?.importance == NotificationManager.IMPORTANCE_NONE) {
            channelAsked = true
            if (openSettings(Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
                    .putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
                    .putExtra(Settings.EXTRA_CHANNEL_ID, SleepAlarms.CHANNEL))) return
        }
        if (requestSchedulingAccess()) return
        if (SleepAlarmAccess.dndAccess(this)) {
            SleepAlarmAccess.allowAlarms(this)
            SleepAlarms.ensureChannel(this)
            if (!dndSettingsAsked && SleepAlarmAccess.dndAllowsAlarms(this) != true) {
                dndSettingsAsked = true
                if (openSettings(Intent(Settings.ACTION_ZEN_MODE_PRIORITY_SETTINGS)) ||
                    openSettings(Intent(Settings.ACTION_SOUND_SETTINGS))) return
            }
        }
        if (Build.VERSION.SDK_INT >= 34 && !fullScreenAsked && !SleepAlarmAccess.fullScreenAllowed(this)) {
            fullScreenAsked = true
            if (openSettings(Intent(Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT)
                    .setData(Uri.parse("package:$packageName")))) return
        }
        complete()
    }

    private fun requestSchedulingAccess(): Boolean {
        if (!exactAsked && !SleepAlarms.exactAllowed(this) && Build.VERSION.SDK_INT >= 31) {
            exactAsked = true
            if (openSettings(Intent(Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM)
                    .setData(Uri.parse("package:$packageName")))) return true
        }
        if (!dndAsked && !SleepAlarmAccess.dndAccess(this)) {
            dndAsked = true
            if (openSettings(Intent(Settings.ACTION_NOTIFICATION_POLICY_ACCESS_SETTINGS))) return true
        }
        return false
    }

    private fun complete() {
        Thread { runCatching { SleepAlarms.sync(applicationContext); Reminders.writeDeviceInfo(applicationContext) } }.start()
        finish()
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode != 1) return
        waiting = false
        // After a permanent denial Android no longer shows the runtime prompt.
        if (Build.VERSION.SDK_INT >= 33 &&
            checkSelfPermission("android.permission.POST_NOTIFICATIONS") != PackageManager.PERMISSION_GRANTED &&
            !shouldShowRequestPermissionRationale("android.permission.POST_NOTIFICATIONS") &&
            openSettings(notificationSettings())) return
        advance()
    }

    /** Advance only after the system screen returns, never on an intermediate resume. */
    @Deprecated("Activity result bridge")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != 2) return
        waiting = false
        advance()
    }

    private fun openSettings(intent: Intent): Boolean {
        waiting = true
        return runCatching { startActivityForResult(intent, 2); true }
            .getOrElse { waiting = false; false }
    }

    private fun notificationSettings(): Intent = if (Build.VERSION.SDK_INT >= 26) {
        Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName)
    } else {
        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).setData(Uri.parse("package:$packageName"))
    }
}
