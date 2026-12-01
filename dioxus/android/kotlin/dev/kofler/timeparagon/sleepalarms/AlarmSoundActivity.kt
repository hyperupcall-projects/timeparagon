package dev.kofler.timeparagon.sleepalarms

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.provider.OpenableColumns
import android.net.Uri
import org.json.JSONObject
import java.io.File

/** Android grants access only to the selected audio document. Keep a private
 * copy so a provider going offline or revoking a URI cannot break the alarm. */
class AlarmSoundActivity : Activity() {
    private val id: String? get() = intent.getStringExtra("id")?.takeIf { it.all(Char::isDigit) && it.isNotEmpty() }

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        if (id == null) { finish(); return }
        if (state == null) {
            runCatching { startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE).setType("audio/*"), 1) }
                .onFailure { result(JSONObject().put("error", "No audio file picker is available.")); finish() }
        }
    }

    @Deprecated("Activity result bridge")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        val uri = data?.data
        if (requestCode != 1 || resultCode != RESULT_OK || uri == null) { finish(); return }
        val context = applicationContext
        Thread {
            val json = runCatching {
                var name = "Audio file"
                contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                    if (it.moveToFirst()) name = it.getString(0) ?: name
                }
                val directory = File(context.filesDir, "sleep-alarm-sounds").apply { mkdirs() }
                val target = File(directory, "$id.audio")
                val temporary = File(directory, "$id.tmp")
                try {
                    contentResolver.openInputStream(uri)?.use { input ->
                        temporary.outputStream().use { output ->
                            val buffer = ByteArray(8192)
                            var total = 0L
                            while (true) {
                                val count = input.read(buffer)
                                if (count < 0) break
                                total += count
                                require(total <= 32 * 1024 * 1024) { "Choose an audio file smaller than 32 MB." }
                                output.write(buffer, 0, count)
                            }
                        }
                    } ?: error("Could not open that audio file.")
                    check(temporary.length() > 0) { "That audio file is empty." }
                    check(temporary.renameTo(target)) { "Could not save the audio file." }
                } finally { temporary.delete() }
                JSONObject().put("name", name).put("uri", Uri.fromFile(target).toString())
            }.getOrElse { JSONObject().put("error", it.message ?: "Could not use that audio file.") }
            result(json)
            runOnUiThread { finish() }
        }.start()
    }

    private fun result(json: JSONObject) {
        val target = File(filesDir, "sleep-alarm-pick-$id.json")
        val temporary = File(filesDir, "sleep-alarm-pick-$id.tmp")
        temporary.writeText(json.toString())
        temporary.renameTo(target)
    }
}
