package dev.kofler.timeparagon.sleepalarms

/** Only an explicit Stop of a real, still-ringing alarm records a wake-up. */
class SleepAlarmRinging {
    private val nights = mutableMapOf<String, String>()

    fun start(id: String, date: String?) {
        if (date != null) nights[id] = date
    }

    fun finish(id: String) { nights.remove(id) }

    fun stop(): Set<String> = nights.values.toSet().also { nights.clear() }
}
