package expo.modules.nuzkyengine

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Outline
import android.graphics.RenderEffect
import android.graphics.Shader
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.View
import android.view.ViewOutlineProvider
import android.view.WindowManager
import android.widget.ImageView
import expo.modules.kotlin.AppContext
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import expo.modules.kotlin.views.ExpoView
import org.json.JSONObject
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

  @JvmStatic external fun start(context: Context)

  @JvmStatic external fun call(method: ByteArray, args: ByteArray): ByteArray

  fun call(method: String, args: String) = String(call(method.toByteArray(), args.toByteArray()))

  @JvmStatic
  fun event(kind: String, json: ByteArray, pixels: ByteBuffer?) {
    val text = String(json)
    if (kind == "signIn" || kind == "signInDone") {
      SignIn.handle(kind, text)
      return
    }
    if (kind == "frame" && pixels != null) PreviewView.show(text, pixels)
    NuzkyEngineModule.current?.get()?.sendEvent("onEngine", mapOf("kind" to kind, "json" to text))
  }
}

class NuzkyEngineModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("NuzkyEngine")
    Events("onEngine")

    OnCreate {
      current = WeakReference(this@NuzkyEngineModule)
      val context = requireNotNull(appContext.reactContext).applicationContext
      SignIn.context = context
      Engine.start(context)
    }

    OnActivityEntersForeground {
      Engine.call("background", "{\"on\":false}")
      appContext.currentActivity?.let { activity ->
        activity.runOnUiThread { activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) }
      }
      SignIn.returned()
    }

    OnActivityEntersBackground {
      Engine.call("background", "{\"on\":true}")
    }

    AsyncFunction("call") { method: String, args: String -> Engine.call(method, args) }

    Function("continueInBackground") { _: String, _: String -> "unavailable" }

    View(PreviewView::class) {
      Prop("ambient") { view: PreviewView, ambient: Boolean -> view.setAmbient(ambient) }
    }
  }

  companion object {
    var current: WeakReference<NuzkyEngineModule>? = null
  }
}

/** Sign in with ChatGPT in the phone's browser; the engine's listener on 127.0.0.1 gets the redirect while Nuzky waits
 * behind it, so the address, which can hold the last ID token, never reaches JavaScript. Coming back to Nuzky without
 * finishing sends `signInClosed`, which cancels the sign-in. */
object SignIn {
  var context: Context? = null
  private var pending = false
  private val main = Handler(Looper.getMainLooper())

  fun handle(kind: String, json: String) {
    main.post {
      pending = false
      if (kind != "signIn") return@post
      val url = runCatching { JSONObject(json).getString("url") }.getOrNull() ?: return@post
      val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      try {
        context?.startActivity(intent)
        pending = true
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
    pending = false
    NuzkyEngineModule.current?.get()?.sendEvent("onEngine", mapOf("kind" to "signInClosed", "json" to "null"))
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
