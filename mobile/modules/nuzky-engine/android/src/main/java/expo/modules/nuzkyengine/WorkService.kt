package expo.modules.nuzkyengine

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.os.Build
import android.os.Handler
import android.os.Looper
import org.json.JSONObject

/** Keeps Nuzky running while the user is outside it, which Android would otherwise freeze: the work the user may leave
 * the phone to, as the engine's job events tell of it (`lasting` in `jobs.rs`), with its progress and Stop in the
 * notification, and a sign-in, whose redirect the engine answers while the browser is in front. When Android
 * ends the time it gives work in the background, that work is cancelled and JavaScript hears `backgroundExpired`, as on
 * iOS. */
class WorkService : Service() {
  override fun onBind(intent: Intent?) = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    intent?.getStringExtra(STOP)?.let(::cancel)
    running = this
    show()
    if (pieces.isEmpty() && signIn == null) end()
    return START_NOT_STICKY
  }

  /** Android calls this for the short service of a sign-in, after about three minutes. */
  override fun onTimeout(startId: Int) {
    signIn = null
    refresh()
  }

  override fun onTimeout(startId: Int, fgsType: Int) {
    for ((id, piece) in pieces.toMap()) {
      if (type(piece) != fgsType) continue
      pieces.remove(id)
      cancel(id)
      NuzkyEngineModule.send("backgroundExpired", JSONObject().put("id", id).toString())
    }
    refresh()
  }

  override fun onDestroy() {
    if (running === this) running = null
  }

  private fun show() {
    shownTypes = types()
    if (Build.VERSION.SDK_INT >= 29) startForeground(ID, notification(this), shownTypes) else startForeground(ID, notification(this))
  }

  private class Piece(val title: String, val label: String, val network: Boolean, var percent: Int? = null)

  companion object {
    private const val ID = 1
    private const val CHANNEL = "work"
    private const val STOP = "stop"
    private val main = Handler(Looper.getMainLooper())
    private val pieces = LinkedHashMap<String, Piece>()
    /** What is being signed in to. */
    private var signIn: String? = null
    private var running: WorkService? = null
    private var shownTypes = 0

    /** Whether work runs that keeps the screen on. */
    val working get() = pieces.isNotEmpty()

    fun signIn(context: Context, name: String?) = main.post {
      signIn = name
      if (name != null) start(context) else refresh()
    }

    /** `changed` hears when the first piece of work starts and when the last one ends. */
    fun report(context: Context, json: String, changed: () -> Unit) {
      val info = runCatching { JSONObject(json) }.getOrNull() ?: return
      main.post {
        val id = info.optString("id")
        if (info.optBoolean("lasting")) {
          pieces[id] = Piece(info.optString("title"), info.optString("label"), info.optBoolean("network"))
          start(context)
          return@post changed()
        }
        val piece = pieces[id] ?: return@post
        if (info.optBoolean("done")) {
          pieces.remove(id)
          refresh()
          return@post changed()
        }
        val percent = (info.optDouble("progress", 0.0) * 100).toInt().coerceIn(0, 100)
        if (percent == piece.percent) return@post
        piece.percent = percent
        if (running != null) manager(context).notify(ID, notification(context))
      }
    }

    private fun cancel(id: String) {
      Thread { Engine.call("cancel", JSONObject().put("id", id).toString()) }.start()
    }

    private fun start(context: Context) {
      manager(context).createNotificationChannel(NotificationChannel(CHANNEL, "Work in progress", NotificationManager.IMPORTANCE_LOW))
      try {
        context.startForegroundService(Intent(context, WorkService::class.java))
      } catch (_: IllegalStateException) {
        // Android refuses it to an app in the background; the work goes on until Android freezes Nuzky.
      }
    }

    private fun refresh() {
      if (pieces.isEmpty() && signIn == null) return end()
      val service = running ?: return
      if (types() == shownTypes) return manager(service).notify(ID, notification(service))
      try {
        service.show()
      } catch (_: IllegalStateException) {
        // Android lets a short service become another kind only while Nuzky is on screen; it goes on as it is.
      }
    }

    private fun end() {
      running?.run {
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
      }
    }

    /** Android has a type for work on media only from 15 on; before it `dataSync` stands for that too. */
    private fun type(piece: Piece) =
      if (piece.network || Build.VERSION.SDK_INT < 35) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
      else ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROCESSING

    /** A sign-in moves no data, so it takes Android's short service of about three minutes, unless work already runs. */
    private fun types(): Int = when {
      Build.VERSION.SDK_INT < 34 -> 0
      pieces.isEmpty() -> ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE
      else -> pieces.values.fold(0) { types, piece -> types or type(piece) }
    }

    private fun manager(context: Context) = context.getSystemService(NotificationManager::class.java)

    private fun notification(context: Context): Notification {
      val open = context.packageManager.getLaunchIntentForPackage(context.packageName)
      val (id, piece) = pieces.entries.lastOrNull()?.toPair() ?: Pair(null, null)
      val more = if (pieces.size > 1) " · ${pieces.size - 1} more" else ""
      return Notification.Builder(context, CHANNEL)
        .setSmallIcon(R.drawable.ic_movie)
        .setContentTitle(piece?.title ?: signIn ?: "Nuzky")
        .setContentText(if (piece != null) piece.label + more else "Signing in")
        .apply {
          if (piece == null || id == null) return@apply
          setProgress(100, piece.percent ?: 0, piece.percent == null)
          val stop = Intent(context, WorkService::class.java).putExtra(STOP, id)
          val pending = PendingIntent.getService(context, 0, stop, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
          addAction(Notification.Action.Builder(null as Icon?, "Stop", pending).build())
        }
        .setOngoing(true)
        .setOnlyAlertOnce(true)
        .setContentIntent(open?.let { PendingIntent.getActivity(context, 0, it, PendingIntent.FLAG_IMMUTABLE) })
        .build()
    }
  }
}
