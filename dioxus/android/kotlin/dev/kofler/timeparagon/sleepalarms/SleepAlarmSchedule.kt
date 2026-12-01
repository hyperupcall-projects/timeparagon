package dev.kofler.timeparagon.sleepalarms

import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Locale

internal data class WakeChange(val from: String, val weekday: Int, val previous: Int, val minute: Int)
internal data class WakeOverride(val date: String, val at: Long, val finished: Boolean)

/** Pure recurrence calculation, shared with the JVM regression tests. */
internal object SleepAlarmSchedule {
    fun date(calendar: Calendar): String = SimpleDateFormat("yyyy-MM-dd", Locale.US).apply {
        timeZone = calendar.timeZone
    }.format(calendar.time)

    fun next(
        id: String, offsetMinutes: Int, weekly: List<Int>, changes: List<WakeChange>,
        overrides: List<WakeOverride>, now: Long, fired: Set<String>,
    ): Pair<String, Long>? {
        val day = Calendar.getInstance().apply { timeInMillis = now; add(Calendar.DATE, -2) }
        var best: Pair<String, Long>? = null
        repeat(12) {
            val date = date(day)
            val key = "$id:$date"
            val weekday = (day.get(Calendar.DAY_OF_WEEK) + 5) % 7
            val applicable = changes.filter { it.weekday == weekday }.sortedBy { it.from }
            val minute = applicable.lastOrNull { it.from <= date }?.minute
                ?: applicable.firstOrNull()?.previous ?: weekly[weekday]
            val wall = (day.clone() as Calendar).apply {
                set(Calendar.HOUR_OF_DAY, minute / 60); set(Calendar.MINUTE, minute % 60)
                set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0)
            }
            val override = overrides.lastOrNull { it.date == date }
            val at = (override?.at ?: wall.timeInMillis) + offsetMinutes.coerceIn(-1440, 1440) * 60_000L
            if (override?.finished != true && key !in fired && at > now &&
                (at < (best?.second ?: Long.MAX_VALUE))) best = date to at
            day.add(Calendar.DATE, 1)
        }
        return best
    }
}
