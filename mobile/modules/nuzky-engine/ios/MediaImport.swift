import AVFoundation
import PhotosUI
import UIKit
import UniformTypeIdentifiers

/// Copies videos and photos of the library into Nuzky's folder: gets those kept in iCloud first and draws slow motion
/// as Photos plays it, with how far each is. A copy has another name until it is whole, so a stopped one is never
/// taken for a finished one.
final class MediaImport {
  static let shared = MediaImport()

  enum Failure: LocalizedError {
    case stopped, gone, unreadable

    var errorDescription: String? {
      switch self {
      case .stopped: return "CANCELLED: stopped"
      case .gone: return "It is no longer in Photos."
      case .unreadable: return "Photos could not hand it over. Check your connection, then try again."
      }
    }
  }

  private let lock = NSLock()
  private var running: [String: () -> Void] = [:]
  private var stopped: Set<String> = []

  /// Stops the copy `token`, also one that has not begun yet.
  func stop(_ token: String) {
    let end: (() -> Void)? = lock.withLock {
      stopped.insert(token)
      return running.removeValue(forKey: token)
    }
    end?()
  }

  private func isStopped(_ token: String) -> Bool { lock.withLock { stopped.contains(token) } }

  /// The path of the copy in `folder`, made now unless it is there already.
  func copy(_ identifier: String, to folder: URL, token: String, progress: @escaping (Double) -> Void) async throws -> String {
    defer {
      lock.withLock {
        stopped.remove(token)
        running[token] = nil
      }
    }
    let options = PHFetchOptions()
    options.includeHiddenAssets = true
    options.includeAllBurstAssets = true
    guard let asset = PHAsset.fetchAssets(withLocalIdentifiers: [identifier], options: options).firstObject else {
      throw Failure.gone
    }
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let original = PHAssetResource.assetResources(for: asset).first?.originalFilename ?? "Video"
    let stem = (original as NSString).deletingPathExtension.replacingOccurrences(of: "/", with: "-")
    func finish(_ part: URL, _ type: String) throws -> String {
      if isStopped(token) {
        try? FileManager.default.removeItem(at: part)
        throw Failure.stopped
      }
      let target = folder.appendingPathComponent(stem).appendingPathExtension(type)
      try? FileManager.default.removeItem(at: target)
      try FileManager.default.moveItem(at: part, to: target)
      return target.path
    }
    let part = folder.appendingPathComponent(".part-\(UUID().uuidString)")
    func copied(_ source: URL) throws -> String {
      let target = folder.appendingPathComponent(stem).appendingPathExtension(source.pathExtension)
      if FileManager.default.fileExists(atPath: target.path) { return target.path }
      do {
        try FileManager.default.copyItem(at: source, to: part)
      } catch {
        try? FileManager.default.removeItem(at: part)
        throw error
      }
      return try finish(part, source.pathExtension)
    }
    guard asset.mediaType == .video else { return try copied(try await photo(asset, token, progress)) }
    let video = try await video(asset, token, progress)
    if let file = video as? AVURLAsset { return try copied(file.url) }
    let target = folder.appendingPathComponent(stem).appendingPathExtension("mov")
    if FileManager.default.fileExists(atPath: target.path) { return target.path }
    let movie = part.appendingPathExtension("mov")
    do {
      try await render(video, to: movie, token, progress)
    } catch {
      try? FileManager.default.removeItem(at: movie)
      throw isStopped(token) ? Failure.stopped : error
    }
    return try finish(movie, "mov")
  }

  /// Copies files picked in the system's picker, each into a folder of its own in `media` whose name starts with
  /// `folder`. When one fails or the copy is stopped, none stays. `progress` hears which file it is and how far.
  func copy(_ items: [NSItemProvider], to media: URL, folder: String, token: String, progress: @escaping (Int, Double) -> Void)
    async throws -> [String]
  {
    defer {
      lock.withLock {
        stopped.remove(token)
        running[token] = nil
      }
    }
    var folders: [URL] = []
    do {
      var paths: [String] = []
      for (index, item) in items.enumerated() {
        progress(index, 0)
        let own = media.appendingPathComponent("\(folder)\(index)")
        folders.append(own)
        try FileManager.default.createDirectory(at: own, withIntermediateDirectories: true)
        paths.append(try await file(of: item, in: own, token) { progress(index, $0) })
      }
      return paths
    } catch {
      for own in folders { try? FileManager.default.removeItem(at: own) }
      throw error
    }
  }

  private func file(of item: NSItemProvider, in folder: URL, _ token: String, _ progress: @escaping (Double) -> Void) async throws
    -> String
  {
    let types = item.registeredTypeIdentifiers
    // A Live Photo offers its picture and its video; it is a photo.
    let type = [UTType.image, .movie].lazy.compactMap { kind in types.first { UTType($0)?.conforms(to: kind) == true } }.first
    guard let type else { throw Failure.unreadable }
    return try await answer(token) { reply in
      let loading = item.loadFileRepresentation(forTypeIdentifier: type) { url, error in
        guard let url else { return reply(.failure(error ?? Failure.unreadable)) }
        // The system removes the file once this returns.
        let target = folder.appendingPathComponent(url.lastPathComponent)
        reply(Result { try FileManager.default.moveItem(at: url, to: target) }.map { target.path })
      }
      let watch = loading.observe(\.fractionCompleted) { now, _ in progress(now.fractionCompleted) }
      return {
        watch.invalidate()
        loading.cancel()
      }
    }
  }

  /// Runs `start`, which answers how to stop it, and waits for its first answer; a stop answers at once.
  private func answer<T>(_ token: String, _ start: (@escaping (Result<T, Error>) -> Void) -> () -> Void) async throws -> T {
    let once = Once()
    return try await withCheckedThrowingContinuation { continuation in
      let reply = { (result: Result<T, Error>) in
        if once.first() { continuation.resume(with: result) }
      }
      let end = start(reply)
      let begun = lock.withLock {
        guard !stopped.contains(token) else { return false }
        running[token] = {
          end()
          reply(.failure(Failure.stopped))
        }
        return true
      }
      if !begun {
        end()
        reply(.failure(Failure.stopped))
      }
    }
  }

  private func video(_ asset: PHAsset, _ token: String, _ progress: @escaping (Double) -> Void) async throws -> AVAsset {
    let options = PHVideoRequestOptions()
    options.version = .current
    options.isNetworkAccessAllowed = true
    options.deliveryMode = .highQualityFormat
    options.progressHandler = { part, _, _, _ in progress(part) }
    return try await answer(token) { reply in
      let request = PHImageManager.default().requestAVAsset(forVideo: asset, options: options) { video, _, info in
        if let video { return reply(.success(video)) }
        reply(.failure(info?[PHImageErrorKey] as? Error ?? Failure.unreadable))
      }
      return { PHImageManager.default().cancelImageRequest(request) }
    }
  }

  private func photo(_ asset: PHAsset, _ token: String, _ progress: @escaping (Double) -> Void) async throws -> URL {
    let options = PHContentEditingInputRequestOptions()
    options.isNetworkAccessAllowed = true
    options.progressHandler = { part, _ in progress(part) }
    return try await answer(token) { reply in
      let request = asset.requestContentEditingInput(with: options) { input, info in
        if let url = input?.fullSizeImageURL { return reply(.success(url)) }
        reply(.failure(info[PHContentEditingInputErrorKey] as? Error ?? Failure.unreadable))
      }
      return { asset.cancelContentEditingInputRequest(request) }
    }
  }

  private func render(_ video: AVAsset, to file: URL, _ token: String, _ progress: @escaping (Double) -> Void) async throws {
    guard let exporter = AVAssetExportSession(asset: video, presetName: AVAssetExportPresetHighestQuality) else {
      throw Failure.unreadable
    }
    exporter.outputURL = file
    exporter.outputFileType = .mov
    let watch = Task {
      while !Task.isCancelled {
        progress(Double(exporter.progress))
        try? await Task.sleep(nanoseconds: 200_000_000)
      }
    }
    defer { watch.cancel() }
    let _: Bool = try await answer(token) { reply in
      exporter.exportAsynchronously {
        reply(exporter.status == .completed ? .success(true) : .failure(exporter.error ?? Failure.unreadable))
      }
      return { exporter.cancelExport() }
    }
  }
}

/// The system's picker of videos and photos, which needs no access to the library.
final class MediaPicker: NSObject, PHPickerViewControllerDelegate, UIAdaptivePresentationControllerDelegate {
  static let shared = MediaPicker()
  private var picked: (([NSItemProvider]) -> Void)?

  /// What was picked, in that order, or `oneVideo` alone; nothing when the picker was closed.
  @MainActor
  func pick(over screen: UIViewController, oneVideo: Bool) async -> [NSItemProvider] {
    var configuration = PHPickerConfiguration()
    configuration.filter = oneVideo ? .videos : .any(of: [.videos, .images])
    configuration.selectionLimit = oneVideo ? 1 : 0
    configuration.selection = .ordered
    configuration.preferredAssetRepresentationMode = .current
    let picker = PHPickerViewController(configuration: configuration)
    picker.delegate = self
    answer([])
    return await withCheckedContinuation { continuation in
      picked = { continuation.resume(returning: $0) }
      screen.present(picker, animated: true)
      picker.presentationController?.delegate = self
    }
  }

  func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
    picker.dismiss(animated: true)
    answer(results.map(\.itemProvider))
  }

  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) { answer([]) }

  private func answer(_ items: [NSItemProvider]) {
    let reply = picked
    picked = nil
    reply?(items)
  }
}

/// Lets only the first of several answers through.
private final class Once {
  private let lock = NSLock()
  private var used = false

  func first() -> Bool {
    lock.withLock {
      defer { used = true }
      return !used
    }
  }
}
