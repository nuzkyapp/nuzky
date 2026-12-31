/* The app's own code for the system's dialogs, blood/shell/native/dialogs.m, over a window that lies outside of every display.
   Every dialog is see-through as well, so nothing shows. Ends with 0 when a dialog macOS shows stays open, one it leaves off
   the screen closes by itself and is told, and the check of a closed dialog leaves the next one alone. */
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <objc/runtime.h>
#include "shell.h"

void nz_shell_pick_files(int64_t id, const uint8_t *title, size_t title_len, const uint8_t *folder, size_t folder_len,
                         const uint8_t *extensions, size_t extensions_len, bool folders, bool several, double grace);
void nz_shell_pick_save(int64_t id, const uint8_t *title, size_t title_len, const uint8_t *folder, size_t folder_len,
                        const uint8_t *name, size_t name_len, const uint8_t *extensions, size_t extensions_len, double grace);
int CGSMainConnectionID(void);
int CGSOrderWindow(int connection, int window, int place, int relative);

static const double GRACE = 2.0;
static NSWindow *window;
static int hidden, picked;
static int64_t answered;

NSWindow *nz_shell_window_named(NSString *name) { return [name isEqual:@"main"] ? window : nil; }

void nz_shell_say(int32_t kind, double x, double y, int64_t id, NSArray<NSString *> *texts) {
  if (kind == NZ_DIALOG_HIDDEN) hidden++;
  if (kind == NZ_PICKED) { picked++; answered = texts.count ? -1 : id; }
}

static void rest(double seconds) { [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:seconds]]; }

static bool until(bool (^ready)(void), double seconds) {
  NSDate *end = [NSDate dateWithTimeIntervalSinceNow:seconds];
  while (!ready() && end.timeIntervalSinceNow > 0) rest(0.02);
  return ready();
}

static NSSavePanel *sheet(void) { return (NSSavePanel *)window.attachedSheet; }

static bool shows(NSWindow *of) {
  NSArray *all = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow, (CGWindowID)of.windowNumber));
  for (NSDictionary *one in all) if ([one[(id)kCGWindowIsOnscreen] boolValue]) return true;
  return false;
}

static void check(bool ok, const char *what) {
  if (ok) return;
  fprintf(stderr, "%s (hidden %d, picked %d, sheet %d)\n", what, hidden, picked, sheet() != nil);
  exit(1);
}

static void folder(int64_t id) { nz_shell_pick_files(id, (const uint8_t *)"Save exports to", 15, NULL, 0, NULL, 0, true, false, GRACE); }

static void cancel(void) {
  [sheet() cancel:nil];
  check(until(^{ return (bool)(sheet() == nil); }, 5), "Cancel does not close the dialog");
}

/* The view the app prefers in dialogs is a setting that would stay on this computer. */
static void keep_nothing(id defaults, SEL _cmd, NSInteger value, NSString *key) {}

int main(int argc, char **argv) {
  @autoreleasepool {
    class_replaceMethod(NSUserDefaults.class, @selector(setInteger:forKey:), (IMP)keep_nothing, "v@:q@");
    NSApplication *app = NSApplication.sharedApplication;
    app.activationPolicy = NSApplicationActivationPolicyAccessory;
    [NSNotificationCenter.defaultCenter addObserverForName:NSWindowWillBeginSheetNotification object:nil queue:nil usingBlock:^(NSNotification *n) {
      window.attachedSheet.alphaValue = 0;
    }];
    window = [[NSWindow alloc] initWithContentRect:NSMakeRect(-30000, -30000, 900, 700) styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    window.alphaValue = 0;
    [window orderBack:nil];
    [app finishLaunching];
    rest(0.2);
    check(shows(window), "the window server does not have the window");

    const char *movies = argv[1];
    nz_shell_pick_save(1, NULL, 0, (const uint8_t *)movies, strlen(movies), (const uint8_t *)"Talk.srt", 8, (const uint8_t *)"srt", 3, GRACE);
    sheet().alphaValue = 0;
    check(until(^{ return shows(sheet()); }, 10), "the dialog does not come onto the screen");
    check([sheet().nameFieldStringValue hasPrefix:@"Talk"] && [sheet().directoryURL.path.lastPathComponent isEqual:@(movies).lastPathComponent], "the dialog offers another name or folder");
    rest(GRACE + 0.7);
    check(sheet() != nil && !hidden && !picked, "a dialog that shows does not stay open");
    cancel();
    check(until(^{ return (bool)(picked == 1); }, 2) && answered == 1, "Cancel is not answered");

    folder(2);
    sheet().alphaValue = 0;
    rest(0.5);
    cancel();
    NSDate *began = NSDate.date;
    folder(3);
    sheet().alphaValue = 0;
    check(until(^{ return shows(sheet()); }, 10), "the next dialog does not come onto the screen");
    CGSOrderWindow(CGSMainConnectionID(), (int)sheet().windowNumber, 0, 0);
    check(until(^{ return (bool)!shows(sheet()); }, 2), "the dialog cannot be taken off the screen");
    check(until(^{ return (bool)(hidden == 1); }, GRACE + 3), "a dialog off the screen is not told");
    check(-began.timeIntervalSinceNow > GRACE - 0.05, "the check of a closed dialog closes the next one");
    check(until(^{ return (bool)(sheet() == nil && picked == 3); }, 3) && answered == 3, "a dialog off the screen does not close");
    puts("ok");
  }
  return 0;
}
