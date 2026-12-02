package dev.kofler.timeparagon.sleepalarms

import android.app.Activity
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import android.widget.Button
import dev.kofler.timeparagon.R

class SleepAlarmActivity : Activity() {
    private val closeOnAlarmEnd: () -> Unit = { finish() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.sleep_alarm)
        findViewById<Button>(R.id.dismiss_sleep_alarm).setOnClickListener { button ->
            button.isEnabled = false
            SleepAlarmService.stop(this)
        }
    }

    override fun onStart() {
        super.onStart()
        if (!SleepAlarmService.watchForAlarmEnd(closeOnAlarmEnd)) {
            finish()
            return
        }
        if (Build.VERSION.SDK_INT >= 27) {
            setShowWhenLocked(true)
            setTurnScreenOn(true)
        } else {
            @Suppress("DEPRECATION")
            window.addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED or
                WindowManager.LayoutParams.FLAG_TURN_SCREEN_ON)
        }
    }

    override fun onStop() {
        SleepAlarmService.unwatchForAlarmEnd(closeOnAlarmEnd)
        super.onStop()
    }
}
