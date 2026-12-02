package dev.kofler.timeparagon.sleepalarms

import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Locale

internal data class WakeChange(
    val from: String, val weekday: Int, val previous: Int, val minute: Int,
    val previousBedtime: Int? = null, val bedtime: Int? = null,
)
internal data class WakeOverride(
    val date: String, val at: Long?, val finished: Boolean,
    val bedtime: Long? = null, val stoppedAt: Long? = null,
)
internal enum class SleepAnchor { WAKE_ALARM, BEDTIME, WAKE_UP }

/** Pure recurrence calculation, shared with the JVM regression tests. */
internal object SleepAlarmSchedule {
    fun date(calendar: Calendar): String = SimpleDateFormat("yyyy-MM-dd", Locale.US).apply {
        timeZone = calendar.timeZone
    }.format(calendar.time)

    fun next(
        id: String, offsetMinutes: Int, weekly: List<Int>, changes: List<WakeChange>,
        overrides: List<WakeOverride>, now: Long, fired: Set<String>,
        anchor: SleepAnchor = SleepAnchor.WAKE_ALARM, bedtimes: List<Int> = emptyList(),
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
            val override = overrides.lastOrNull { it.date == date }
            val scheduledWake = override?.at ?: wallTime(day, minute)
            val offset = offsetMinutes.coerceIn(-1440, 1440) * 60_000L
            val at = when (anchor) {
                SleepAnchor.WAKE_ALARM -> scheduledWake.plus(offset)
                    .takeUnless { override?.finished == true || override?.stoppedAt != null }
                else -> {
                    val bedtimeMinute = applicable.lastOrNull { it.from <= date }?.bedtime
                        ?: applicable.firstOrNull()?.previousBedtime ?: bedtimes[weekday]
                    val bedtime = override?.bedtime ?: wallTime(day, bedtimeMinute, bedtimeMinute >= minute)
                    val stop = override?.stoppedAt?.takeIf { it >= bedtime && override.finished != true }
                    val wake = stop ?: scheduledWake
                    if (anchor == SleepAnchor.WAKE_UP) wake + offset
                    else (bedtime + offset).takeUnless { (override?.finished == true || stop != null) && it >= wake }
                }
            }
            if (at != null && key !in fired && at > now &&
                at < (best?.second ?: Long.MAX_VALUE)) best = date to at
            day.add(Calendar.DATE, 1)
        }
        return best
    }

    private fun wallTime(day: Calendar, minute: Int, previousDay: Boolean = false): Long =
        (day.clone() as Calendar).apply {
            if (previousDay) add(Calendar.DATE, -1)
            set(Calendar.HOUR_OF_DAY, minute / 60); set(Calendar.MINUTE, minute % 60)
            set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0)
        }.timeInMillis
}
