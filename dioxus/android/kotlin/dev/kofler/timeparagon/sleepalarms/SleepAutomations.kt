package dev.kofler.timeparagon.sleepalarms

import android.app.AlarmManager
import android.app.AutomaticZenRule
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.service.notification.Condition
import android.service.notification.ZenPolicy
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.util.Calendar

/** Called under SleepAlarms' scheduler lock, including when a night ends. */
internal object SleepAutomations {
    const val FIRE = "dev.kofler.timeparagon.sleepalarms.AUTOMATION"
    private const val GRACE = 30 * 60_000L

    private enum class Mode(val id: String, val label: String, val filter: Int) {
        BEDTIME("bedtime", "TimeParagon Bedtime", NotificationManager.INTERRUPTION_FILTER_PRIORITY),
        ALARMS_ONLY("alarms_only", "TimeParagon Alarms only", NotificationManager.INTERRUPTION_FILTER_ALARMS),
        OFF("off", "Off", NotificationManager.INTERRUPTION_FILTER_ALL);

        fun conditionId(packageName: String): Uri = Uri.parse("condition://$packageName/sleep-mode/$id")
    }

    private data class Rule(val json: JSONObject, val id: String, val anchor: SleepAnchor, val mode: Mode)
    private data class Occurrence(val rule: Rule, val date: String, val time: Long) {
        val key get() = "${rule.id}:$date"
    }

    fun sync(context: Context, plan: JSONObject) {
        if (Build.VERSION.SDK_INT < 29) return
        val alarms = context.getSystemService(AlarmManager::class.java)
        val pending = PendingIntent.getBroadcast(context, 0,
            Intent(context, SleepAlarmReceiver::class.java).setAction(FIRE), PendingIntent.FLAG_IMMUTABLE)
        alarms.cancel(pending)
        val notifications = context.getSystemService(NotificationManager::class.java)
        if (!notifications.isNotificationPolicyAccessGranted) return
        val entries = plan.optJSONArray("automations") ?: JSONArray()
        val rules = (0 until entries.length()).mapNotNull { i ->
            val json = entries.optJSONObject(i) ?: return@mapNotNull null
            if (!json.optBoolean("enabled")) return@mapNotNull null
            val anchor = when (json.optString("anchor")) {
                "bedtime" -> SleepAnchor.BEDTIME
                "wake_up" -> SleepAnchor.WAKE_UP
                else -> return@mapNotNull null
            }
            val mode = Mode.entries.firstOrNull { it.id == json.optString("mode") } ?: return@mapNotNull null
            Rule(json, json.getString("id"), anchor, mode)
        }
        try {
            val prefs = context.getSharedPreferences("sleep-automations", Context.MODE_PRIVATE)
            val active = prefs.getString("mode", null)
            if (active != null && rules.none { it.mode.id == active }) {
                setMode(context, notifications, Mode.OFF)
                prefs.edit().remove("mode").commit()
            }
            if (rules.isEmpty() || !SleepAlarms.exactAllowed(context)) return
            val now = System.currentTimeMillis()
            val cutoff = Calendar.getInstance().apply { add(Calendar.DATE, -3) }.let(SleepAlarmSchedule::date)
            val fired = prefs.getStringSet("fired", emptySet()).orEmpty()
                .filterTo(HashSet()) { it.substringAfter(':') >= cutoff }
            val occurrences = rules.flatMap { rule ->
                val next = SleepAlarms.next(plan, rule.json, now - GRACE, fired, rule.anchor)
                    ?: return@flatMap emptyList()
                // If a delivery was delayed in idle, a second occurrence of the same rule
                // can also be due (for example after a changed sleep schedule).
                buildList {
                    var remaining: Pair<String, Long>? = next
                    val skipped = fired.toMutableSet()
                    while (remaining != null) {
                        val (date, time) = remaining
                        val occurrence = Occurrence(rule, date, time)
                        add(occurrence)
                        if (time > now) break
                        skipped += occurrence.key
                        remaining = SleepAlarms.next(plan, rule.json, now - GRACE, skipped, rule.anchor)
                    }
                }
            }
            val due = occurrences.filter { it.time <= now }
            occurrences.asSequence().filter { it.time > now }.minOfOrNull { it.time }?.let { next ->
                alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next, pending)
            }
            // Only the final transition matters. Prefer Wake up when anchors
            // coincide, so a bedtime transition cannot undo the wake-up one.
            val latest = due.maxWithOrNull(compareBy({ it.time }, { it.rule.anchor }, { it.rule.id }))
            if (latest != null) {
                setMode(context, notifications, latest.rule.mode)
                fired.addAll(due.map { it.key })
                prefs.edit().putString("mode", latest.rule.mode.takeUnless { it == Mode.OFF }?.id)
                    .putStringSet("fired", fired).commit()
            }
        } catch (error: SecurityException) {
            Log.w("SleepAutomations", "Modes or exact alarm access was revoked", error)
        }
    }

    @Suppress("DEPRECATION") // Available on Android 10+, including builds using SDK 34.
    private fun setMode(context: Context, manager: NotificationManager, mode: Mode) {
        val rules = manager.automaticZenRules
        for (candidate in Mode.entries.sortedBy { it != mode }) {
            if (candidate == Mode.OFF) continue
            val condition = candidate.conditionId(context.packageName)
            val owned = rules.entries.firstOrNull { it.value.conditionId == condition }
            val active = candidate == mode
            val id = owned?.key ?: if (active) {
                val activity = context.packageManager.getLaunchIntentForPackage(context.packageName)?.component
                    ?: return
                val policy = ZenPolicy.Builder().allowAlarms(true).build()
                manager.addAutomaticZenRule(AutomaticZenRule(candidate.label, null, activity,
                    condition, policy, candidate.filter, true))
            } else continue
            val state = if (active) Condition.STATE_TRUE else Condition.STATE_FALSE
            manager.setAutomaticZenRuleState(id, Condition(condition, candidate.label, state))
        }
    }
}
