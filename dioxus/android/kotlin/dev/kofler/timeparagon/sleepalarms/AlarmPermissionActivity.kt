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

/** Requests notification and exact-alarm access in sequence, then re-arms. */
class AlarmPermissionActivity : Activity() {
    private var notificationAsked = false
    private var exactAsked = false
    private var waiting = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        notificationAsked = savedInstanceState?.getBoolean("notificationAsked") ?: false
        exactAsked = savedInstanceState?.getBoolean("exactAsked") ?: false
        waiting = savedInstanceState?.getBoolean("waiting") ?: false
    }

    override fun onResume() {
        super.onResume()
        waiting = false
        advance()
    }

    override fun onSaveInstanceState(out: Bundle) {
        out.putBoolean("notificationAsked", notificationAsked)
        out.putBoolean("exactAsked", exactAsked)
        out.putBoolean("waiting", waiting)
        super.onSaveInstanceState(out)
    }

    private fun advance() {
        if (waiting) return
        SleepAlarms.ensureChannel(this)
        val notifications = getSystemService(NotificationManager::class.java)
        if (!notificationAsked && !notifications.areNotificationsEnabled()) {
            notificationAsked = true; waiting = true
            if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission("android.permission.POST_NOTIFICATIONS") != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(arrayOf("android.permission.POST_NOTIFICATIONS"), 1)
                return
            }
            runCatching { startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName)) }
                .onSuccess { return }
            waiting = false
        }
        if (Build.VERSION.SDK_INT >= 26 && !notificationAsked && notifications.getNotificationChannel(SleepAlarms.CHANNEL)?.importance == NotificationManager.IMPORTANCE_NONE) {
            notificationAsked = true; waiting = true
            runCatching { startActivity(Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
                .putExtra(Settings.EXTRA_APP_PACKAGE, packageName).putExtra(Settings.EXTRA_CHANNEL_ID, SleepAlarms.CHANNEL)) }
                .onSuccess { return }
            waiting = false
        }
        if (!exactAsked && !SleepAlarms.exactAllowed(this) && Build.VERSION.SDK_INT >= 31) {
            exactAsked = true; waiting = true
            runCatching { startActivity(Intent(Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM).setData(Uri.parse("package:$packageName"))) }
                .onSuccess { return }
            waiting = false
        }
        Thread { runCatching { SleepAlarms.sync(applicationContext); Reminders.writeDeviceInfo(applicationContext) } }.start()
        finish()
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        waiting = false
        advance()
    }
}
