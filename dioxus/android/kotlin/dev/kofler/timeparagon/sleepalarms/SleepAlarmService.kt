package dev.kofler.timeparagon.sleepalarms

import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.RingtoneManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.util.Log
import dev.kofler.timeparagon.R
import org.json.JSONObject
import java.io.File

/**
 * Temporarily pins Android's alarm stream to full scale while ringing so each
 * alarm's own volume slider is independent of the phone's global alarm volume,
 * then restores the previous alarm volume once playback stops.
 */
class SleepAlarmService : Service() {
    private val players = mutableMapOf<String, MediaPlayer>()
    private val deadlines = mutableMapOf<String, Long>()
    private val alarmEndListeners = mutableSetOf<() -> Unit>()
    private val ringing = SleepAlarmRinging()
    private val handler = Handler(Looper.getMainLooper())
    private val volume by lazy { volumeController(this) }
    private var wakeLock: PowerManager.WakeLock? = null
    private var focus: AudioFocusRequest? = null
    private val attributes = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM)
        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build()

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        synchronized(volumeLock) { current = this }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) { stopAndRecord(); return START_NOT_STICKY }
        if (intent == null) { stopSelf(); return START_NOT_STICKY }
        SleepAlarms.ensureChannel(this)
        val stop = PendingIntent.getService(this, 0,
            Intent(this, SleepAlarmService::class.java).setAction(STOP), PendingIntent.FLAG_IMMUTABLE)
        val showAlarm = PendingIntent.getActivity(this, 0,
            Intent(this, SleepAlarmActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE)
        val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, SleepAlarms.CHANNEL)
            else @Suppress("DEPRECATION") Notification.Builder(this).setPriority(Notification.PRIORITY_MAX)
        builder.setSmallIcon(R.drawable.timeparagon_reminder)
            .setContentTitle(if (intent.getBooleanExtra("test", false)) "Test sleep alarm" else "Wake up")
            .setContentText(if (intent.getBooleanExtra("test", false)) "Tap Stop to silence this test."
                else "Tap Stop to silence sleep alarms and record your wake-up time.")
            .setCategory(Notification.CATEGORY_ALARM).setOngoing(true)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setContentIntent(showAlarm)
            .setFullScreenIntent(showAlarm, true)
            .addAction(Notification.Action.Builder(null, "Stop", stop).build())
        if (Build.VERSION.SDK_INT >= 31) builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        startForeground(7402, builder.build())
        if (wakeLock == null) {
            wakeLock = getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "timeparagon:sleep-alarm")
                .apply { acquire(10 * 60_000L) }
            val audio = getSystemService(AudioManager::class.java)
            if (Build.VERSION.SDK_INT >= 26) {
                focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
                    .setAudioAttributes(attributes).setOnAudioFocusChangeListener { }.build()
                audio.requestAudioFocus(focus!!)
            }
        }
        val alarm = runCatching { JSONObject(intent.getStringExtra("alarm").orEmpty()) }.getOrNull()
        if (alarm != null) {
            val id = alarm.getString("id") + if (intent.getBooleanExtra("test", false)) ":test" else ""
            ringing.start(id, if (intent.getBooleanExtra("test", false)) null else intent.getStringExtra("date"))
            play(alarm, id)
            val duration = if (intent.getBooleanExtra("test", false)) 10_000L else 10 * 60_000L
            val deadline = android.os.SystemClock.uptimeMillis() + duration
            deadlines[id] = deadline
            publishRinging()
            wakeLock?.let { if (it.isHeld) it.release(); it.acquire(10 * 60_000L) }
            handler.postDelayed({
                if (deadlines[id] == deadline) {
                    deadlines.remove(id)
                    ringing.finish(id)
                    players.remove(id)?.release()
                    if (players.isEmpty()) releaseVolume()
                    publishRinging()
                    if (deadlines.isEmpty()) stopSelf()
                }
            }, duration)
        } else { stopSelf() }
        return START_NOT_STICKY
    }

    /**
     * Tells the app, through a file, until when something is ringing, so its
     * Test and Stop button follows the real state. A service that dies leaves
     * only a time that passes, never a stuck "ringing".
     */
    private fun publishRinging() {
        val until = deadlines.values.maxOrNull()
        if (until == null) { clearRinging(this); return }
        val at = System.currentTimeMillis() + (until - android.os.SystemClock.uptimeMillis())
        runCatching {
            val temporary = File(filesDir, "$RINGING.tmp")
            temporary.writeText(JSONObject().put("until", at).toString())
            temporary.renameTo(File(filesDir, RINGING))
        }.onFailure { Log.w("SleepAlarms", "Could not publish the ringing state", it) }
    }

    private fun stopAndRecord() {
        val at = System.currentTimeMillis()
        try {
            SleepAlarms.recordWakeups(this, ringing.stop(), at)
        } catch (error: Exception) {
            Log.e("SleepAlarms", "Could not record wake-up time", error)
        }
        stopSelf()
    }

    private fun acquireVolume(): Boolean = synchronized(volumeLock) { volume.acquire() }

    private fun releaseVolume() = synchronized(volumeLock) { volume.release() }

    private fun play(alarm: JSONObject, id: String) {
        players.remove(id)?.release()
        val sound = alarm.getJSONObject("sound")
        val percent = alarm.optInt("volume", 80).coerceIn(0, 100)
        if (sound.getString("kind") == "silent" || percent == 0) {
            if (players.isEmpty()) releaseVolume()
            return
        }
        val fallback = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
        val uri = when (sound.getString("kind")) {
            "tone" -> Uri.parse("android.resource://$packageName/raw/${sound.getString("resource")}")
            "device" -> Uri.parse(sound.getString("uri"))
            else -> fallback
        }
        fun prepare(uri: Uri): MediaPlayer? {
            val player = MediaPlayer()
            return try {
                player.setAudioAttributes(attributes)
                player.setDataSource(this, uri)
                player.isLooping = true
                player.setOnErrorListener { failed, _, _ ->
                    if (players[id] === failed) players.remove(id)
                    failed.release()
                    if (players.isEmpty()) releaseVolume()
                    true
                }
                player.prepare()
                val independent = acquireVolume()
                val gain = SleepAlarmVolume.gain(percent, independent)
                player.setVolume(gain, gain)
                player.start()
                player
            } catch (error: Exception) {
                Log.w("SleepAlarms", "Could not play alarm sound", error)
                player.release(); null
            }
        }
        (prepare(uri) ?: if (uri != fallback) prepare(fallback) else null)?.let { players[id] = it }
        if (players.isEmpty()) releaseVolume()
    }

    override fun onDestroy() {
        handler.removeCallbacksAndMessages(null)
        ringing.stop()
        deadlines.clear()
        clearRinging(this)
        synchronized(volumeLock) {
            players.values.forEach { it.release() }; players.clear()
            volume.release()
            if (current === this) current = null
        }
        wakeLock?.let { if (it.isHeld) it.release() }; wakeLock = null
        if (Build.VERSION.SDK_INT >= 26) focus?.let { getSystemService(AudioManager::class.java).abandonAudioFocusRequest(it) }
        stopForeground(STOP_FOREGROUND_REMOVE)
        alarmEndListeners.forEach { it() }
        alarmEndListeners.clear()
        super.onDestroy()
    }

    companion object {
        const val STOP = "dev.kofler.timeparagon.sleepalarms.STOP"
        const val RINGING = "sleep-alarm-ringing.json"
        private const val VOLUME_PREFS = "sleep-alarm-volume"
        private const val SAVED_VOLUME = "saved"
        private val volumeLock = Any()
        @Volatile private var current: SleepAlarmService? = null

        private fun volumeController(context: android.content.Context): SleepAlarmVolumeController {
            val app = context.applicationContext
            val audio = app.getSystemService(AudioManager::class.java)
            val prefs = app.getSharedPreferences(VOLUME_PREFS, android.content.Context.MODE_PRIVATE)
            return SleepAlarmVolumeController(
                readVolume = { audio.getStreamVolume(AudioManager.STREAM_ALARM) },
                minVolume = {
                    if (Build.VERSION.SDK_INT >= 28) audio.getStreamMinVolume(AudioManager.STREAM_ALARM) else 0
                },
                maxVolume = { audio.getStreamMaxVolume(AudioManager.STREAM_ALARM) },
                isFixed = { audio.isVolumeFixed },
                writeVolume = { level ->
                    runCatching { audio.setStreamVolume(AudioManager.STREAM_ALARM, level, 0); true }
                        .onFailure { Log.w("SleepAlarms", "Could not set alarm stream volume", it) }
                        .getOrDefault(false)
                },
                loadSaved = { if (prefs.contains(SAVED_VOLUME)) prefs.getInt(SAVED_VOLUME, 0) else null },
                saveSaved = { value ->
                    prefs.edit().apply {
                        if (value == null) remove(SAVED_VOLUME) else putInt(SAVED_VOLUME, value)
                    }.commit()
                },
            )
        }

        internal fun restoreVolumeIfIdle(context: android.content.Context) {
            synchronized(volumeLock) {
                if (current != null) return
                volumeController(context).restorePending()
            }
        }

        fun clearRinging(context: android.content.Context) { File(context.filesDir, RINGING).delete() }

        // The alarm screen and the service run on the same main thread.
        internal fun watchForAlarmEnd(listener: () -> Unit): Boolean {
            val service = current ?: return false
            if (service.deadlines.isEmpty()) return false
            service.alarmEndListeners.add(listener)
            return true
        }

        internal fun unwatchForAlarmEnd(listener: () -> Unit) {
            current?.alarmEndListeners?.remove(listener)
        }

        fun stop(context: android.content.Context) {
            val service = current
            if (service != null) {
                service.handler.post { service.stopAndRecord() }
            } else {
                context.stopService(Intent(context, SleepAlarmService::class.java))
                clearRinging(context)
                restoreVolumeIfIdle(context)
            }
        }
    }
}
