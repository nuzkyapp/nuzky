#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <objc/runtime.h>

#include "shell.h"

/* The windows of Blood's ui: their picture is a UiMetalView. */
static NSView *picture_of(NSWindow *window) {
  for (NSView *view in window.contentView.subviews) if ([NSStringFromClass(view.class) isEqualToString:@"UiMetalView"]) return view;
  return nil;
}

static __weak NSWindow *named[2];

static int place_of(NSString *name) { return [name isEqualToString:@"preview"]; }

NSWindow *nz_shell_window_named(NSString *name) { return named[place_of(name)]; }

static NSArray<NSString *> *files_of(id<NSDraggingInfo> drag) {
  NSMutableArray<NSString *> *paths = [NSMutableArray new];
  NSArray<NSURL *> *urls = [drag.draggingPasteboard readObjectsForClasses:@[ NSURL.class ]
                                                                 options:@{NSPasteboardURLReadingFileURLsOnlyKey : @YES}];
  for (NSURL *url in urls) if (url.path) [paths addObject:url.path];
  return paths;
}

static void say_drag(int32_t kind, NSView *view, id<NSDraggingInfo> drag) {
  NSPoint at = [view convertPoint:drag.draggingLocation fromView:nil];
  nz_shell_say(kind, at.x, view.isFlipped ? at.y : view.bounds.size.height - at.y, 0, files_of(drag));
}

static NSDragOperation dragged(NSView *view, SEL cmd, id<NSDraggingInfo> drag) {
  (void)cmd;
  say_drag(NZ_FILES_OVER, view, drag);
  return NSDragOperationCopy;
}

static void left(NSView *view, SEL cmd, id<NSDraggingInfo> drag) {
  (void)view, (void)cmd, (void)drag;
  nz_shell_say(NZ_FILES_LEFT, 0, 0, 0, nil);
}

static BOOL dropped(NSView *view, SEL cmd, id<NSDraggingInfo> drag) {
  (void)cmd;
  say_drag(NZ_FILES_DROPPED, view, drag);
  return YES;
}

static void pinched(NSView *view, SEL cmd, NSEvent *event) {
  (void)cmd;
  NSPoint at = [view convertPoint:event.locationInWindow fromView:nil];
  nz_shell_say(NZ_PINCHED, at.x, view.isFlipped ? at.y : view.bounds.size.height - at.y, (int64_t)(event.magnification * 1e6), nil);
}

static void opened(id delegate, SEL cmd, NSApplication *app, NSArray<NSURL *> *urls) {
  (void)delegate, (void)cmd, (void)app;
  NSMutableArray<NSString *> *paths = [NSMutableArray new];
  for (NSURL *url in urls) if (url.isFileURL && url.path) [paths addObject:url.path];
  if (paths.count) nz_shell_say(NZ_FILES_OPENED, 0, 0, 0, paths);
}

static bool repeats, quits;
static IMP quit_menu, quit_event, quit_system;

/* Blood's ui tells a window asked to close and an app asked to quit alike, so quitting is noted on its way there. */
static void menu_quits(id delegate, SEL cmd, id sender) {
  quits = true;
  ((void (*)(id, SEL, id))quit_menu)(delegate, cmd, sender);
}

static void event_quits(id delegate, SEL cmd, id event, id reply) {
  quits = true;
  ((void (*)(id, SEL, id, id))quit_event)(delegate, cmd, event, reply);
}

static NSApplicationTerminateReply system_quits(id delegate, SEL cmd, id app) {
  quits = true;
  return ((NSApplicationTerminateReply(*)(id, SEL, id))quit_system)(delegate, cmd, app);
}

static IMP take_over(Class class, NSString *name, IMP with) {
  Method method = class_getInstanceMethod(class, NSSelectorFromString(name));
  return method ? method_setImplementation(method, with) : NULL;
}

/* Whether the person quit the app, as with Cmd+Q, since the last call. */
bool nz_shell_quit_asked(void) {
  bool asked = quits;
  quits = false;
  return asked;
}

/* Before the first window: files opened from the Finder arrive while the app launches, and a key that repeats is noted
   before the window hears it. */
void nz_shell_prepare(void) {
  @autoreleasepool {
    Class delegate = NSClassFromString(@"UiAppDelegate");
    if (delegate) {
      class_addMethod(delegate, @selector(application:openURLs:), (IMP)opened, "v@:@@");
      quit_menu = take_over(delegate, @"cmdQuit:", (IMP)menu_quits);
      quit_event = take_over(delegate, @"handleQuitAppleEvent:withReplyEvent:", (IMP)event_quits);
      quit_system = take_over(delegate, @"applicationShouldTerminate:", (IMP)system_quits);
    }
    [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown
                                          handler:^NSEvent *(NSEvent *event) {
                                            repeats = event.isARepeat;
                                            return event;
                                          }];
  }
}

bool nz_shell_key_repeats(void) { return repeats; }

static const double BUTTON_X = 16, BUTTON_STEP = 23, BUTTON_Y = 30;

/* The three buttons stand in the app's own bar, their middle 30 points under its top. AppKit puts them back whenever it lays
   out the title bar, and in full screen they are the system's. */
static void place_buttons(NSWindow *window) {
  if (window.styleMask & NSWindowStyleMaskFullScreen) return;
  NSView *bar = [window standardWindowButton:NSWindowCloseButton].superview, *holder = bar.superview;
  if (!holder) return;
  NSRect frame = holder.frame;
  frame.size.height = 2 * BUTTON_Y;
  frame.origin.y = window.frame.size.height - frame.size.height;
  holder.frame = frame;
  for (int i = 0; i < 3; i++) {
    NSButton *button = [window standardWindowButton:(NSWindowButton)i];
    [button setFrameOrigin:NSMakePoint(BUTTON_X + i * BUTTON_STEP, (bar.frame.size.height - button.frame.size.height) / 2)];
  }
}

static NSWindow *window_titled(NSString *title) {
  for (NSWindow *window in NSApp.windows) if (picture_of(window) && [window.title isEqualToString:title]) return window;
  return nil;
}

/* What Blood's ui leaves out of a window it opened: files dragged in, pinching and the place of its buttons. Does nothing once
   it was done, so it may be called at each turn. */
bool nz_shell_adopt(const uint8_t *title, size_t len, bool preview) {
  if (named[preview] || !NSApp) return named[preview] != nil;
  @autoreleasepool {
    NSWindow *window = window_titled([[NSString alloc] initWithBytes:title length:len encoding:NSUTF8StringEncoding]);
    if (!window) return false;
    named[preview] = window;
    NSView *view = picture_of(window);
    class_addMethod(view.class, @selector(magnifyWithEvent:), (IMP)pinched, "v@:@");
    if (preview) {
      window.backgroundColor = NSColor.blackColor;
      return true;
    }
    class_addMethod(view.class, @selector(draggingEntered:), (IMP)dragged, "Q@:@");
    class_addMethod(view.class, @selector(draggingUpdated:), (IMP)dragged, "Q@:@");
    class_addMethod(view.class, @selector(draggingExited:), (IMP)left, "v@:@");
    class_addMethod(view.class, @selector(performDragOperation:), (IMP)dropped, "c@:@");
    [view registerForDraggedTypes:@[ NSPasteboardTypeFileURL ]];
    window.backgroundColor = [NSColor colorWithSRGBRed:6 / 255.0 green:6 / 255.0 blue:7 / 255.0 alpha:1];
    place_buttons(window);
    for (NSNotificationName name in @[ NSWindowDidResizeNotification, NSWindowDidExitFullScreenNotification, NSWindowDidBecomeKeyNotification,
                                       NSWindowDidResignKeyNotification, NSWindowDidChangeBackingPropertiesNotification ]) {
      [NSNotificationCenter.defaultCenter addObserverForName:name object:window queue:nil usingBlock:^(NSNotification *note) {
        place_buttons(note.object);
      }];
    }
    return true;
  }
}

/* The title moves the buttons back. */
void nz_shell_settle_buttons(void) {
  if (named[0]) place_buttons(named[0]);
}

bool nz_shell_full_screen(void) { return named[0] && (named[0].styleMask & NSWindowStyleMaskFullScreen); }

/* Fills the screen under the menu bar, as a double click on the title bar does; one that does already stays. */
void nz_shell_maximize(void) {
  NSWindow *window = named[0];
  if (window && !window.zoomed && !(window.styleMask & NSWindowStyleMaskFullScreen)) [window zoom:nil];
}

/* Where the preview window is: x and y of its top left from the top left of the first screen, and the size of its content. In
   full screen, the place of a window of `*w` by `*h` in the middle of that screen. */
bool nz_shell_preview_place(double *x, double *y, double *w, double *h) {
  NSWindow *window = named[1];
  if (!window) return false;
  double top = NSMaxY(NSScreen.screens.firstObject.frame);
  if (window.styleMask & NSWindowStyleMaskFullScreen) {
    NSRect screen = window.screen.frame;
    *x = NSMidX(screen) - *w / 2;
    *y = top - NSMidY(screen) - *h / 2;
    return true;
  }
  NSRect frame = window.frame, content = [window contentRectForFrameRect:frame];
  *x = frame.origin.x;
  *y = top - NSMaxY(frame);
  *w = content.size.width;
  *h = content.size.height;
  return true;
}

/* Puts the preview window where it was, when that screen is still there. */
void nz_shell_put_preview(double x, double y) {
  NSWindow *window = named[1];
  double top = NSMaxY(NSScreen.screens.firstObject.frame);
  for (NSScreen *screen in NSScreen.screens)
    if (NSPointInRect(NSMakePoint(x + 40, top - y - 20), screen.frame)) {
      [window setFrameTopLeftPoint:NSMakePoint(x, top - y)];
      return;
    }
}

void nz_shell_show_preview(void) {
  NSWindow *window = named[1];
  if (window.miniaturized) [window deminiaturize:nil];
  [window makeKeyAndOrderFront:nil];
}

bool nz_shell_reduced_motion(void) { return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion; }

bool nz_shell_twelve_hours(void) {
  @autoreleasepool {
    return [[NSDateFormatter dateFormatFromTemplate:@"j" options:0 locale:NSLocale.currentLocale] containsString:@"a"];
  }
}

/* The room a window may take on the main screen, without the menu bar and the Dock. */
void nz_shell_screen(double *w, double *h) {
  @autoreleasepool {
    NSSize size = NSScreen.mainScreen.visibleFrame.size;
    *w = size.width;
    *h = size.height;
  }
}

/* Wakes the loop at every refresh of the display while frames of a video wait for theirs. */
@interface NzTicks : NSObject
@property(strong) CADisplayLink *link;
@property CFTimeInterval last;
@end
@implementation NzTicks
- (void)tick:(CADisplayLink *)link {
  bool heard = self.last > 0;
  self.last = link.timestamp;
  if (!heard) nz_shell_say(0, 0, 0, 0, nil);
}
@end

static NzTicks *ticks;

void nz_shell_follow_display(bool on) {
  if (!on && !ticks) return;
  @autoreleasepool {
    if (!ticks && named[0]) {
      ticks = [NzTicks new];
      ticks.link = [named[0] displayLinkWithTarget:ticks selector:@selector(tick:)];
      [ticks.link addToRunLoop:NSRunLoop.mainRunLoop forMode:NSRunLoopCommonModes];
    }
    ticks.link.paused = !on;
  }
}

/* Whether the display was refreshed since the last call, and how long ago. */
bool nz_shell_ticked(uint64_t *age_ns) {
  if (ticks.last <= 0) return false;
  double age = CACurrentMediaTime() - ticks.last;
  *age_ns = age > 0 ? (uint64_t)(age * 1e9) : 0;
  ticks.last = 0;
  return true;
}
