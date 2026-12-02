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

    fun automation(now: String, anchor: SleepAnchor, offset: Int = 0,
        changes: List<WakeChange> = emptyList(), overrides: List<WakeOverride> = emptyList(),
        fired: Set<String> = emptySet()): Pair<String, Long>? =
        SleepAlarmSchedule.next("1", offset, List(7) { 480 }, changes, overrides, at(now), fired,
            anchor, List(7) { 23 * 60 })
    val bed = SleepAnchor.BEDTIME
    val wake = SleepAnchor.WAKE_UP
    check(automation("2030-11-03 22:00", bed, -20) == ("2030-11-04" to at("2030-11-03 22:40")))
    check(automation("2030-11-03 22:00", bed, 90) == ("2030-11-04" to at("2030-11-04 00:30")))
    val bedtimeChange = changes.map { it.copy(previousBedtime = 23 * 60, bedtime = 60) }
    check(automation("2030-11-03 22:00", bed, changes = bedtimeChange) ==
        ("2030-11-04" to at("2030-11-04 01:00")))
    val running = WakeOverride("2030-11-04", at("2030-11-04 07:00"), false, at("2030-11-03 22:00"))
    check(automation("2030-11-03 21:59", bed, overrides = listOf(running))?.second == at("2030-11-03 22:00"))
    check(automation("2030-11-04 06:00", wake, overrides = listOf(running))?.second == at("2030-11-04 07:00"))
    val stopped = running.copy(stoppedAt = at("2030-11-04 06:30"))
    check(automation("2030-11-04 06:30", wake, 10, overrides = listOf(stopped))?.second == at("2030-11-04 06:40"))
    check(next("2030-11-04 06:30", overrides = listOf(stopped))?.first == "2030-11-05")
    val earlyStop = running.copy(stoppedAt = at("2030-11-03 21:00"))
    check(automation("2030-11-04 06:00", wake, overrides = listOf(earlyStop))?.second == at("2030-11-04 07:00"))
    val finished = running.copy(at = at("2030-11-04 06:00"), finished = true)
    check(automation("2030-11-04 05:59", wake, overrides = listOf(finished))?.second == at("2030-11-04 06:00"))
    check(automation("2030-11-04 05:59", bed, 500, overrides = listOf(finished))?.first == "2030-11-05")
    check(automation("2030-11-04 05:59", wake, overrides = listOf(finished),
        fired = setOf("1:2030-11-04"))?.first == "2030-11-05")
    println("Sleep automation recurrence: 11 checks passed")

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

    check(SleepAlarmVolume.gain(-10) == 0f)
    check(SleepAlarmVolume.gain(0) == 0f)
    check(SleepAlarmVolume.gain(50) == 0.25f)
    check(SleepAlarmVolume.gain(100) == 1f)
    check(SleepAlarmVolume.gain(150) == 1f)
    check(SleepAlarmVolume.gain(50, independent = false) == 0.5f)

    var stream = 2
    var saved: Int? = null
    var min = 0
    var max = 7
    var fixed = false
    var allowWrite = true
    var writeCeiling = Int.MAX_VALUE
    fun controller() = SleepAlarmVolumeController(
        readVolume = { stream },
        minVolume = { min },
        maxVolume = { max },
        isFixed = { fixed },
        writeVolume = { level ->
            if (!allowWrite) false else { stream = level.coerceAtMost(writeCeiling); true }
        },
        loadSaved = { saved },
        saveSaved = { saved = it },
    )

    // Normal acquire raises the alarm stream and release restores it.
    val normal = controller()
    check(normal.acquire())
    check(stream == 7 && saved == 2)
    normal.release()
    check(stream == 2 && saved == null)

    // Muted global alarm volume (0) is raised for overlapping alarms and restored afterward.
    stream = 0
    val overlap = controller()
    check(overlap.acquire())
    check(stream == 7 && saved == 0)
    stream = 4 // User pressed hardware volume down while ringing.
    check(overlap.acquire()) // Second alarm keeps original saved level (0) and re-pins to max.
    check(stream == 7 && saved == 0)
    overlap.release()
    check(stream == 0 && saved == null)

    // Crash recovery: a new controller restores the saved level when idle, or preserves it if ringing resumes.
    stream = 3
    check(controller().acquire())
    check(stream == 7 && saved == 3)
    controller().restorePending()
    check(stream == 3 && saved == null)

    stream = 3
    check(controller().acquire())
    val resumed = controller()
    check(resumed.acquire())
    check(saved == 3 && stream == 7)
    resumed.release()
    check(stream == 3 && saved == null)

    // Fixed volume or blocked writes fall back without leaving stale saved state.
    stream = 2
    fixed = true
    check(!controller().acquire())
    check(stream == 2 && saved == null)
    fixed = false
    allowWrite = false
    check(!controller().acquire())
    check(stream == 2 && saved == null)
    allowWrite = true

    // Partial write keeps saved volume so release still restores the original level.
    stream = 2
    writeCeiling = 5
    val partial = controller()
    check(!partial.acquire())
    check(stream == 5 && saved == 2)
    partial.release()
    check(stream == 2 && saved == null)
    writeCeiling = Int.MAX_VALUE

    // Restoring clamps against the device's minimum stream volume.
    min = 1
    stream = 7
    saved = 0
    controller().restorePending()
    check(stream == 1 && saved == null)
    println("Sleep alarm volume: 22 checks passed")
}
