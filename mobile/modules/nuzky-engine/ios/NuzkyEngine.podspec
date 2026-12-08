Pod::Spec.new do |s|
  s.name = 'NuzkyEngine'
  s.version = '0.0.1'
  s.summary = 'The Nuzky engine for the phone app (prototype)'
  s.author = 'Nuzky'
  s.homepage = 'https://nuzky.app'
  s.license = 'GPL-3.0-or-later'
  s.platforms = { :ios => '17.0' }
  s.source = { git: 'https://github.com/nuzkyapp/nuzky.git' }
  s.static_framework = true
  s.dependency 'ExpoModulesCore'
  s.source_files = '*.{h,swift}'
  s.public_header_files = 'nuzky.h'
  s.vendored_frameworks = 'NuzkyEngine.xcframework'
  s.resources = 'licenses'
  s.frameworks = %w[VideoToolbox AudioToolbox CoreMedia CoreVideo Metal MetalKit QuartzCore Accelerate AVFAudio CoreAudio Security CoreGraphics AuthenticationServices BackgroundTasks]
  s.weak_frameworks = 'CoreML'
  s.libraries = %w[c++ z iconv]
  s.pod_target_xcconfig = { 'DEFINES_MODULE' => 'YES' }
end
