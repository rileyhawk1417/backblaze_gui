package dev.seanriley.backblaze_gui

import android.content.Intent
import android.os.Build
import android.util.Log
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(
            flutterEngine.dartExecutor.binaryMessenger,
            "dev.seanriley.backblaze_gui/runtime",
        ).setMethodCallHandler { call, result ->
            when (call.method) {
                "startRuntimeService" -> {
                    val intent = Intent(this, RuntimeService::class.java)
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                        startForegroundService(intent)
                    } else {
                        startService(intent)
                    }
                    result.success(true)
                }
                "ensureNotificationPermission" -> {
                    // D2.a item 6 (notification half): the FGS notification is
                    // suppressed while POST_NOTIFICATIONS is runtime-denied (the
                    // s3 finding). Request it on boots that boot without the
                    // grant — Android routes repeats of a denied request into the
                    // settings deep-link, so this never nags in a loop.
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                        if (checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) ==
                            android.content.pm.PackageManager.PERMISSION_GRANTED
                        ) {
                            result.success(true)
                        } else {
                            requestPermissions(
                                arrayOf(android.Manifest.permission.POST_NOTIFICATIONS),
                                REQUEST_NOTIFICATIONS,
                            )
                            result.success(false)
                        }
                    } else {
                        result.success(true)
                    }
                }
                else -> result.notImplemented()
            }
        }
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQUEST_NOTIFICATIONS) {
            Log.i(
                "b2runtime",
                "POST_NOTIFICATIONS grant result: " +
                    if (grantResults.firstOrNull() == android.content.pm.PackageManager.PERMISSION_GRANTED) "granted" else "denied",
            )
            // Item 6's loud-degradation half stays a UI state for the app
            // surface; tonight's proof is the grant making the FGS
            // notification visible again.
        }
    }

    companion object {
        private const val REQUEST_NOTIFICATIONS = 4201
    }
}
