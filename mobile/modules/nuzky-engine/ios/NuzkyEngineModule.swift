import AVFoundation
import AuthenticationServices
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
      DispatchQueue.main.async { UIApplication.shared.isIdleTimerDisabled = true }
    }

    AsyncFunction("call") { (method: String, args: String) -> String in
      guard let answer = nz_call(method, args) else { return "{\"error\":\"No answer\"}" }
      defer { nz_free(answer) }
      return String(cString: answer)
    }

    View(PreviewView.self) {
      Prop("ambient") { (view: PreviewView, ambient: Bool) in view.setAmbient(ambient) }
    }
  }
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
  NuzkyEngineModule.current?.sendEvent("onEngine", ["kind": name, "json": text])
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
