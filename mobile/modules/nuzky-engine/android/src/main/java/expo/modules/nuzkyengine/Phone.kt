package expo.modules.nuzkyengine

import android.content.BroadcastReceiver
import android.content.ComponentCallbacks2
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.res.Configuration
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Takes the phone's sound for as long as something plays, so opening Nuzky leaves the user's music alone. Playback
 * pauses for a call or another app's sound, and when headphones come out. */
object Sound {
  private val pause = { Engine.tell("pausePlayback") }
  private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
    .setAudioAttributes(
      AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_MEDIA)
        .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE)
        .build()
    )
    .setOnAudioFocusChangeListener({ change ->
      if (change == AudioManager.AUDIOFOCUS_LOSS || change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) pause()
    }, Handler(Looper.getMainLooper()))
    .build()
  private val noisy = object : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = pause()
  }

  /** The engine says `sound` on its own thread before it opens the output. */
  @Synchronized
  fun heard(context: Context, json: String) {
    val audio = context.getSystemService(AudioManager::class.java)
    if (JSONObject(json).optBoolean("on")) {
      if (audio.requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) pause()
      context.registerReceiver(noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
    } else {
      audio.abandonAudioFocusRequest(focus)
      runCatching { context.unregisterReceiver(noisy) }
    }
  }
}

/** Passes on that the phone runs out of memory or gets hot, on the scale of iOS, and that its display has another density. */
object Health : ComponentCallbacks2 {
  fun watch(context: Context) {
    density = context.resources.configuration.densityDpi
    least = context.resources.configuration.smallestScreenWidthDp
    context.registerComponentCallbacks(this)
    if (Build.VERSION.SDK_INT < 29) return
    context.getSystemService(PowerManager::class.java).addThermalStatusListener { status ->
      val level = when {
        status >= PowerManager.THERMAL_STATUS_CRITICAL -> 3
        status == PowerManager.THERMAL_STATUS_SEVERE -> 2
        status == PowerManager.THERMAL_STATUS_NONE -> 0
        else -> 1
      }
      Engine.tell("heat", JSONObject().put("level", level))
    }
  }

  override fun onTrimMemory(level: Int) = Engine.tell("memoryPressure")

  @Deprecated("Deprecated in Java")
  override fun onLowMemory() = Engine.tell("memoryPressure")

  private var density = 0
  private var least = 0

  override fun onConfigurationChanged(newConfig: Configuration) {
    if (density != 0 && density != newConfig.densityDpi) NuzkyEngineModule.measureAgain()
    if (least != 0 && least != newConfig.smallestScreenWidthDp) NuzkyEngineModule.turnAgain()
    density = newConfig.densityDpi
    least = newConfig.smallestScreenWidthDp
  }
}

/** The key the engine encrypts sign-ins and the Anthropic key under. A file keeps it wrapped by a key that never leaves
 * the Android Keystore and is in no backup. When the Keystore has lost its key, a new one starts and the user signs in
 * again; when it only fails for now, the engine gets none and says so. */
object Secrets {
  private const val ALIAS = "nuzky.secrets"
  private const val STORE = "AndroidKeyStore"
  private const val CIPHER = "AES/GCM/NoPadding"
  private const val IV = 12

  fun unlock(context: Context) {
    val file = File(context.noBackupFilesDir, "secrets.key")
    val key = runCatching { read(file) ?: make(file) }
      .onFailure { Log.w("Nuzky", "The Android Keystore gives no key", it) }
      .getOrNull() ?: return
    Engine.tell("secretKey", JSONObject().put("key", Base64.encodeToString(key, Base64.NO_WRAP)))
  }

  /** The key, or null when there is none the Keystore can unwrap any more. */
  private fun read(file: File): ByteArray? {
    if (!file.exists()) return null
    val wrap = KeyStore.getInstance(STORE).apply { load(null) }.getKey(ALIAS, null) as? SecretKey ?: return null
    val kept = file.readBytes()
    if (kept.size <= IV) return null
    return try {
      val cipher = Cipher.getInstance(CIPHER)
      cipher.init(Cipher.DECRYPT_MODE, wrap, GCMParameterSpec(128, kept, 0, IV))
      cipher.doFinal(kept, IV, kept.size - IV)
    } catch (_: KeyPermanentlyInvalidatedException) {
      null
    } catch (_: AEADBadTagException) {
      null
    }
  }

  private fun make(file: File): ByteArray {
    val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
      .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
      .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
      .setKeySize(256)
      .build()
    val wrap = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE).apply { init(spec) }.generateKey()
    val key = ByteArray(32).also { SecureRandom().nextBytes(it) }
    val cipher = Cipher.getInstance(CIPHER).apply { init(Cipher.ENCRYPT_MODE, wrap) }
    val part = File(file.path + ".part")
    part.writeBytes(cipher.iv + cipher.doFinal(key))
    check(part.renameTo(file)) { "The key could not be kept" }
    return key
  }
}
