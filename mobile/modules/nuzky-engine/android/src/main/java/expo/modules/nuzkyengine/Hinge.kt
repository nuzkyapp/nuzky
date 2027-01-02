package expo.modules.nuzkyengine

import android.app.Activity
import androidx.window.layout.FoldingFeature
import androidx.window.layout.WindowInfoTracker
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.lang.ref.WeakReference

/** Tells JavaScript where the window folds, in points of the window, and whether the phone is half-folded, as on a
 * table. A fold that does not separate the window is only a line on a flat screen. */
object Hinge {
  private var following: Job? = null
  private var activity: WeakReference<Activity>? = null
  private var fold: FoldingFeature? = null

  fun follow(now: Activity) {
    stop()
    activity = WeakReference(now)
    following = MainScope().launch {
      WindowInfoTracker.getOrCreate(now).windowLayoutInfo(now).collect { layout ->
        fold = layout.displayFeatures.filterIsInstance<FoldingFeature>().firstOrNull()
        tell()
      }
    }
  }

  /** Android makes the activity again for a new language or text size, and the fold is known only to the one that shows. */
  fun returned(now: Activity) {
    if (activity != null && activity?.get() !== now) follow(now)
  }

  fun stop() {
    following?.cancel()
    following = null
  }

  /** The fold in points of the display that shows now, whose density JavaScript may hear of later. */
  fun tell() {
    val density = activity?.get()?.resources?.displayMetrics?.density ?: return
    val fold = fold
    val json = JSONObject().put("half", fold?.state == FoldingFeature.State.HALF_OPENED)
    if (fold != null) {
      json.put(
        "fold",
        JSONObject()
          .put("left", fold.bounds.left / density)
          .put("top", fold.bounds.top / density)
          .put("width", fold.bounds.width() / density)
          .put("height", fold.bounds.height() / density)
          .put("across", fold.orientation == FoldingFeature.Orientation.HORIZONTAL)
          .put("separating", fold.isSeparating)
      )
    }
    NuzkyEngineModule.send("hinge", json.toString())
  }
}
