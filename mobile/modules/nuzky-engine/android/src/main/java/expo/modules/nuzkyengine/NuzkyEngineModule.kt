package expo.modules.nuzkyengine

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Outline
import android.graphics.Rect
import android.graphics.RenderEffect
import android.graphics.Shader
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.format.DateFormat
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.view.WindowManager
import android.widget.ImageView
import com.swmansion.rnscreens.Screen
import expo.modules.interfaces.permissions.Permissions
import expo.modules.kotlin.AppContext
import expo.modules.kotlin.Promise
import expo.modules.kotlin.functions.Coroutine
import expo.modules.kotlin.functions.Queues
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import expo.modules.kotlin.views.ExpoView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
import java.util.Collections
import java.util.WeakHashMap

/** The engine's C functions, through `nuzky_jni.c`. Loading `libnuzky.so` hands FFmpeg the virtual machine; `start`
 * hands the engine the app's context for sound and routes its events here. */
object Engine {
  init {
    System.loadLibrary("nuzky")
    System.loadLibrary("nuzkyjni")
  }

  lateinit var context: Context

  @JvmStatic external fun start(context: Context)

  @JvmStatic external fun call(method: ByteArray, args: ByteArray): ByteArray

  fun call(method: String, args: String) = String(call(method.toByteArray(), args.toByteArray()))

  /** Calls the engine for the phone itself; only JavaScript reads answers. */
  fun tell(method: String, args: JSONObject = JSONObject()) {
    call(method, args.toString())
  }

  @JvmStatic
  fun event(kind: String, json: ByteArray, pixels: ByteBuffer?) {
    val text = String(json)
    if (kind == "signIn" || kind == "signInDone") {
      SignIn.handle(kind, text)
      return
    }
    if (kind == "frame" && pixels != null) PreviewView.show(text, pixels)
    if (kind == "sound") {
      Sound.heard(context, text)
      NuzkyEngineModule.sounding = JSONObject(text).optBoolean("on")
      NuzkyEngineModule.keepAwake()
    }
    if (kind == "job") WorkService.report(context, text, NuzkyEngineModule::keepAwake)
    NuzkyEngineModule.send(kind, text)
  }
}

class NuzkyEngineModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("NuzkyEngine")
    Events("onEngine")

    OnCreate {
      current = WeakReference(this@NuzkyEngineModule)
      val context = requireNotNull(appContext.reactContext).applicationContext
      Engine.context = context
      Engine.start(context)
      if (!watched) Health.watch(context)
      watched = true
    }

    OnActivityEntersForeground {
      Engine.tell("background", JSONObject().put("on", false))
      keepAwake()
      SignIn.returned()
      appContext.currentActivity?.let(Hinge::returned)
    }

    OnActivityDestroys { Hinge.stop() }

    OnActivityEntersBackground {
      Engine.tell("background", JSONObject().put("on", true).put("gpu", true))
    }

    AsyncFunction("call") { method: String, args: String ->
      if (method == "setup") Secrets.unlock(Engine.context)
      Engine.call(method, args)
    }

    AsyncFunction("share") { uri: String, type: String, apps: List<String>, promise: Promise ->
      val activity = appContext.currentActivity ?: return@AsyncFunction promise.reject("NO_ACTIVITY", "Nuzky is not open", null)
      val send = Intent(Intent.ACTION_SEND)
        .setType(type)
        .putExtra(Intent.EXTRA_STREAM, Uri.parse(uri))
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      send.clipData = ClipData.newRawUri(null, Uri.parse(uri))
      share?.resolve(null)
      share = promise
      for (app in apps) {
        try {
          return@AsyncFunction activity.startActivityForResult(Intent(send).setPackage(app), SHARE)
        } catch (_: ActivityNotFoundException) {}
      }
      activity.startActivityForResult(Intent.createChooser(send, null), SHARE)
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("saveDialog") { name: String, type: String, promise: Promise ->
      val activity = appContext.currentActivity ?: return@AsyncFunction promise.reject("NO_ACTIVITY", "Nuzky is not open", null)
      val ask = Intent(Intent.ACTION_CREATE_DOCUMENT)
        .addCategory(Intent.CATEGORY_OPENABLE)
        .setType(type)
        .putExtra(Intent.EXTRA_TITLE, name)
      activity.startActivityForResult(ask, SAVE)
      saving?.resolve(null)
      saving = promise
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("copyOut") Coroutine { path: String, uri: String ->
      withContext(Dispatchers.IO) { MediaImport.copyOut(Engine.context, File(path), Uri.parse(uri)) }
    }

    AsyncFunction("copyText") { text: String ->
      Engine.context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Nuzky", text))
    }

    AsyncFunction("holdSides") { top: Double, bottom: Double ->
      val window = appContext.currentActivity?.window?.decorView ?: return@AsyncFunction
      if (Build.VERSION.SDK_INT < 29) return@AsyncFunction
      val k = window.resources.displayMetrics.density
      val held = Rect(0, (top * k).toInt(), window.width, (bottom * k).toInt())
      window.systemGestureExclusionRects = if (held.isEmpty) emptyList() else listOf(held)
    }.runOnQueue(Queues.MAIN)

    Function("askLater") { on: Boolean ->
      askLater = on
      keepAwake()
    }

    AsyncFunction("watchHinge") { appContext.currentActivity?.let(Hinge::follow) }.runOnQueue(Queues.MAIN)

    Function("clock24") { DateFormat.is24HourFormat(Engine.context) }

    AsyncFunction("microphone") { on: Boolean, promise: Promise ->
      if (!on) return@AsyncFunction promise.resolve(null)
      Permissions.askForPermissionsWithPermissionsManager(appContext.permissions, promise, Manifest.permission.RECORD_AUDIO)
    }

    AsyncFunction("importMedia") Coroutine { uri: String, folder: String, token: String ->
      withContext(Dispatchers.IO) {
        MediaImport.copy(Engine.context, Uri.parse(uri), File(folder), token) { part ->
          val json = JSONObject().put("token", token).put("progress", part).toString()
          current?.get()?.sendEvent("onEngine", mapOf("kind" to "import", "json" to json))
        }
      }
    }

    Function("stopImport") { token: String -> MediaImport.stop(token) }

    OnActivityResult { _, payload ->
      if (payload.requestCode == SHARE) {
        share?.resolve(null)
        share = null
      }
      if (payload.requestCode == SAVE) {
        saving?.resolve(payload.data?.data?.takeIf { payload.resultCode == Activity.RESULT_OK }?.toString())
        saving = null
      }
    }

    View(PreviewView::class) {
      Prop("ambient") { view: PreviewView, ambient: Boolean -> view.setAmbient(ambient) }
    }
  }

  companion object {
    var current: WeakReference<NuzkyEngineModule>? = null
    @Volatile var sounding = false
    private const val SHARE = 0x4e53
    private var share: Promise? = null
    private const val SAVE = 0x4e54
    private var saving: Promise? = null
    private var watched = false
    private var asked = false
    @Volatile private var askLater = false

    fun send(kind: String, json: String) {
      current?.get()?.sendEvent("onEngine", mapOf("kind" to kind, "json" to json))
    }

    /** When a phone opens to a display with another density, react-native-screens tells its screens' size in points of
     * the old one and never again, as their pixels stay. They tell it again once the change is over, twice for a phone
     * that takes longer; the same size changes nothing. */
    fun measureAgain() {
      val window = current?.get()?.appContext?.currentActivity?.window?.decorView ?: return
      for (wait in longArrayOf(100, 600)) window.postDelayed({
        tellSizes(window)
        Hinge.tell()
      }, wait)
    }

    /** A large display lets no app choose its orientation and drops what is asked there, so a closed phone would stay upright
     * as the last screen on its small display wanted. A screen that turns freely asks again once a phone is closed or opened;
     * Android passes on only another value than the last one. */
    fun turnAgain() {
      val activity = current?.get()?.appContext?.currentActivity ?: return
      val window = activity.window.decorView
      window.postDelayed({
        if (shown(window)?.screenOrientation != ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED) return@postDelayed
        activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_USER
        activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
      }, 600)
    }

    /** The topmost screen that says how the phone may be turned. */
    private fun shown(view: View): Screen? {
      if (view is ViewGroup) for (i in view.childCount - 1 downTo 0) shown(view.getChildAt(i))?.let { return it }
      return (view as? Screen)?.takeIf { it.screenOrientation != null }
    }

    private fun tellSizes(view: View) {
      if (view is Screen) view.updateState(view.width, view.height, (view.top + view.translationY).toInt())
      if (view is ViewGroup) for (i in 0 until view.childCount) tellSizes(view.getChildAt(i))
    }

    /** The screen stays on while Nuzky shows and something plays or works. The first work also asks whether Android may
     * show it in a notification, unless that is left for later (`askLater`). */
    fun keepAwake() {
      val activity = current?.get()?.appContext?.currentActivity ?: return
      activity.runOnUiThread {
        val on = sounding || WorkService.working
        if (on) activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        else activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (!WorkService.working || asked || askLater || Build.VERSION.SDK_INT < 33) return@runOnUiThread
        asked = true
        if (activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
          activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 0)
        }
      }
    }
  }
}

/** The page of a sign-in, ChatGPT's or the Nuzky account's, and the account's own page, one at a time in a browser tab
 * over Nuzky; the engine's listener on 127.0.0.1 gets the redirect, so the address, which can hold the last ID token,
 * never reaches JavaScript, and `WorkService` keeps Nuzky from being frozen meanwhile. When the engine is done, Nuzky
 * closes the tab and the user is back in the app. Closing the tab first sends `signInClosed`, which cancels the
 * sign-in. */
object SignIn {
  private const val REQUEST = 0x4e49
  private var opener: WeakReference<Activity>? = null
  private var pending = false
  private val main = Handler(Looper.getMainLooper())

  fun handle(kind: String, json: String) {
    main.post {
      val shown = opener?.get()
      opener = null
      pending = false
      shown?.finishActivity(REQUEST)
      WorkService.signIn(Engine.context, null)
      if (kind != "signIn") return@post
      val page = runCatching { JSONObject(json) }.getOrNull() ?: return@post
      val url = page.optString("url").ifEmpty { return@post }
      val activity = NuzkyEngineModule.current?.get()?.appContext?.currentActivity ?: return@post closed()
      val tab = Intent(Intent.ACTION_VIEW, Uri.parse(url))
        .putExtras(Bundle().apply { putBinder("android.support.customtabs.extra.SESSION", null) })
      try {
        activity.startActivityForResult(tab, REQUEST)
        opener = WeakReference(activity)
        pending = true
        val name = page.optString("name", "ChatGPT")
        if (name.isNotEmpty()) WorkService.signIn(Engine.context, name)
      } catch (_: ActivityNotFoundException) {
        closed()
      }
    }
  }

  fun returned() {
    if (!pending) return
    main.postDelayed({ if (pending) closed() }, 3000)
  }

  private fun closed() {
    opener = null
    pending = false
    WorkService.signIn(Engine.context, null)
    NuzkyEngineModule.send("signInClosed", "null")
  }
}

class PreviewView(context: Context, appContext: AppContext) : ExpoView(context, appContext) {
  private val ambient = ImageView(context)
  private val scrim = View(context)
  private val video = ImageView(context)
  private var size = Pair(9, 16)
  private var ambientOn = false

  init {
    clipChildren = true
    clipToPadding = true
    ambient.scaleType = ImageView.ScaleType.CENTER_CROP
    ambient.alpha = 0.55f
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      ambient.setRenderEffect(RenderEffect.createBlurEffect(60f, 60f, Shader.TileMode.CLAMP))
    }
    scrim.setBackgroundColor(Color.argb(89, 0, 0, 0))
    video.scaleType = ImageView.ScaleType.FIT_XY
    val radius = 8 * resources.displayMetrics.density
    video.outlineProvider = object : ViewOutlineProvider() {
      override fun getOutline(view: View, outline: Outline) = outline.setRoundRect(0, 0, view.width, view.height, radius)
    }
    video.clipToOutline = true
    addView(ambient)
    addView(scrim)
    addView(video)
    setAmbient(false)
    views.add(this)
    shown?.let { present(it) }
  }

  fun setAmbient(on: Boolean) {
    ambientOn = on
    ambient.visibility = if (on) VISIBLE else GONE
    scrim.visibility = if (on) VISIBLE else GONE
    video.visibility = if (on) GONE else VISIBLE
    ambient.setImageBitmap(if (on) shown else null)
    place()
  }

  override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) = place()

  private fun place() {
    val w = width
    val h = height
    val bleed = (40 * resources.displayMetrics.density).toInt()
    ambient.layout(-bleed, -bleed, w + bleed, h + bleed)
    scrim.layout(0, 0, w, h)
    val scale = minOf(w.toFloat() / size.first, h.toFloat() / size.second)
    val vw = (size.first * scale).toInt()
    val vh = (size.second * scale).toInt()
    video.layout((w - vw) / 2, (h - vh) / 2, (w + vw) / 2, (h + vh) / 2)
  }

  private fun present(image: Bitmap) {
    if (size.first != image.width || size.second != image.height) {
      size = Pair(image.width, image.height)
      place()
    }
    video.setImageBitmap(image)
    if (ambientOn) ambient.setImageBitmap(image)
  }

  companion object {
    private val views: MutableSet<PreviewView> = Collections.newSetFromMap(WeakHashMap())
    private val main = Handler(Looper.getMainLooper())
    private val spare = ArrayDeque<Bitmap>()
    private var shown: Bitmap? = null

    /** Copies the engine's frame while its pixels are valid, then shows it when it is due, as on iOS. */
    fun show(json: String, pixels: ByteBuffer) {
      val info = runCatching { JSONObject(json) }.getOrNull() ?: return
      val width = info.optInt("width")
      val height = info.optInt("height")
      if (width <= 0 || height <= 0 || pixels.capacity() < width * height * 4) return
      val image = synchronized(spare) {
        spare.removeFirstOrNull()?.takeIf { it.width == width && it.height == height }
      } ?: Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
      image.setHasAlpha(false)
      pixels.rewind()
      image.copyPixelsFromBuffer(pixels)
      val delay = (info.optDouble("delay", 0.0) * 1000).toLong()
      main.postDelayed({
        val was = shown
        shown = image
        for (view in views.toList()) view.present(image)
        if (was != null && was !== image) synchronized(spare) { if (spare.size < 3) spare.addLast(was) }
      }, delay)
    }
  }
}
