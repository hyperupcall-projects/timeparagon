package dev.kofler.timeparagon.sleepalarms

import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.util.Log
import android.util.AtomicFile
import dev.kofler.timeparagon.widget.WidgetRefreshService
import org.json.JSONObject
import java.io.File
import java.util.Calendar

/** Native recurrence is independent of the app, jobs and network access. */
object SleepAlarms {
    const val SYNC = "dev.kofler.timeparagon.sleepalarms.SYNC"
    const val FIRE = "dev.kofler.timeparagon.sleepalarms.FIRE"
    const val TEST = "dev.kofler.timeparagon.sleepalarms.TEST"
    const val STOP = "dev.kofler.timeparagon.sleepalarms.STOP"
    const val CHANNEL = "sleep_alarms_v1"
    private const val PREFS = "sleep-alarms"
    private const val FLAGS = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE

    fun load(context: Context): JSONObject? = runCatching {
        JSONObject(File(context.filesDir, "sleep-alarms.json").readText()).also { plan ->
            // A Stop takes effect before the background writer reaches Google.
            val overrides = plan.getJSONArray("overrides")
            for (file in wakeupFiles(context)) {
                val date = file.nameWithoutExtension
                val override = (0 until overrides.length()).map { overrides.getJSONObject(it) }
                    .lastOrNull { it.getString("date") == date }
                    ?: JSONObject().put("date", date).also { overrides.put(it) }
                override.put("stopped_at", runCatching { JSONObject(file.readText()).getLong("at") }.getOrDefault(0L))
            }
        }
    }.getOrNull()

    private fun wakeupFiles(context: Context): List<File> =
        File(context.filesDir, "sleep-alarm-wakeups").listFiles().orEmpty()
            .filter { it.extension == "json" }

    /** Keep the original Stop time through offline periods and process death. */
    fun recordWakeups(context: Context, dates: Set<String>, at: Long) {
        val directory = File(context.filesDir, "sleep-alarm-wakeups").apply { mkdirs() }
        for (date in dates) {
            require(Regex("\\d{4}-\\d{2}-\\d{2}").matches(date))
            val target = File(directory, "$date.json")
            if (target.exists()) continue // The first Stop wins.
            val file = AtomicFile(target)
            val output = file.startWrite()
            try {
                output.write(JSONObject().put("date", date).put("at", at).toString().toByteArray(Charsets.UTF_8))
                file.finishWrite(output)
            } catch (error: Exception) { file.failWrite(output); throw error }
        }
        sync(context)
    }

    fun exactAllowed(context: Context): Boolean = Build.VERSION.SDK_INT < 31 ||
        context.getSystemService(AlarmManager::class.java).canScheduleExactAlarms()

    fun ensureChannel(context: Context) {
        if (Build.VERSION.SDK_INT >= 26) {
            context.getSystemService(NotificationManager::class.java).createNotificationChannel(
                NotificationChannel(CHANNEL, "Sleep alarms", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "Ringing wake-up alarms; volume is set for each alarm in TimeParagon"
                    setBypassDnd(SleepAlarmAccess.dndAccess(context))
                    setSound(null, null) // The service plays each sound at its own volume.
                },
            )
        }
    }

    private fun pending(context: Context, id: String, date: String = "", at: Long = 0): PendingIntent =
        PendingIntent.getBroadcast(context, 0,
            Intent(context, SleepAlarmReceiver::class.java).setAction(FIRE)
                .setData(Uri.fromParts("timeparagon-sleep-alarm", id, null))
                .putExtra("id", id).putExtra("date", date).putExtra("at", at), FLAGS)

    internal fun next(
        plan: JSONObject, alarm: JSONObject, now: Long, fired: Set<String>,
        anchor: SleepAnchor = SleepAnchor.WAKE_ALARM,
    ): Pair<String, Long>? {
        val weekly = plan.getJSONArray("weekly")
        val changes = plan.getJSONArray("changes")
        val overrides = plan.getJSONArray("overrides")
        return SleepAlarmSchedule.next(
            alarm.optString("id"), alarm.optInt("offset_minutes"),
            (0 until weekly.length()).map { weekly.getInt(it) },
            (0 until changes.length()).map { changes.getJSONObject(it).let { c ->
                WakeChange(c.getString("from"), c.getInt("weekday"), c.getInt("previous"), c.getInt("minute"),
                    c.optInt("previous_bedtime", -1).takeIf { it >= 0 }, c.optInt("bedtime", -1).takeIf { it >= 0 })
            } },
            (0 until overrides.length()).map { overrides.getJSONObject(it).let { o ->
                WakeOverride(o.getString("date"), o.optLong("at", Long.MIN_VALUE).takeUnless { it == Long.MIN_VALUE },
                    o.optBoolean("finished"), o.optLong("bedtime", Long.MIN_VALUE).takeUnless { it == Long.MIN_VALUE },
                    o.optLong("stopped_at", Long.MIN_VALUE).takeUnless { it == Long.MIN_VALUE })
            } }, now, fired, anchor,
            plan.optJSONArray("bedtimes")?.let { values -> (0 until values.length()).map(values::getInt) }.orEmpty(),
        )
    }

    @Synchronized fun syncAutomations(context: Context) {
        load(context)?.let { syncAutomations(context, it) }
    }

    private fun syncAutomations(context: Context, plan: JSONObject) {
        runCatching { SleepAutomations.sync(context, plan) }
            .onFailure { Log.w("SleepAlarms", "Could not sync sleep automations", it) }
    }

    /** Only one upcoming occurrence per rule is armed, then advanced on fire. */
    @Synchronized fun sync(context: Context) {
        SleepAlarmService.restoreVolumeIfIdle(context)
        if (wakeupFiles(context).isNotEmpty()) WidgetRefreshService.recordWakeups(context)
        ensureChannel(context)
        val manager = context.getSystemService(AlarmManager::class.java)
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        for (id in prefs.getStringSet("scheduled", emptySet()).orEmpty()) {
            val old = pending(context, id)
            manager.cancel(old); old.cancel()
        }
        prefs.edit().remove("scheduled").apply()
        val plan = load(context) ?: return
        syncAutomations(context, plan)
        if (!exactAllowed(context)) return // Never silently substitute an inexact wake-up alarm.
        val now = System.currentTimeMillis()
        val cutoff = Calendar.getInstance().apply { add(Calendar.DATE, -3) }.let { SleepAlarmSchedule.date(it) }
        val fired = prefs.getStringSet("fired", emptySet()).orEmpty()
            .filterTo(HashSet()) { it.substringAfter(':') >= cutoff }
        val scheduled = HashSet<String>()
        val rules = plan.getJSONArray("alarms")
        for (i in 0 until rules.length()) {
            val alarm = rules.getJSONObject(i)
            if (!alarm.getBoolean("enabled")) continue
            val (date, at) = next(plan, alarm, now - 5 * 60_000L, fired) ?: continue
            val id = alarm.getString("id")
            val launch = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: continue
            val show = PendingIntent.getActivity(context, 0, launch, FLAGS)
            try {
                manager.setAlarmClock(AlarmManager.AlarmClockInfo(at, show), pending(context, id, date, at))
                scheduled += id
            } catch (error: SecurityException) { Log.w("SleepAlarms", "Exact alarm access was revoked", error) }
        }
        prefs.edit().putStringSet("scheduled", scheduled).putStringSet("fired", fired).apply()
    }

    @Synchronized fun fire(context: Context, intent: Intent, test: Boolean = false) {
        val plan = load(context) ?: return
        val id = intent.getStringExtra("id") ?: return
        val rules = plan.getJSONArray("alarms")
        val alarm = (0 until rules.length()).map { rules.getJSONObject(it) }.firstOrNull { it.getString("id") == id } ?: return
        if (!test && !alarm.getBoolean("enabled")) return
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val key = "$id:${intent.getStringExtra("date")}"
        if (!test) {
            val at = intent.getLongExtra("at", 0)
            val fired = prefs.getStringSet("fired", emptySet()).orEmpty()
            // Recompute against the latest plan: a queued alarm edited or
            // cancelled just before delivery must not ring at its old time.
            val expected = next(plan, alarm, at - 1, fired)
            if (expected == null || expected.first != intent.getStringExtra("date") || expected.second != at ||
                System.currentTimeMillis() - at > 5 * 60_000L) { sync(context); return }
            prefs.edit().putStringSet("fired", fired + key).commit()
            sync(context)
        }
        if (!context.getSystemService(NotificationManager::class.java).areNotificationsEnabled()) return
        val service = Intent(context, SleepAlarmService::class.java)
            .putExtra("alarm", alarm.toString()).putExtra("test", test)
            .putExtra("date", intent.getStringExtra("date"))
        if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(service) else context.startService(service)
    }
}

class SleepAlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val pending = goAsync()
        Thread {
            try {
                when (intent.action) {
                    SleepAlarms.FIRE -> SleepAlarms.fire(context, intent)
                    SleepAlarms.TEST -> SleepAlarms.fire(context, intent, true)
                    SleepAlarms.STOP -> SleepAlarmService.stop(context)
                    SleepAutomations.FIRE -> SleepAlarms.syncAutomations(context)
                    else -> SleepAlarms.sync(context)
                }
            } catch (error: Exception) { Log.e("SleepAlarms", "Could not handle alarm", error) }
            finally { pending.finish() }
        }.start()
    }
}
