package dev.kofler.timeparagon.sleepalarms

import java.text.SimpleDateFormat
import java.util.Locale
import java.util.TimeZone

/** Run with scripts/test-sleep-alarms.sh; no Android runtime or network needed. */
fun main() {
    TimeZone.setDefault(TimeZone.getTimeZone("America/Los_Angeles"))
    fun at(text: String): Long = SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.US).parse(text)!!.time
    fun next(now: String, offset: Int = 0, weekly: List<Int> = List(7) { 480 },
        changes: List<WakeChange> = emptyList(), overrides: List<WakeOverride> = emptyList(),
        fired: Set<String> = emptySet(), id: String = "1"): Pair<String, Long>? =
        SleepAlarmSchedule.next(id, offset, weekly, changes, overrides, at(now), fired)
    check(next("2030-11-04 07:00") == ("2030-11-04" to at("2030-11-04 08:00")))
    check(next("2030-11-04 07:00", -20)?.second == at("2030-11-04 07:40"))
    check(next("2030-11-04 07:00", 15)?.second == at("2030-11-04 08:15"))
    check(next("2030-11-04 08:00")?.second == at("2030-11-05 08:00"))
    check(next("2030-11-04 07:00", fired = setOf("1:2030-11-04"))?.second == at("2030-11-05 08:00"))
    check(next("2030-11-04 07:00", fired = setOf("1:2030-11-04"), id = "2")?.second == at("2030-11-04 08:00"))
    // Offsets may fire on the previous evening or following morning.
    check(next("2030-11-04 20:00", -120, List(7) { 60 }) == ("2030-11-05" to at("2030-11-04 23:00")))
    check(next("2030-11-04 23:30", 120, List(7) { 23 * 60 }) == ("2030-11-04" to at("2030-11-05 01:00")))
    val changes = listOf(WakeChange("2030-11-04", 0, 480, 555))
    check(next("2030-10-28 07:00", changes = changes)?.second == at("2030-10-28 08:00"))
    check(next("2030-11-04 07:00", changes = changes)?.second == at("2030-11-04 09:15"))
    check(next("2031-11-03 07:00", changes = changes)?.second == at("2031-11-03 09:15"))
    val override = WakeOverride("2030-11-04", at("2030-11-04 10:00"), false)
    check(next("2030-11-04 07:00", overrides = listOf(override))?.second == at("2030-11-04 10:00"))
    check(next("2030-11-04 07:00", overrides = listOf(override.copy(finished = true)))?.second == at("2030-11-05 08:00"))
    // Advancing a calendar date across DST keeps the chosen local wake time.
    check(next("2030-03-09 09:00")?.second == at("2030-03-10 08:00"))
    check(next("2030-11-02 09:00")?.second == at("2030-11-03 08:00"))
    TimeZone.setDefault(TimeZone.getTimeZone("Asia/Tokyo"))
    check(next("2030-11-04 07:00")?.second == at("2030-11-04 08:00"))
    println("Sleep alarm recurrence: 16 checks passed")

    val ringing = SleepAlarmRinging()
    check(ringing.stop().isEmpty())
    ringing.start("1:test", null)
    check(ringing.stop().isEmpty())
    ringing.start("1", "2030-11-04")
    ringing.start("1:test", null)
    ringing.finish("1:test")
    ringing.start("2", "2030-11-04")
    check(ringing.stop() == setOf("2030-11-04"))
    check(ringing.stop().isEmpty())
    ringing.start("1", "2030-11-04")
    ringing.finish("1") // Unattended timeout never records a wake-up.
    check(ringing.stop().isEmpty())
    ringing.start("1", "2030-11-04")
    ringing.start("2", "2030-11-05")
    check(ringing.stop() == setOf("2030-11-04", "2030-11-05"))
    println("Sleep alarm Stop: 6 checks passed")
}
