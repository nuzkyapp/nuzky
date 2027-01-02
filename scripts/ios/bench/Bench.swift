import AVFoundation
import UIKit

/// Runs the phone's engine without the app's screens: each line of `calls.txt` is a method and its JSON arguments, as
/// in `crates/mobile/examples/drive.rs`, and each prints a line of JSON with its answer and what it took.
/// `$DOCS` in the calls and the projects stands for the app's own folder, `$CLIPS` for the ids of the open project's clips
/// on the main video track. `play {"ms":8000}` and `scrub {"times":[…]}` are the bench's own.
private let docs = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
private let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]

private final class Heard {
  static let shared = Heard()
  private let changed = NSCondition()
  private var ended: [String: [String: Any]] = [:]
  private var running: [String: Double] = [:]
  private var frames: [(tUs: Int, late: Bool, width: Int)] = []

  func job(_ job: [String: Any]) {
    guard let id = job["id"] as? String else { return }
    changed.lock()
    if job["done"] as? Bool == true {
      ended[id] = job
      let started = running.removeValue(forKey: id) ?? CACurrentMediaTime()
      let error = job["error"] is NSNull ? nil : job["error"]
      say(["job": id.prefix { $0 != ":" }.description, "wall": CACurrentMediaTime() - started, "error": error ?? ""])
    } else if running[id] == nil {
      running[id] = CACurrentMediaTime()
    }
    changed.broadcast()
    changed.unlock()
  }

  func frame(_ info: [String: Any]) {
    changed.lock()
    frames.append((info["tUs"] as? Int ?? 0, (info["delay"] as? Double ?? 0) <= 0, info["width"] as? Int ?? 0))
    changed.broadcast()
    changed.unlock()
  }

  func takeFrames() -> [(tUs: Int, late: Bool, width: Int)] {
    changed.lock()
    defer { changed.unlock() }
    defer { frames = [] }
    return frames
  }

  func end(of id: String) -> [String: Any] {
    changed.lock()
    defer { changed.unlock() }
    while ended[id] == nil { changed.wait() }
    return ended.removeValue(forKey: id)!
  }

  /// Waits until no job has run for a second.
  func quiet() {
    while true {
      changed.lock()
      while !running.isEmpty { changed.wait() }
      changed.unlock()
      Thread.sleep(forTimeInterval: 1)
      changed.lock()
      let still = running.isEmpty
      changed.unlock()
      if still { return }
    }
  }

  func firstFrame(within seconds: Double) -> Bool {
    let until = Date().addingTimeInterval(seconds)
    changed.lock()
    defer { changed.unlock() }
    while frames.isEmpty { if !changed.wait(until: until) { return false } }
    return true
  }
}

private struct Used {
  var wall = CACurrentMediaTime()
  var cpu = 0.0
  var gpu = 0.0
  var joules = 0.0
  var neural = 0.0
  var footprint = 0.0

  static func now() -> Used {
    var used = Used()
    var info = rusage_info_v6()
    typealias Read = @convention(c) (Int32, Int32, UnsafeMutableRawPointer) -> Int32
    if let symbol = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "proc_pid_rusage") {
      _ = withUnsafeMutablePointer(to: &info) { unsafeBitCast(symbol, to: Read.self)(getpid(), 6, $0) }
    }
    var base = mach_timebase_info_data_t()
    mach_timebase_info(&base)
    let tick = Double(base.numer) / Double(base.denom) / 1e9
    used.cpu = Double(info.ri_user_time + info.ri_system_time) * tick
    used.joules = Double(info.ri_energy_nj) / 1e9
    used.neural = Double(info.ri_lifetime_max_neural_footprint) / 1e6
    used.footprint = Double(info.ri_lifetime_max_phys_footprint) / 1e6
    var power = task_power_info_v2_data_t()
    var count = mach_msg_type_number_t(MemoryLayout<task_power_info_v2_data_t>.size / MemoryLayout<natural_t>.size)
    _ = withUnsafeMutablePointer(to: &power) {
      $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
        task_info(mach_task_self_, task_flavor_t(TASK_POWER_INFO_V2), $0, &count)
      }
    }
    used.gpu = Double(power.gpu_energy.task_gpu_utilisation) / 1e9
    return used
  }
}

private func parse(_ text: String) -> Any? { try? JSONSerialization.jsonObject(with: Data(text.utf8), options: .fragmentsAllowed) }

private func call(_ method: String, _ args: String) -> [String: Any] {
  guard let answer = nz_call(method, args) else { return ["error": "No answer"] }
  defer { nz_free(answer) }
  return parse(String(cString: answer)) as? [String: Any] ?? [:]
}

private func say(_ value: [String: Any]) {
  let data = try! JSONSerialization.data(withJSONObject: value, options: [.sortedKeys, .withoutEscapingSlashes])
  print("BENCH " + String(decoding: data, as: UTF8.self))
  fflush(stdout)
}

private func percentile(_ values: [Double], _ part: Double) -> Double {
  let sorted = values.sorted()
  return sorted.isEmpty ? 0 : sorted[min(sorted.count - 1, Int(Double(sorted.count) * part))]
}

private func play(_ args: [String: Any]) -> [String: Any] {
  let ms = args["ms"] as? Int ?? 8000
  _ = call("seek", "{\"tUs\":\(args["fromUs"] as? Int ?? 0)}")
  Thread.sleep(forTimeInterval: 1)
  _ = Heard.shared.takeFrames()
  let before = Used.now()
  _ = call("play", "{}")
  Thread.sleep(forTimeInterval: Double(ms) / 1000)
  _ = call("pause", "{}")
  let after = Used.now()
  let frames = Heard.shared.takeFrames()
  let times = Set(frames.map(\.tUs)).sorted()
  let span = Double((times.last ?? 0) - (times.first ?? 0)) / 1e6
  return [
    "shown": times.count, "due": Int((span * Double(args["fps"] as? Int ?? 30)).rounded()) + 1,
    "late": frames.filter(\.late).count, "widths": Set(frames.map(\.width)).sorted(), "played": span,
    "cpuCores": (after.cpu - before.cpu) / (after.wall - before.wall),
    "gpuShare": (after.gpu - before.gpu) / (after.wall - before.wall),
    "watts": (after.joules - before.joules) / (after.wall - before.wall),
  ]
}

private func scrub(_ args: [String: Any]) -> [String: Any] {
  var took: [Double] = []
  var missed = 0
  for time in args["times"] as? [Int] ?? [] {
    _ = Heard.shared.takeFrames()
    let start = CACurrentMediaTime()
    _ = call("seek", "{\"tUs\":\(time)}")
    if Heard.shared.firstFrame(within: 5) { took.append((CACurrentMediaTime() - start) * 1000) } else { missed += 1 }
    Thread.sleep(forTimeInterval: 0.25)
  }
  return ["medianMs": percentile(took, 0.5), "p95Ms": percentile(took, 0.95), "missed": missed, "seeks": took.count]
}

private let listener: NzListener = { kind, json, data, len in
  guard let kind, let json else { return }
  let info = parse(String(cString: json)) as? [String: Any] ?? [:]
  switch String(cString: kind) {
  case "job": Heard.shared.job(info)
  case "frame":
    Heard.shared.frame(info)
    if let data, len > 0 { Screen.show(info, Data(bytes: data, count: len)) }
  case "sound":
    if info["on"] as? Bool == true {
      try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback, options: .mixWithOthers)
      try? AVAudioSession.sharedInstance().setActive(true)
    }
  default: break
  }
}

/// Shows frames as the app does (`PreviewView`), so playing costs what it costs there.
private enum Screen {
  static let layer = CALayer()

  static func show(_ info: [String: Any], _ pixels: Data) {
    guard let width = info["width"] as? Int, let height = info["height"] as? Int,
      let provider = CGDataProvider(data: pixels as CFData),
      let image = CGImage(
        width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
        provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    else { return }
    DispatchQueue.main.asyncAfter(deadline: .now() + (info["delay"] as? Double ?? 0)) { layer.contents = image }
  }
}

private func run() {
  let data = docs.appendingPathComponent("nuzky")
  try? FileManager.default.createDirectory(at: data.appendingPathComponent("projects"), withIntermediateDirectories: true)
  for file in (try? FileManager.default.contentsOfDirectory(at: docs.appendingPathComponent("in"), includingPropertiesForKeys: nil)) ?? [] {
    let project = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
    let to = data.appendingPathComponent("projects/\(file.lastPathComponent)")
    try? project.replacingOccurrences(of: "$DOCS", with: docs.path).write(to: to, atomically: true, encoding: .utf8)
  }
  nz_listen(listener)
  say(["call": "setup", "answer": call("setup", "{\"dataDir\":\"\(data.path)\",\"cacheDir\":\"\(caches.path)/nuzky\",\"phone\":\"Bench\"}")])
  var clips = "[]"
  let script = (try? String(contentsOf: docs.appendingPathComponent("calls.txt"), encoding: .utf8)) ?? ""
  for line in script.split(separator: "\n").map({ $0.trimmingCharacters(in: .whitespaces) }) where !line.isEmpty && !line.hasPrefix("#") {
    let parts = line.split(separator: " ", maxSplits: 1).map(String.init)
    let method = parts[0]
    let args = (parts.count > 1 ? parts[1] : "{}").replacingOccurrences(of: "$DOCS", with: docs.path)
      .replacingOccurrences(of: "\"$CLIPS\"", with: clips)
    let given = parse(args) as? [String: Any] ?? [:]
    let before = Used.now()
    var answer: [String: Any]
    switch method {
    case "play": answer = ["ok": play(given)]
    case "scrub": answer = ["ok": scrub(given)]
    case "sleep":
      Thread.sleep(forTimeInterval: Double(given["ms"] as? Int ?? 0) / 1000)
      answer = [:]
    case "quiet":
      Heard.shared.quiet()
      answer = [:]
    case "remove":
      try? FileManager.default.removeItem(atPath: given["path"] as? String ?? "")
      answer = [:]
    default:
      answer = call(method, args)
      if let id = answer["ok"] as? String, id.contains(":"), !id.contains("/"), !id.contains(" ") {
        answer = Heard.shared.end(of: id)
      }
      if method == "open", let snapshot = answer["ok"] as? [String: Any] {
        let tracks = (snapshot["project"] as? [String: Any])?["tracks"] as? [[String: Any]] ?? []
        let ids = tracks.filter { $0["kind"] as? String == "video" }.map { track in
          (track["clips"] as? [[String: Any]] ?? []).compactMap { $0["id"] as? String }
        }
        let most = ids.max { $0.count < $1.count } ?? []
        clips = String(decoding: (try? JSONSerialization.data(withJSONObject: most)) ?? Data(), as: UTF8.self)
        answer = ["ok": ["clips": most.count, "durationUs": snapshot["durationUs"] ?? 0]]
      }
    }
    let after = Used.now()
    let wall = after.wall - before.wall
    say([
      "call": method, "args": args.count < 400 ? args : "…", "answer": answer, "wall": wall, "cpu": after.cpu - before.cpu,
      "gpu": after.gpu - before.gpu, "cores": (after.cpu - before.cpu) / max(wall, 0.001),
      "gpuShare": (after.gpu - before.gpu) / max(wall, 0.001), "joules": after.joules - before.joules,
      "peakMB": after.footprint, "neuralMB": after.neural, "heat": ProcessInfo.processInfo.thermalState.rawValue,
    ])
  }
  say(["call": "end"])
  exit(0)
}

@main
final class Bench: UIResponder, UIApplicationDelegate {
  func application(
    _ app: UIApplication, configurationForConnecting session: UISceneSession, options: UIScene.ConnectionOptions
  ) -> UISceneConfiguration {
    let configuration = UISceneConfiguration(name: nil, sessionRole: session.role)
    configuration.delegateClass = Window.self
    return configuration
  }
}

final class Window: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?

  /// As the app does, so leaving the bench during an export shows whether the engine waits with the graphics chip.
  func sceneDidEnterBackground(_ scene: UIScene) { away(true) }
  func sceneWillEnterForeground(_ scene: UIScene) { away(false) }

  private func away(_ on: Bool) {
    say(["call": "background", "answer": call("background", "{\"on\":\(on),\"gpu\":false}")])
  }

  func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
    guard let scene = scene as? UIWindowScene, window == nil else { return }
    UIApplication.shared.isIdleTimerDisabled = true
    let window = UIWindow(windowScene: scene)
    window.rootViewController = UIViewController()
    window.makeKeyAndVisible()
    Screen.layer.frame = window.bounds
    Screen.layer.contentsGravity = .resizeAspect
    window.rootViewController?.view.layer.addSublayer(Screen.layer)
    self.window = window
    Thread { run() }.start()
  }
}
