package dev.kofler.timeparagon.sleepalarms

import android.app.NotificationManager
import android.content.Context
import android.os.Build
import android.util.Log

/** Channel bypass controls the notification; USAGE_ALARM playback needs alarms allowed too. */
object SleepAlarmAccess {
    fun fullScreenAllowed(context: Context): Boolean = Build.VERSION.SDK_INT < 34 ||
        context.getSystemService(NotificationManager::class.java).canUseFullScreenIntent()

    fun dndAccess(context: Context): Boolean =
        context.getSystemService(NotificationManager::class.java).isNotificationPolicyAccessGranted

    /** Null means access is missing or Android could not report the effective policy. */
    fun dndAllowsAlarms(context: Context): Boolean? = runCatching {
        val manager = context.getSystemService(NotificationManager::class.java)
        if (!manager.isNotificationPolicyAccessGranted) return null
        when (manager.currentInterruptionFilter) {
            NotificationManager.INTERRUPTION_FILTER_NONE -> false
            NotificationManager.INTERRUPTION_FILTER_ALARMS -> true
            NotificationManager.INTERRUPTION_FILTER_ALL,
            NotificationManager.INTERRUPTION_FILTER_PRIORITY -> {
                if (Build.VERSION.SDK_INT < 28) true else {
                    // Automatic modes can be stricter than the default DND policy.
                    val policy = if (Build.VERSION.SDK_INT >= 30) manager.consolidatedNotificationPolicy
                        else manager.notificationPolicy
                    policy.priorityCategories and NotificationManager.Policy.PRIORITY_CATEGORY_ALARMS != 0
                }
            }
            else -> null
        }
    }.getOrNull()

    /** Called only from the user's alarm-access flow, never by a background sync or ringing alarm. */
    fun allowAlarms(context: Context) {
        if (Build.VERSION.SDK_INT < 28 || !dndAccess(context)) return
        // At target 35+ this API changes an app-owned rule, not the global policy.
        // That cannot relax another active mode; the user must change its alarm setting.
        if (context.applicationInfo.targetSdkVersion >= 35) return
        runCatching {
            val manager = context.getSystemService(NotificationManager::class.java)
            val old = manager.notificationPolicy
            val categories = old.priorityCategories or NotificationManager.Policy.PRIORITY_CATEGORY_ALARMS
            if (categories == old.priorityCategories) return
            manager.notificationPolicy = if (Build.VERSION.SDK_INT >= 30) {
                NotificationManager.Policy(categories, old.priorityCallSenders, old.priorityMessageSenders,
                    old.suppressedVisualEffects, old.priorityConversationSenders)
            } else {
                NotificationManager.Policy(categories, old.priorityCallSenders, old.priorityMessageSenders,
                    old.suppressedVisualEffects)
            }
        }.onFailure { Log.w("SleepAlarms", "Could not allow alarms during Do Not Disturb", it) }
    }
}
