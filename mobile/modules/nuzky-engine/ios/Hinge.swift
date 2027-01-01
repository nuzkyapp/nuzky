import UIKit

/// Tells JavaScript whether the phone is half-folded, as on a table, from iOS 27.1 on a phone that folds.
@MainActor
final class Hinge {
  static let shared = Hinge()
  private var watching = false
  private var half = false

  func watch() {
    guard !watching, #available(iOS 27.1, *) else { return }
    let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
    guard let window = windows.first(where: \.isKeyWindow) ?? windows.first else { return }
    watching = true
    window.addInteraction(
      UIHingeInteraction { [weak self] _, update in
        self?.tell(update.hinge?.status == .partiallyOpen)
      })
  }

  private func tell(_ now: Bool) {
    guard now != half else { return }
    half = now
    NuzkyEngineModule.current?.sendEvent("onEngine", ["kind": "hinge", "json": "{\"half\":\(now)}"])
  }
}
