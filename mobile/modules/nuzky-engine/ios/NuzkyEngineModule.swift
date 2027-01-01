import AVFoundation
import AuthenticationServices
import BackgroundTasks
import ExpoModulesCore
import UIKit

public class NuzkyEngineModule: Module {
  static weak var current: NuzkyEngineModule?

  public func definition() -> ModuleDefinition {
    Name("NuzkyEngine")
    Events("onEngine")

    OnCreate {
      NuzkyEngineModule.current = self
      leaveOutOfBackup()
      nz_listen(listener)
      Sound.shared.watch()
      Work.shared.watch()
      watchPhone()
    }

    AsyncFunction("call") { (method: String, args: String) -> String in
      guard let answer = nz_call(method, args) else { return "{\"error\":\"No answer\"}" }
      defer { nz_free(answer) }
      return String(cString: answer)
    }

    AsyncFunction("importMedia") { (id: String, folder: String, token: String) async throws -> String in
      let identifier = id.replacingOccurrences(of: "ph://", with: "")
      return try await MediaImport.shared.copy(identifier, to: URL(fileURLWithPath: folder), token: token) { part in
        importing(["token": token, "progress": part])
      }
    }

    AsyncFunction("copyText") { (text: String) in UIPasteboard.general.string = text }

    Function("clock24") { () -> Bool in
      !(DateFormatter.dateFormat(fromTemplate: "j", options: 0, locale: .current) ?? "").contains("a")
    }

    AsyncFunction("microphone") { (on: Bool, promise: Promise) in
      let ready = { (granted: Bool) in
        Sound.shared.record(on && granted) { answer in
          switch answer {
          case .success(let name):
            var said: [String: Any] = ["granted": granted]
            said["name"] = name
            promise.resolve(said)
          case .failure(let error): promise.reject(error)
          }
        }
      }
      if on { AVAudioApplication.requestRecordPermission(completionHandler: ready) } else { ready(true) }
    }

    AsyncFunction("pickMedia") { (media: String, folder: String, token: String, oneVideo: Bool) async throws -> [String] in
      let screen = await MainActor.run { NuzkyEngineModule.current?.appContext?.utilities?.currentViewController() }
      guard let screen else { return [] }
      let items = await MediaPicker.shared.pick(over: screen, oneVideo: oneVideo)
      let media = URL(fileURLWithPath: media)
      return try await MediaImport.shared.copy(items, to: media, folder: folder, token: token) { index, part in
        importing(["token": token, "progress": part, "index": index, "of": items.count])
      }
    }

    Function("stopImport") { (token: String) in MediaImport.shared.stop(token) }

    AsyncFunction("watchHinge") { MainActor.assumeIsolated { Hinge.shared.watch() } }.runOnQueue(.main)

    View(PreviewView.self) {
      Prop("ambient") { (view: PreviewView, ambient: Bool) in view.setAmbient(ambient) }
    }
  }
}

/// Tells JavaScript how far an import is.
private func importing(_ state: [String: Any]) {
  guard let json = try? JSONSerialization.data(withJSONObject: state) else { return }
  NuzkyEngineModule.current?.sendEvent("onEngine", ["kind": "import", "json": String(decoding: json, as: UTF8.self)])
}

/// Calls the engine for the phone itself; only JavaScript reads answers.
private func tell(_ method: String, _ args: [String: Any] = [:]) {
  guard let json = try? JSONSerialization.data(withJSONObject: args) else { return }
  if let answer = nz_call(method, String(decoding: json, as: UTF8.self)) { nz_free(answer) }
}

private func read(_ json: String) -> [String: Any]? {
  try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any]
}

/// Apple wants files that can be had again left out of the user's iCloud backup: the models, which download again, and
/// the videos copied from Photos. A project restored without its video asks for it. The file with the user's Freesound
/// key stays out too; writing it again brings it back in, so this runs each time the app is left.
private func leaveOutOfBackup() {
  let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
  for folder in ["models", "media"] {
    var url = documents.appendingPathComponent("nuzky/\(folder)", isDirectory: true)
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    do {
      try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
      try url.setResourceValues(values)
    } catch {
      NSLog("Nuzky backup: %@ is not left out: %@", folder, String(describing: error))
    }
  }
  var key = documents.appendingPathComponent("nuzky/sound-library.json")
  var values = URLResourceValues()
  values.isExcludedFromBackup = true
  try? key.setResourceValues(values)
}

/// Passes on that the phone runs out of memory or gets hot.
private func watchPhone() {
  let center = NotificationCenter.default
  center.addObserver(forName: UIApplication.didReceiveMemoryWarningNotification, object: nil, queue: nil) { _ in
    tell("memoryPressure")
  }
  center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: nil) { _ in
    leaveOutOfBackup()
  }
  let heat = { tell("heat", ["level": ProcessInfo.processInfo.thermalState.rawValue]) }
  center.addObserver(forName: ProcessInfo.thermalStateDidChangeNotification, object: nil, queue: nil) { _ in heat() }
  heat()
}

private let listener: NzListener = { kind, json, data, len in
  guard let kind, let json else { return }
  let name = String(cString: kind)
  let text = String(cString: json)
  if name == "signIn" || name == "signInDone" {
    DispatchQueue.main.async { SignIn.shared.handle(name, text) }
    return
  }
  if name == "frame", let data, len > 0 {
    PreviewView.show(text, Data(bytes: data, count: len))
  }
  if name == "closed" { PreviewView.forget() }
  if name == "job" { Work.shared.report(text) }
  if name == "sound" { Sound.shared.heard(text) }
  NuzkyEngineModule.current?.sendEvent("onEngine", ["kind": name, "json": text])
}

/// Takes the phone's sound for as long as something plays, so opening Nuzky leaves the user's music alone and it goes on
/// after a pause. Playback pauses for a call or another app's sound, and when headphones come out.
final class Sound {
  static let shared = Sound()
  private let queue = DispatchQueue(label: "com.tomasmach.nuzky.sound")
  private var on = false
  private var recording = false
  /// How long the system may take to ready the phone's sound for the microphone.
  private let patience = 5.0

  private struct NoAnswer: LocalizedError {
    let errorDescription: String? = "The microphone did not answer"
  }

  func watch() {
    let center = NotificationCenter.default
    let pause = { tell("pausePlayback") }
    center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: nil) { note in
      let kind = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
      if kind == AVAudioSession.InterruptionType.began.rawValue { pause() }
    }
    center.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: nil) { note in
      let reason = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
      if reason == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue { pause() }
    }
    center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: nil) { _ in pause() }
  }

  /// The engine says `sound` on its own thread before it opens the output, whose clock drives playback, so the session
  /// is active when this returns.
  func heard(_ json: String) {
    let on = (read(json)?["on"] as? Bool) ?? false
    Work.shared.plays(on)
    queue.sync {
      self.on = on
      if on { take() }
    }
    if !on {
      queue.asyncAfter(deadline: .now() + 0.5) {
        guard !self.on, !self.recording else { return }
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
      }
    }
  }

  /// While the microphone is open, playback stays on the speaker instead of the earpiece, and wireless earphones keep
  /// their full sound while the phone's own microphone listens. Afterwards the sound is the engine's again. `done`
  /// hears the microphone's name, or why it cannot be used, also when the system does not answer in `patience`.
  func record(_ recording: Bool, done: @escaping (Result<String?, Error>) -> Void) {
    let lock = NSLock()
    var waiting = true
    let answer = { (result: Result<String?, Error>) in
      lock.lock()
      let first = waiting
      waiting = false
      lock.unlock()
      if first { done(result) }
    }
    queue.async {
      self.recording = recording
      let session = AVAudioSession.sharedInstance()
      do {
        if recording {
          try session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker, .allowBluetoothA2DP])
          try session.setActive(true)
        } else {
          try session.setCategory(.playback, mode: .moviePlayback)
          if !self.on { try? session.setActive(false, options: .notifyOthersOnDeactivation) }
        }
        answer(.success(session.currentRoute.inputs.first?.portName))
      } catch {
        answer(.failure(error))
      }
    }
    DispatchQueue.global().asyncAfter(deadline: .now() + patience) { answer(.failure(NoAnswer())) }
  }

  private func take() {
    let session = AVAudioSession.sharedInstance()
    do {
      if session.category != .playAndRecord { try session.setCategory(.playback, mode: .moviePlayback) }
      try session.setActive(true)
    } catch {
      NSLog("Nuzky sound: %@", String(describing: error))
    }
  }
}

/// The work the user may leave the phone to, as the engine's job events tell of it (`lasting` in `jobs.rs`). While it
/// runs in Nuzky the screen stays on. iOS 26 lets it go on in the background, with its progress and Stop in the system,
/// each piece as a task of its own; when iOS or the user stops one, the work is cancelled and JavaScript hears
/// `backgroundExpired`. Work that needs the GPU gets such a task only where the phone lets apps use the GPU in the
/// background. Without one it waits for the user to come back, which JavaScript hears as `staysOpen`, and other work
/// has the half a minute iOS gives an app that is left.
final class Work {
  static let shared = Work()

  private final class Piece {
    let title: String
    let label: String
    let gpu: Bool
    var fraction = 0.0
    var units: Int64 = 0
    var task: BGTask?

    init(title: String, label: String, gpu: Bool) {
      self.title = title
      self.label = label
      self.gpu = gpu
    }
  }

  private static let units: Int64 = 10_000
  private let queue = DispatchQueue(label: "com.tomasmach.nuzky.work")
  private let order = DispatchQueue(label: "com.tomasmach.nuzky.where")
  private var pieces: [String: Piece] = [:]
  private var playing = false
  private var away = false
  private var grace = UIBackgroundTaskIdentifier.invalid
  private var beat: DispatchSourceTimer?

  func watch() {
    let center = NotificationCenter.default
    center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: nil) { _ in
      let short = self.queue.sync {
        self.away = true
        return self.pieces.values.contains { $0.task == nil && !$0.gpu }
      }
      if short { self.askForGrace() }
      self.order.sync { self.tellWhere() }
    }
    center.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: nil) { _ in
      self.queue.sync { self.away = false }
      self.endGrace()
      self.order.sync { self.tellWhere() }
    }
    // Swiped away in the app switcher, Nuzky may end without going to the background first.
    center.addObserver(forName: UIApplication.willTerminateNotification, object: nil, queue: nil) { _ in
      self.queue.sync { self.away = true }
      self.order.sync { self.tellWhere() }
    }
  }

  /// Tells the engine where Nuzky is now and whether it may use the GPU. On `order`, so a task that ends as the user
  /// comes back cannot hold the engine after them.
  private func tellWhere() {
    let (away, gpu) = queue.sync { (self.away, self.usesGpu) }
    tell("background", ["on": away, "gpu": gpu])
  }

  func plays(_ on: Bool) {
    queue.async {
      self.playing = on
      self.keepAwake()
    }
  }

  func report(_ json: String) {
    guard let info = read(json), let id = info["id"] as? String else { return }
    queue.async {
      if (info["lasting"] as? Bool) == true {
        let piece = Piece(
          title: info["title"] as? String ?? "Nuzky", label: info["label"] as? String ?? "",
          gpu: (info["gpu"] as? Bool) ?? false)
        self.pieces[id] = piece
        self.keepAwake()
        if #available(iOS 26.0, *), self.ask(for: piece, id) { return }
        if piece.gpu { self.send("staysOpen", id) }
        return
      }
      guard let piece = self.pieces[id] else { return }
      if (info["done"] as? Bool) == true {
        self.end(id, ok: info["error"] == nil || info["error"] is NSNull)
      } else {
        piece.fraction = min(max((info["progress"] as? Double) ?? piece.fraction, 0), 1)
      }
    }
  }

  /// Whether a task that may use the GPU runs. On `queue`.
  private var usesGpu: Bool { pieces.values.contains { $0.gpu && $0.task != nil } }

  /// On `queue`.
  private func keepAwake() {
    let on = playing || !pieces.isEmpty
    DispatchQueue.main.async { UIApplication.shared.isIdleTimerDisabled = on }
  }

  /// On `queue`.
  private func end(_ id: String, ok: Bool) {
    guard let piece = pieces.removeValue(forKey: id) else { return }
    let hadGpu = piece.gpu && piece.task != nil
    if #available(iOS 26.0, *), let task = piece.task as? BGContinuedProcessingTask {
      if ok { task.progress.completedUnitCount = Work.units }
      task.setTaskCompleted(success: ok)
    }
    piece.task = nil
    if !pieces.values.contains(where: { $0.task != nil }) {
      beat?.cancel()
      beat = nil
    }
    keepAwake()
    if away && hadGpu && !usesGpu { order.async { self.tellWhere() } }
    if pieces.isEmpty { DispatchQueue.main.async { self.endGrace() } }
  }

  private func send(_ kind: String, _ id: String) {
    NuzkyEngineModule.current?.sendEvent("onEngine", ["kind": kind, "json": "{\"id\":\"\(id)\"}"])
  }

  /// Asks iOS to let `piece` go on in the background; false when it will not. On `queue`.
  @available(iOS 26.0, *)
  private func ask(for piece: Piece, _ id: String) -> Bool {
    if piece.gpu && !BGTaskScheduler.supportedResources.contains(.gpu) { return false }
    let identifier = "\(Bundle.main.bundleIdentifier ?? "com.tomasmach.nuzky").work.\(UUID().uuidString)"
    let registered = BGTaskScheduler.shared.register(forTaskWithIdentifier: identifier, using: queue) { task in
      guard let task = task as? BGContinuedProcessingTask, let piece = self.pieces[id] else {
        return task.setTaskCompleted(success: true)
      }
      piece.task = task
      task.progress.totalUnitCount = Work.units
      task.expirationHandler = {
        NSLog("Nuzky work: iOS or the user stopped %@", id)
        self.send("backgroundExpired", id)
        self.queue.async { self.end(id, ok: false) }
        tell("cancel", ["id": id])
      }
      self.startBeat()
      if self.away && piece.gpu { self.order.async { self.tellWhere() } }
    }
    guard registered else { return false }
    let request = BGContinuedProcessingTaskRequest(identifier: identifier, title: piece.title, subtitle: piece.label)
    request.strategy = .fail
    if piece.gpu { request.requiredResources = .gpu }
    do {
      try BGTaskScheduler.shared.submit(request)
      return true
    } catch {
      NSLog("Nuzky work: iOS takes no task for %@: %@", id, String(describing: error))
      return false
    }
  }

  /// Moves the tasks' progress every two seconds. iOS ends a task whose progress stands still, so work that cannot say
  /// how far it is, or is between two steps, moves by a hundredth of a per cent.
  @available(iOS 26.0, *)
  private func startBeat() {
    guard beat == nil else { return }
    let timer = DispatchSource.makeTimerSource(queue: queue)
    timer.schedule(deadline: .now(), repeating: 2)
    timer.setEventHandler {
      for piece in self.pieces.values {
        guard let task = piece.task as? BGContinuedProcessingTask else { continue }
        piece.units = min(max(piece.units + 1, Int64(piece.fraction * Double(Work.units))), Work.units - 1)
        task.progress.completedUnitCount = piece.units
      }
    }
    timer.resume()
    beat = timer
  }

  /// On the main thread, before iOS suspends the app.
  private func askForGrace() {
    guard grace == .invalid else { return }
    grace = UIApplication.shared.beginBackgroundTask(withName: "work") { self.endGrace() }
  }

  /// On the main thread.
  private func endGrace() {
    guard grace != .invalid else { return }
    UIApplication.shared.endBackgroundTask(grace)
    grace = .invalid
  }
}

/// The page of a sign-in inside the app, ChatGPT's or the Nuzky account's, and the account's own page, one at a time:
/// the app stays in the foreground, so the engine's listener on 127.0.0.1 gets the redirect, and the address, which can
/// hold the last ID token, never reaches JavaScript. Closing the page sends `signInClosed`, which cancels the sign-in.
final class SignIn: NSObject, ASWebAuthenticationPresentationContextProviding {
  static let shared = SignIn()
  private var session: ASWebAuthenticationSession?

  func handle(_ kind: String, _ json: String) {
    let current = session
    session = nil
    current?.cancel()
    guard kind == "signIn",
      let info = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any],
      let address = info["url"] as? String, let url = URL(string: address)
    else { return }
    var started: ASWebAuthenticationSession?
    let session = ASWebAuthenticationSession(url: url, callbackURLScheme: "nuzky-sign-in") { _, _ in
      DispatchQueue.main.async {
        guard let started, self.session === started else { return }
        self.session = nil
        NuzkyEngineModule.current?.sendEvent("onEngine", ["kind": "signInClosed", "json": "null"])
      }
    }
    started = session
    session.presentationContextProvider = self
    self.session = session
    session.start()
  }

  func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
    let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
    return windows.first(where: \.isKeyWindow) ?? windows.first ?? ASPresentationAnchor()
  }
}

public class PreviewView: ExpoView {
  private static var views = NSHashTable<PreviewView>.weakObjects()
  /// The newest frame of the open project, for a view made after it was drawn: the next one may be long in coming.
  private static var last: CGImage?
  private let ambient = CALayer()
  private let blur = UIVisualEffectView(effect: UIBlurEffect(style: .systemUltraThinMaterialDark))
  private let scrim = CALayer()
  private let video = CALayer()
  private var size = CGSize(width: 9, height: 16)

  public required init(appContext: AppContext? = nil) {
    super.init(appContext: appContext)
    clipsToBounds = true
    ambient.contentsGravity = .resizeAspectFill
    ambient.opacity = 0.55
    scrim.backgroundColor = UIColor(white: 0, alpha: 0.35).cgColor
    video.contentsGravity = .resizeAspect
    video.cornerRadius = 8
    video.masksToBounds = true
    layer.addSublayer(ambient)
    addSubview(blur)
    layer.addSublayer(scrim)
    layer.addSublayer(video)
    PreviewView.views.add(self)
    setAmbient(false)
    if let last = PreviewView.last { present(last) }
  }

  func setAmbient(_ on: Bool) {
    ambient.isHidden = !on
    blur.isHidden = !on
    scrim.isHidden = !on
    video.isHidden = on
  }

  public override func layoutSubviews() {
    super.layoutSubviews()
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    ambient.frame = bounds.insetBy(dx: -40, dy: -40)
    blur.frame = bounds
    scrim.frame = bounds
    video.frame = AVMakeRect(aspectRatio: size, insideRect: bounds)
    CATransaction.commit()
  }

  static func show(_ json: String, _ pixels: Data) {
    guard let info = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any],
      let width = info["width"] as? Int, let height = info["height"] as? Int,
      let provider = CGDataProvider(data: pixels as CFData),
      let image = CGImage(
        width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
        provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    else { return }
    let delay = (info["delay"] as? Double) ?? 0
    DispatchQueue.main.asyncAfter(deadline: .now() + delay) {
      last = image
      for view in views.allObjects {
        view.present(image)
      }
    }
  }

  static func forget() {
    DispatchQueue.main.async { last = nil }
  }

  private func present(_ image: CGImage) {
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    let size = CGSize(width: image.width, height: image.height)
    if size != self.size {
      self.size = size
      video.frame = AVMakeRect(aspectRatio: size, insideRect: bounds)
    }
    video.contents = image
    ambient.contents = image
    CATransaction.commit()
  }
}
