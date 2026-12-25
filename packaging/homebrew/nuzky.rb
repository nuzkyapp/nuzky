cask "nuzky" do
  version "0.1.15-alpha"
  sha256 "fdc14938281cb7b6340d2ceebf292d613e89c2c362386552cff687edaa3d1773"

  url "https://github.com/nuzkyapp/nuzky/releases/download/v#{version}/Nuzky_#{version}_aarch64.dmg",
      verified: "github.com/nuzkyapp/nuzky/"
  name "Nuzky"
  desc "Video editor with transcript cutting, local captions and AI agents"
  homepage "https://nuzky.app/"

  livecheck do
    url :url
    regex(/^v?(\d+(?:\.\d+)+(?:-[\w.]+)?)$/i)
    strategy :github_latest
  end

  auto_updates true
  depends_on arch: :arm64
  depends_on macos: :sequoia

  app "Nuzky.app"
  binary "#{appdir}/Nuzky.app/Contents/Resources/bin/nuzky"

  zap trash: [
    "~/Library/Caches/app.nuzky",
    "~/Library/Caches/nuzky",
    "~/Library/WebKit/app.nuzky",
  ]
end
