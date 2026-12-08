package dev.seanriley.backblaze_gui

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log

/**
 * T022 s3 — foreground service skeleton hosting the Android side of the
 * runtime. Tonight it proves the FGS plumbing on-device (channel,
 * notification, startForeground with the dataSync type, START_STICKY and
 * its null-intent recreation seam). Hosting the Rust runtime headless
 * inside this service is the next slice; the Flutter app keeps owning the
 * engine until then (POC-d proved the headless crossing exists).
 */
class RuntimeService : Service() {

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        Log.i(TAG, "service created")
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent == null) {
            // D2.a item 4 seam — START_STICKY recreation re-enters here with
            // a null intent and no carried payload. The skeleton re-enters
            // foreground and logs; the runtime reconcile (item 5) hooks here
            // when the engine actually lives in-process below this service.
            Log.i(TAG, "onStartCommand: null intent (sticky recreation seam)")
        }
        startAsForeground()
        return START_STICKY
    }

    private fun startAsForeground() {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            nm.createNotificationChannel(
                NotificationChannel(
                    CHANNEL_ID,
                    "Transfer engine",
                    NotificationManager.IMPORTANCE_LOW,
                )
            )
        }
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(this, CHANNEL_ID)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(this)
        }
        val notification = builder
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle("backblaze_gui")
            .setContentText("Transfer engine running")
            .setOngoing(true)
            .build()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q &&
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE
        ) {
            // Android 14+ (D2.a item 7): the platform asks for an explicit
            // type; dataSync is tonight's documented trade-off (per-day cap
            // on 34+; UIDT jobs stay a future addition, not a replacement).
            startForeground(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC,
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
        Log.i(TAG, "foreground entered (notification id=$NOTIFICATION_ID)")
    }

    companion object {
        private const val TAG = "b2runtime"
        private const val CHANNEL_ID = "transfer_engine"
        private const val NOTIFICATION_ID = 42
    }
}
