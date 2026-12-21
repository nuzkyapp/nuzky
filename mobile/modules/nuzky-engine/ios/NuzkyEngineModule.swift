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
      try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
      try? AVAudioSession.sharedInstance().setActive(true)
      nz_listen(listener)
      let center = NotificationCenter.default
      center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: nil) { _ in
        if let answer = nz_call("background", "{\"on\":true}") { nz_free(answer) }
      }
      center.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: nil) { _ in
        if let answer = nz_call("background", "{\"on\":false}") { nz_free(answer) }
      }
      DispatchQueue.main.async { UIApplication.shared.isIdleTimerDisabled = true }
    }

    AsyncFunction("call") { (method: String, args: String) -> String in
      guard let answer = nz_call(method, args) else { return "{\"error\":\"No answer\"}" }
      defer { nz_free(answer) }
      return String(cString: answer)
    }

    Function("continueInBackground") { (job: String, title: String) -> String in
      if #available(iOS 26.0, *) {
        return BackgroundExport.shared.start(job: job, title: title)
      }
      return "unavailable"
    }

    AsyncFunction("importMedia") { (id: String, folder: String, token: String) async throws -> String in
      let identifier = id.replacingOccurrences(of: "ph://", with: "")
      return try await MediaImport.shared.copy(identifier, to: URL(fileURLWithPath: folder), token: token) { part in
        importing(["token": token, "progress": part])
      }
    }

    AsyncFunction("pickMedia") { (media: String, folder: String, token: String) async throws -> [String] in
      let screen = await MainActor.run { NuzkyEngineModule.current?.appContext?.utilities?.currentViewController() }
      guard let screen else { return [] }
      let items = await MediaPicker.shared.pick(over: screen)
      let media = URL(fileURLWithPath: media)
      return try await MediaImport.shared.copy(items, to: media, folder: folder, token: token) { index, part in
        importing(["token": token, "progress": part, "index": index, "of": items.count])
      }
    }

    Function("stopImport") { (token: String) in MediaImport.shared.stop(token) }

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
  if name == "job", #available(iOS 26.0, *) {
    BackgroundExport.shared.report(text)
  }
  NuzkyEngineModule.current?.sendEvent("onEngine", ["kind": name, "json": text])
}

/// Lets an export the user started finish after they leave Nuzky: iOS 26 shows its progress and keeps the app running,
/// with the GPU where the phone supports it, until the export ends or iOS stops the task. The engine's job events drive
/// the progress here, so it moves while JavaScript is paused. When iOS stops the task, the export is cancelled and
/// JavaScript hears `backgroundExpired`.
@available(iOS 26.0, *)
final class BackgroundExport {
  static let shared = BackgroundExport()
  private let lock = NSLock()
  private var job: String?
  private var task: BGContinuedProcessingTask?
  private var pending: (fraction: Double, done: Bool, ok: Bool)?

  func start(job: String, title: String) -> String {
    let supported = BGTaskScheduler.supportedResources
    NSLog("Nuzky background export: supportedResources=%ld (gpu=%@)", supported.rawValue, supported.contains(.gpu) ? "yes" : "no")
    lock.withLock {
      self.job = job
      task = nil
      pending = nil
    }
    let identifier = "\(Bundle.main.bundleIdentifier ?? "com.tomasmach.nuzky").export.\(UUID().uuidString)"
    let registered = BGTaskScheduler.shared.register(forTaskWithIdentifier: identifier, using: nil) { task in
      guard let task = task as? BGContinuedProcessingTask else { return task.setTaskCompleted(success: false) }
      self.run(task, job: job)
    }
    guard registered else { return "notRegistered" }
    let submit = { (gpu: Bool) throws in
      let request = BGContinuedProcessingTaskRequest(identifier: identifier, title: title, subtitle: "Exporting")
      request.strategy = .fail
      if gpu { request.requiredResources = .gpu }
      try BGTaskScheduler.shared.submit(request)
    }
    do {
      try submit(supported.contains(.gpu))
      return supported.contains(.gpu) ? "gpu" : "cpu"
    } catch {
      NSLog("Nuzky background export: submitting failed: %@", String(describing: error))
      guard supported.contains(.gpu), (try? submit(false)) != nil else { return "failed" }
      return "cpu"
    }
  }

  private func run(_ task: BGContinuedProcessingTask, job: String) {
    task.progress.totalUnitCount = 1000
    task.expirationHandler = {
      NSLog("Nuzky background export: iOS stopped the task")
      if let answer = nz_call("cancel", "{\"id\":\"\(job)\"}") { nz_free(answer) }
      NuzkyEngineModule.current?.sendEvent("onEngine", ["kind": "backgroundExpired", "json": "{\"id\":\"\(job)\"}"])
      self.finish(task, ok: false)
    }
    let early: (fraction: Double, done: Bool, ok: Bool)? = lock.withLock {
      guard self.job == job else { return (0, true, false) }
      self.task = task
      return pending
    }
    if let early { apply(early, to: task) }
  }

  func report(_ json: String) {
    guard let info = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any],
      let id = info["id"] as? String
    else { return }
    let state = (
      fraction: (info["progress"] as? Double) ?? 0, done: (info["done"] as? Bool) ?? false,
      ok: info["error"] == nil || info["error"] is NSNull
    )
    let task: BGContinuedProcessingTask? = lock.withLock {
      guard id == job else { return nil }
      if self.task == nil { pending = state }
      return self.task
    }
    if let task { apply(state, to: task) }
  }

  private func apply(_ state: (fraction: Double, done: Bool, ok: Bool), to task: BGContinuedProcessingTask) {
    if state.done { return finish(task, ok: state.ok) }
    task.progress.completedUnitCount = Int64(min(max(state.fraction, 0), 1) * 1000)
  }

  private func finish(_ task: BGContinuedProcessingTask, ok: Bool) {
    let current = lock.withLock {
      guard self.task === task else { return false }
      self.task = nil
      job = nil
      return true
    }
    guard current else { return }
    if ok { task.progress.completedUnitCount = task.progress.totalUnitCount }
    task.setTaskCompleted(success: ok)
  }
}

/// Sign in with ChatGPT inside the app: the app stays in the foreground, so the engine's listener on 127.0.0.1 gets
/// the redirect, and the address, which can hold the last ID token, never reaches JavaScript. Closing the page sends
/// `signInClosed`, which cancels the sign-in.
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
      for view in views.allObjects {
        view.present(image)
      }
    }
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
