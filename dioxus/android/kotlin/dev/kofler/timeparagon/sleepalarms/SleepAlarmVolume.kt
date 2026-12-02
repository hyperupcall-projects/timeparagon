package dev.kofler.timeparagon.sleepalarms

/**
 * Keeps sleep alarm playback independent of the phone's global alarm volume by
 * temporarily raising the alarm stream to full scale and restoring the saved
 * level once playback ends (or on recovery after a crash or reboot).
 */
class SleepAlarmVolumeController(
    private val readVolume: () -> Int,
    private val minVolume: () -> Int,
    private val maxVolume: () -> Int,
    private val isFixed: () -> Boolean,
    private val writeVolume: (Int) -> Boolean,
    private val loadSaved: () -> Int?,
    private val saveSaved: (Int?) -> Unit,
) {
    private var active = false

    /**
     * Raises the alarm stream to full scale, remembering the phone's original
     * volume once until [release] restores it. Returns true when the stream is
     * at full scale and independent of the prior global alarm volume.
     */
    fun acquire(): Boolean {
        if (isFixed()) return false
        val max = maxVolume()
        if (max <= 0) return false
        val current = readVolume()
        val hadSaved = loadSaved() != null
        if (!hadSaved) saveSaved(current)
        if (current != max) writeVolume(max)
        val after = readVolume()
        if (after == max) {
            active = true
            return true
        }
        if (!hadSaved && after == current) {
            saveSaved(null)
        } else if (after != current) {
            active = true
        }
        return false
    }

    /** Restores the saved global alarm volume if this controller holds one. */
    fun release() {
        if (!active && loadSaved() == null) return
        active = false
        restorePending()
    }

    /** Restores any saved volume left behind by an interrupted ringing service. */
    fun restorePending() {
        val saved = loadSaved() ?: return
        if (!isFixed()) {
            val min = minVolume().coerceAtLeast(0)
            val max = maxVolume()
            val target = if (max >= min) saved.coerceIn(min, max) else saved
            if (readVolume() != target) writeVolume(target)
        }
        saveSaved(null)
    }
}

object SleepAlarmVolume {
    /**
     * Maps a 0..100 slider percentage to a linear MediaPlayer gain. When the
     * alarm stream is pinned to full scale, a quadratic taper matches human
     * loudness perception (80% stays loud, 50% feels around half, low settings
     * stay gentle). If stream control is unavailable, fall back to linear gain
     * relative to the system alarm stream.
     */
    fun gain(percent: Int, independent: Boolean = true): Float {
        val normalized = percent.coerceIn(0, 100) / 100f
        return if (independent) normalized * normalized else normalized
    }
}
