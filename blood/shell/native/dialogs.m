#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

#include "shell.h"

static NSString *text_of(const uint8_t *bytes, size_t len) {
  return len ? [[NSString alloc] initWithBytes:bytes length:len encoding:NSUTF8StringEncoding] : nil;
}

NSWindow *nz_shell_window_named(NSString *name);

/* The window server is asked, since AppKit keeps a sheet attached that never came onto the screen. */
static bool on_screen(NSInteger number) {
  CFArrayRef windows = CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow, (CGWindowID)number);
  if (!windows) return false;
  bool shown = false;
  for (NSDictionary *window in (__bridge NSArray *)windows) shown |= [window[(id)kCGWindowIsOnscreen] boolValue];
  CFRelease(windows);
  return shown;
}

static uint64_t sheets;

/* Closes a dialog that `grace` seconds after it was asked for is not on the screen, as its Cancel would. A window on another
   Space or in the Dock hides its dialog too; that one stays. */
static void watch(NSWindow *window, NSSavePanel *panel, double grace) {
  uint64_t mine = ++sheets;
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(grace * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
    if (mine != sheets || window.attachedSheet != panel || !on_screen(window.windowNumber) || on_screen(panel.windowNumber)) return;
    [panel cancel:nil];
    nz_shell_say(NZ_DIALOG_HIDDEN, 0, 0, 0, nil);
  });
}

static NSArray<UTType *> *types_of(const uint8_t *extensions, size_t len) {
  NSMutableArray<UTType *> *types = [NSMutableArray new];
  for (NSString *extension in [text_of(extensions, len) componentsSeparatedByString:@"\n"]) {
    UTType *type = [UTType typeWithFilenameExtension:extension];
    if (type) [types addObject:type];
  }
  return types;
}

static void begin(NSSavePanel *panel, int64_t id, double grace) {
  NSWindow *window = nz_shell_window_named(@"main");
  void (^picked)(NSModalResponse) = ^(NSModalResponse response) {
    sheets++;
    NSMutableArray<NSString *> *paths = [NSMutableArray new];
    if (response == NSModalResponseOK) {
      if ([panel isKindOfClass:NSOpenPanel.class]) {
        for (NSURL *url in ((NSOpenPanel *)panel).URLs) if (url.path) [paths addObject:url.path];
      } else if (panel.URL.path) {
        [paths addObject:panel.URL.path];
      }
    }
    nz_shell_say(NZ_PICKED, 0, 0, id, paths);
  };
  if (!window) {
    [panel beginWithCompletionHandler:picked];
    return;
  }
  [panel beginSheetModalForWindow:window completionHandler:picked];
  watch(window, panel, grace);
}

/* The next dialog that opens files shows icons, unless the person has picked a view in any app's dialog, which macOS keeps
   for all of them: its columns would play the selected video, for which macOS 15 asked about the microphone. */
static void prefer_icons(void) {
  NSString *view = @"NSNavPanelFileListModeForOpenMode2";
  NSUserDefaults *defaults = NSUserDefaults.standardUserDefaults;
  if (![defaults persistentDomainForName:NSGlobalDomain][view]) [defaults setInteger:3 forKey:view];
}

void nz_shell_pick_files(int64_t id, const uint8_t *title, size_t title_len, const uint8_t *folder, size_t folder_len,
                         const uint8_t *extensions, size_t extensions_len, bool folders, bool several, double grace) {
  @autoreleasepool {
    prefer_icons();
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.canChooseFiles = !folders;
    panel.canChooseDirectories = folders;
    panel.canCreateDirectories = folders;
    panel.allowsMultipleSelection = several;
    NSString *said = text_of(title, title_len), *start = text_of(folder, folder_len);
    if (said) panel.message = said;
    if (start) panel.directoryURL = [NSURL fileURLWithPath:start isDirectory:YES];
    if (!folders && extensions_len) panel.allowedContentTypes = types_of(extensions, extensions_len);
    begin(panel, id, grace);
  }
}

void nz_shell_pick_save(int64_t id, const uint8_t *title, size_t title_len, const uint8_t *folder, size_t folder_len,
                        const uint8_t *name, size_t name_len, const uint8_t *extensions, size_t extensions_len, double grace) {
  @autoreleasepool {
    NSSavePanel *panel = [NSSavePanel savePanel];
    panel.canCreateDirectories = YES;
    panel.extensionHidden = NO;
    NSString *said = text_of(title, title_len), *start = text_of(folder, folder_len), *called = text_of(name, name_len);
    if (said) panel.message = said;
    if (start) panel.directoryURL = [NSURL fileURLWithPath:start isDirectory:YES];
    if (called) panel.nameFieldStringValue = called;
    if (extensions_len) panel.allowedContentTypes = types_of(extensions, extensions_len);
    begin(panel, id, grace);
  }
}
