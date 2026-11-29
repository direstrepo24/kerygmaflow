package com.kerygmaflow.android

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Captures 16 kHz mono PCM via `android.media.AudioRecord` and pushes float samples
 * into Rust's lock-free `rtrb` ring buffer (`KerygmaSession.pushExternalAudioPcm`).
 */
class AndroidAudioCapture(
    private val onSamples: (List<Float>) -> Unit
) {
    private val running = AtomicBoolean(false)
    private var worker: Thread? = null

    @SuppressLint("MissingPermission")
    fun start() {
        if (!running.compareAndSet(false, true)) return

        val sampleRate = 16_000
        val minBuf = AudioRecord.getMinBufferSize(
            sampleRate,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT
        ).coerceAtLeast(3200)

        val recorder = AudioRecord(
            MediaRecorder.AudioSource.VOICE_RECOGNITION,
            sampleRate,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT,
            minBuf * 2
        )

        worker = Thread({
            val pcm16 = ShortArray(1024)
            recorder.startRecording()
            try {
                while (running.get()) {
                    val read = recorder.read(pcm16, 0, pcm16.size)
                    if (read > 0) {
                        val floats = ArrayList<Float>(read)
                        for (i in 0 until read) {
                            floats.add(pcm16[i] / 32768.0f)
                        }
                        onSamples(floats)
                    }
                }
            } finally {
                recorder.stop()
                recorder.release()
            }
        }, "kf-android-audio").apply { start() }
    }

    fun stop() {
        running.set(false)
        worker?.join(500)
        worker = null
    }
}
