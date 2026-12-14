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

/** Keeps Nuzky running while the user is outside it, which Android would otherwise freeze: an export, whose progress
 * the notification shows and whose job events end the service, and a ChatGPT sign-in, whose redirect the engine answers
 * while the browser is in front. When Android stops an export, it is cancelled and JavaScript hears
 * `backgroundExpired`, as on iOS. */
class WorkService : Service() {
  override fun onBind(intent: Intent?) = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val type = when {
      Build.VERSION.SDK_INT >= 35 && work?.export == true -> ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROCESSING
      Build.VERSION.SDK_INT >= 34 -> ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
      else -> 0
    }
    if (Build.VERSION.SDK_INT >= 29) startForeground(ID, notification(this), type) else startForeground(ID, notification(this))
    running = this
    if (work == null) end()
    return START_NOT_STICKY
  }

  override fun onTimeout(startId: Int, fgsType: Int) {
    work?.takeIf { it.export }?.let {
      val json = JSONObject().put("id", it.id).toString()
      Engine.call("cancel", json)
      NuzkyEngineModule.current?.get()?.sendEvent("onEngine", mapOf("kind" to "backgroundExpired", "json" to json))
    }
    end()
  }

  override fun onDestroy() {
    if (running === this) running = null
  }

  private class Work(val id: String, val title: String, val text: String, val export: Boolean, var percent: Int = 0)

  companion object {
    private const val ID = 1
    private const val CHANNEL = "work"
    private val main = Handler(Looper.getMainLooper())
    private var work: Work? = null
    private var ended: String? = null
    private var running: WorkService? = null

    fun export(context: Context, job: String, title: String) = start(context, Work(job, title, "Exporting", true))

    fun signIn(context: Context) = start(context, Work("signIn", "ChatGPT", "Signing in", false))

    fun stop(id: String) = main.post { if (work?.id == id) end() }

    private fun start(context: Context, next: Work) = main.post {
      if (next.id == ended) return@post
      work = next
      context.getSystemService(NotificationManager::class.java)
        .createNotificationChannel(NotificationChannel(CHANNEL, "Exports and sign-ins", NotificationManager.IMPORTANCE_LOW))
      try {
        context.startForegroundService(Intent(context, WorkService::class.java))
      } catch (_: IllegalStateException) {
        work = null
      }
    }

    fun report(context: Context, json: String) = main.post {
      val info = runCatching { JSONObject(json) }.getOrNull() ?: return@post
      val id = info.optString("id")
      val current = work?.takeIf { it.id == id }
      if (info.optBoolean("done")) {
        ended = id
        if (current != null) end()
        return@post
      }
      val percent = (info.optDouble("progress", 0.0) * 100).toInt().coerceIn(0, 100)
      if (current == null || running == null || percent == current.percent) return@post
      current.percent = percent
      context.getSystemService(NotificationManager::class.java).notify(ID, notification(context))
    }

    private fun end() {
      work = null
      running?.run {
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
      }
    }

    private fun notification(context: Context): Notification {
      val open = context.packageManager.getLaunchIntentForPackage(context.packageName)
      val shown = work
      return Notification.Builder(context, CHANNEL)
        .setSmallIcon(R.drawable.ic_movie)
        .setContentTitle(shown?.title ?: "Nuzky")
        .setContentText(shown?.text)
        .apply { if (shown?.export == true) setProgress(100, shown.percent, false) }
        .setOngoing(true)
        .setOnlyAlertOnce(true)
        .setContentIntent(open?.let { PendingIntent.getActivity(context, 0, it, PendingIntent.FLAG_IMMUTABLE) })
        .build()
    }
  }
}
