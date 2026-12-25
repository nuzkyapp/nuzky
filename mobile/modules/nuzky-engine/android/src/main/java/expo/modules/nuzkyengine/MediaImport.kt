package expo.modules.nuzkyengine

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import java.io.File
import java.io.FileNotFoundException
import java.io.IOException
import java.util.Collections

/** Copies videos and photos from the library or another app into Nuzky's folder, with how far each is. A copy has
 * another name until it is whole, so a stopped one is never taken for a finished one. What Nuzky made goes out to a file
 * the user chose. */
object MediaImport {
  private const val CHUNK = 1 shl 20
  private val stopped: MutableSet<String> = Collections.synchronizedSet(HashSet())

  /** Stops the copy `token`, also one that has not begun yet. */
  fun stop(token: String) {
    stopped.add(token)
  }

  /** The path of the copy in `folder`, made now unless it is there already. */
  fun copy(context: Context, uri: Uri, folder: File, token: String, progress: (Double) -> Unit): String {
    var name = uri.lastPathSegment ?: "Video"
    var size = -1L
    context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use {
      if (it.moveToFirst()) {
        it.getString(0)?.let { shown -> name = shown }
        if (!it.isNull(1)) size = it.getLong(1)
      }
    }
    val target = File(folder, name.replace(Regex("[/\\\\:]"), "-"))
    if (target.exists()) return target.path
    folder.mkdirs()
    if (size > folder.usableSpace) throw IOException("NO_SPACE: $size ${folder.usableSpace}")
    val part = File(folder, ".part-${System.nanoTime()}")
    try {
      val input = context.contentResolver.openInputStream(uri) ?: throw FileNotFoundException("It is no longer there.")
      input.use { source ->
        part.outputStream().use { copy ->
          val buffer = ByteArray(CHUNK)
          var done = 0L
          while (true) {
            if (stopped.contains(token)) throw IOException("CANCELLED: stopped")
            val read = source.read(buffer)
            if (read < 0) break
            copy.write(buffer, 0, read)
            done += read
            if (size > 0) progress(done.toDouble() / size)
          }
        }
      }
      if (!part.renameTo(target)) throw IOException("The copy could not be kept.")
      return target.path
    } finally {
      part.delete()
      stopped.remove(token)
    }
  }

  /** Writes `source` over the file at `target`, which goes when that breaks off; one that does not open stays as it is. */
  fun copyOut(context: Context, source: File, target: Uri) {
    val resolver = context.contentResolver
    // Since Android 10 "w" alone leaves the end of a longer file that was there.
    val output = resolver.openOutputStream(target, "wt") ?: throw FileNotFoundException("It is no longer there.")
    try {
      output.use { copy -> source.inputStream().use { it.copyTo(copy, CHUNK) } }
    } catch (e: Exception) {
      runCatching { DocumentsContract.deleteDocument(resolver, target) }
      throw e
    }
  }
}
