package expo.modules.nuzkyengine

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.Looper
import org.json.JSONObject

/** Keeps Nuzky running while the engine exports, so the export goes on after the user leaves the app, and shows its
 * progress in a notification. The engine's job events drive the progress and end the service. When Android stops it,
 * the export is cancelled and JavaScript hears `backgroundExpired`, as on iOS. */
class ExportService : Service() {
  override fun onBind(intent: Intent?) = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val type = when {
      Build.VERSION.SDK_INT >= 35 -> ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROCESSING
      Build.VERSION.SDK_INT >= 34 -> ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
      else -> 0
    }
    if (Build.VERSION.SDK_INT >= 29) startForeground(ID, notification(this, 0), type) else startForeground(ID, notification(this, 0))
    running = this
    if (job == null) end()
    return START_NOT_STICKY
  }

  override fun onTimeout(startId: Int, fgsType: Int) {
    job?.let { id ->
      val json = JSONObject().put("id", id).toString()
      Engine.call("cancel", json)
      NuzkyEngineModule.current?.get()?.sendEvent("onEngine", mapOf("kind" to "backgroundExpired", "json" to json))
    }
    end()
  }

  override fun onDestroy() {
    if (running === this) running = null
  }

  companion object {
    private const val ID = 1
    private const val CHANNEL = "export"
    private val main = Handler(Looper.getMainLooper())
    private var job: String? = null
    private var ended: String? = null
    private var title = ""
    private var percent = 0
    private var running: ExportService? = null

    fun start(context: Context, id: String, name: String) = main.post {
      if (id == ended) return@post
      job = id
      title = name
      percent = 0
      context.getSystemService(NotificationManager::class.java)
        .createNotificationChannel(NotificationChannel(CHANNEL, "Exports", NotificationManager.IMPORTANCE_LOW))
      try {
        context.startForegroundService(Intent(context, ExportService::class.java))
      } catch (_: IllegalStateException) {
        job = null
      }
    }

    fun report(context: Context, json: String) = main.post {
      val info = runCatching { JSONObject(json) }.getOrNull() ?: return@post
      val id = info.optString("id")
      if (info.optBoolean("done")) {
        ended = id
        if (id == job) end()
        return@post
      }
      val now = (info.optDouble("progress", 0.0) * 100).toInt().coerceIn(0, 100)
      if (id != job || running == null || now == percent) return@post
      percent = now
      context.getSystemService(NotificationManager::class.java).notify(ID, notification(context, now))
    }

    private fun end() {
      job = null
      running?.run {
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
      }
    }

    private fun notification(context: Context, percent: Int): Notification {
      val open = context.packageManager.getLaunchIntentForPackage(context.packageName)
      return Notification.Builder(context, CHANNEL)
        .setSmallIcon(R.drawable.ic_movie)
        .setContentTitle(title)
        .setContentText("Exporting")
        .setProgress(100, percent, false)
        .setOngoing(true)
        .setOnlyAlertOnce(true)
        .setContentIntent(open?.let { PendingIntent.getActivity(context, 0, it, PendingIntent.FLAG_IMMUTABLE) })
        .build()
    }
  }
}
