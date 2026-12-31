#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <QuartzCore/QuartzCore.h>
#import <objc/message.h>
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
  if (view.window != named[0]) return;
  NSPoint at = [view convertPoint:event.locationInWindow fromView:nil];
  nz_shell_say(NZ_PINCHED, at.x, view.isFlipped ? at.y : view.bounds.size.height - at.y, (int64_t)(event.magnification * 1e6), nil);
}

static void opened(id delegate, SEL cmd, NSApplication *app, NSArray<NSURL *> *urls) {
  (void)delegate, (void)cmd, (void)app;
  NSMutableArray<NSString *> *paths = [NSMutableArray new];
  for (NSURL *url in urls) if (url.isFileURL && url.path) [paths addObject:url.path];
  if (paths.count) nz_shell_say(NZ_FILES_OPENED, 0, 0, 0, paths);
}

/* What the person last did with the first button, which the loop hears of only afterwards. */
static NSEvent *press, *lift;
static bool carried, zooms;

static bool same_place(NSEvent *one, NSEvent *other) { return NSEqualPoints(one.locationInWindow, other.locationInWindow) && one.windowNumber == other.windowNumber; }

/* What the person chose in System Settings for a double click on a title bar. */
static void bar_double_click(NSWindow *window) {
  if (!window || window.styleMask & NSWindowStyleMaskFullScreen) return;
  NSString *does = [NSUserDefaults.standardUserDefaults stringForKey:@"AppleActionOnDoubleClick"];
  if ([does isEqualToString:@"None"]) return;
  if ([does isEqualToString:@"Minimize"]) [window miniaturize:nil];
  else [window zoom:nil];
}

/* Notes a press and the lifting after it. macOS keeps the lifting to itself when it moved the window, so the loop gets one
   before the next event. */
static NSEvent *follow_press(NSApplication *app, NSEvent *event) {
  if (event.type == NSEventTypeLeftMouseDown) {
    press = event;
    lift = nil;
    carried = zooms = false;
  } else if (event.type == NSEventTypeLeftMouseUp) {
    lift = event;
    carried = false;
    if (zooms && same_place(press, lift)) dispatch_async(dispatch_get_main_queue(), ^{ bar_double_click(named[0]); });
    zooms = false;
  } else if (carried && !(NSEvent.pressedMouseButtons & 1)) {
    carried = false;
    [app postEvent:event atStart:YES];
    return [NSEvent mouseEventWithType:NSEventTypeLeftMouseUp location:press.locationInWindow modifierFlags:0 timestamp:event.timestamp windowNumber:press.windowNumber context:nil eventNumber:press.eventNumber clickCount:press.clickCount pressure:0];
  }
  return event;
}

/* The person pressed the first button where the top bar is empty: the window follows the pointer, and a second click does what
   it does on a title bar. */
void nz_shell_press_bar(void) {
  NSWindow *window = named[0];
  if (!window || !press || press.window != window) return;
  if (press.clickCount % 2 == 0) {
    if (!lift) zooms = true;
    else if (same_place(press, lift)) bar_double_click(window);
  } else if (!lift && !(window.styleMask & NSWindowStyleMaskFullScreen)) {
    carried = true;
    [window performWindowDragWithEvent:press];
  }
}

@interface NSView (NzPress)
- (void)pushNonPanelMouseDown:(NSEvent *)event button:(uint32_t)button;
@end

static IMP own_press;

/* Blood's view passes each press on to the window, which would move by the upper part of the bar whatever stands there. */
static void pressed(NSView *view, SEL cmd, NSEvent *event) {
  if (view.window == named[0] && [view respondsToSelector:@selector(pushNonPanelMouseDown:button:)]) [view pushNonPanelMouseDown:event button:0];
  else ((void (*)(id, SEL, id))own_press)(view, cmd, event);
}

static BOOL moves_no_window(NSView *view, SEL cmd) {
  (void)view, (void)cmd;
  return NO;
}

/* Ctrl+Cmd+Space, which macOS puts into the Edit menu: Blood's loop asks that menu for no key. */
static NSEvent *open_symbols(NSApplication *app, NSEvent *event) {
  const NSEventModifierFlags all = NSEventModifierFlagCommand | NSEventModifierFlagControl | NSEventModifierFlagOption | NSEventModifierFlagShift;
  if (event.type != NSEventTypeKeyDown || event.keyCode != kVK_Space || (event.modifierFlags & all) != (NSEventModifierFlagCommand | NSEventModifierFlagControl)) return event;
  if (!event.isARepeat) [app orderFrontCharacterPalette:nil];
  return [NSEvent otherEventWithType:NSEventTypeApplicationDefined location:NSZeroPoint modifierFlags:0 timestamp:event.timestamp windowNumber:0 context:nil subtype:0 data1:0 data2:0];
}

static bool repeats, fresh, quits;
static uint16_t held;
static IMP quit_menu, quit_event, quit_system, own_next;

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

/* Blood's loop takes the keys from the queue itself and never sends them on, so a monitor of events would not see them. */
static NSEvent *next_event(NSApplication *app, SEL cmd, NSEventMask mask, NSDate *until, NSRunLoopMode mode, BOOL take) {
  NSEvent *event = ((NSEvent * (*)(id, SEL, NSEventMask, NSDate *, NSRunLoopMode, BOOL)) own_next)(app, cmd, mask, until, mode, take);
  if (!take || !event) return event;
  event = open_symbols(app, follow_press(app, event));
  switch (event.type) {
    case NSEventTypeKeyDown:
      repeats = event.isARepeat;
      fresh = fresh || !repeats;
      held = event.keyCode;
      break;
    case NSEventTypeKeyUp:
    case NSEventTypeFlagsChanged:
    case NSEventTypeLeftMouseDown:
    case NSEventTypeRightMouseDown:
    case NSEventTypeOtherMouseDown:
      repeats = fresh = false;
      break;
    default: break;
  }
  return event;
}

uint64_t blood_ui_post_event(uint64_t host, uint64_t kind, uint64_t mods, int64_t a, int64_t b);

static IMP own_insert;

/* An accent chosen from the list of a held key takes the place of the letter before the caret, which Blood's ui leaves standing. */
static void insert_over(NSView<NSTextInputClient> *view, SEL cmd, id text, NSRange over) {
  static const uint64_t key = 7, backspace = 127;
  NSRange selected = view.selectedRange;
  if (over.location != NSNotFound && over.length && !view.hasMarkedText && !selected.length && NSMaxRange(over) == selected.location) {
    uint64_t host = ((uint64_t(*)(id, SEL))objc_msgSend)(view, NSSelectorFromString(@"shellHandle"));
    for (NSUInteger i = 0; i < over.length; i++) blood_ui_post_event(host, key, 0, backspace, 0);
  }
  ((void (*)(id, SEL, id, NSRange))own_insert)(view, cmd, text, over);
}

static uint64_t keyboards = 1;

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
    own_next = take_over(NSApplication.class, @"nextEventMatchingMask:untilDate:inMode:dequeue:", (IMP)next_event);
    [NSNotificationCenter.defaultCenter addObserverForName:NSTextInputContextKeyboardSelectionDidChangeNotification
                                                    object:nil
                                                     queue:NSOperationQueue.mainQueue
                                                usingBlock:^(NSNotification *note) {
                                                  (void)note;
                                                  keyboards++;
                                                  nz_shell_say(0, 0, 0, 0, nil);
                                                }];
  }
}

/* The key that is held and that the system repeats: 0 for none, 1 for Space, 2 for another. A press the loop has not asked
   about yet counts first, as it may come together with the first repeat. */
uint32_t nz_shell_held_key(void) {
  bool pressed = fresh;
  fresh = false;
  if (pressed || !repeats) return 0;
  return held == kVK_Space ? 1 : 2;
}

/* Grows whenever the person takes another keyboard. */
uint64_t nz_shell_keyboard(void) { return keyboards; }

/* What each key types on the keyboard in use, each text ended by a zero: its name on a US keyboard, what it types alone, and
   what with Shift. */
uint64_t nz_shell_key_caps(uint8_t *out, size_t room) {
  static const struct { char place; uint8_t code; } KEYS[] = {
    {'1', kVK_ANSI_1}, {'2', kVK_ANSI_2}, {'3', kVK_ANSI_3}, {'4', kVK_ANSI_4}, {'5', kVK_ANSI_5}, {'6', kVK_ANSI_6}, {'7', kVK_ANSI_7}, {'8', kVK_ANSI_8}, {'9', kVK_ANSI_9}, {'0', kVK_ANSI_0},
    {'-', kVK_ANSI_Minus}, {'=', kVK_ANSI_Equal}, {'[', kVK_ANSI_LeftBracket}, {']', kVK_ANSI_RightBracket}, {'\\', kVK_ANSI_Backslash}, {';', kVK_ANSI_Semicolon}, {'\'', kVK_ANSI_Quote},
    {',', kVK_ANSI_Comma}, {'.', kVK_ANSI_Period}, {'/', kVK_ANSI_Slash}, {'`', kVK_ANSI_Grave},
    {'A', kVK_ANSI_A}, {'B', kVK_ANSI_B}, {'C', kVK_ANSI_C}, {'D', kVK_ANSI_D}, {'E', kVK_ANSI_E}, {'F', kVK_ANSI_F}, {'G', kVK_ANSI_G}, {'H', kVK_ANSI_H}, {'I', kVK_ANSI_I}, {'J', kVK_ANSI_J},
    {'K', kVK_ANSI_K}, {'L', kVK_ANSI_L}, {'M', kVK_ANSI_M}, {'N', kVK_ANSI_N}, {'O', kVK_ANSI_O}, {'P', kVK_ANSI_P}, {'Q', kVK_ANSI_Q}, {'R', kVK_ANSI_R}, {'S', kVK_ANSI_S}, {'T', kVK_ANSI_T},
    {'U', kVK_ANSI_U}, {'V', kVK_ANSI_V}, {'W', kVK_ANSI_W}, {'X', kVK_ANSI_X}, {'Y', kVK_ANSI_Y}, {'Z', kVK_ANSI_Z},
  };
  @autoreleasepool {
    NSMutableData *bytes = [NSMutableData new];
    for (size_t i = 0; i < sizeof KEYS / sizeof *KEYS; i++) {
      NSEvent *press = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:0 context:nil
                                      characters:@"" charactersIgnoringModifiers:@"" isARepeat:NO keyCode:KEYS[i].code];
      [bytes appendBytes:(char[]){KEYS[i].place, 0} length:2];
      for (int shift = 0; shift < 2; shift++) {
        const char *typed = [press charactersByApplyingModifiers:shift ? NSEventModifierFlagShift : 0].UTF8String ?: "";
        [bytes appendBytes:typed length:strlen(typed) + 1];
      }
    }
    if (bytes.length <= room) memcpy(out, bytes.bytes, bytes.length);
    return bytes.length;
  }
}

/* The shapes of the pointer, by their place in `nz.ui.kit.Cursor`. Those AppKit keeps to itself are the ones WebKit shows. */
static NSCursor *hidden_shape(NSString *name, NSCursor *instead) {
  SEL shape = NSSelectorFromString(name);
  @try {
    return [NSCursor respondsToSelector:shape] ? ((NSCursor * (*)(id, SEL)) objc_msgSend)(NSCursor.class, shape) : instead;
  } @catch (NSException *gone) {
    return instead;
  }
}

/* One of the system's own shapes, by the folder its picture is in; the first picture of one that moves. */
static NSCursor *kept_shape(NSString *name, NSCursor *instead) {
  static NSMutableDictionary<NSString *, NSCursor *> *kept;
  if (!kept) kept = [NSMutableDictionary new];
  if (!kept[name]) {
    NSString *folder = [@"/System/Library/Frameworks/ApplicationServices.framework/Frameworks/HIServices.framework/Resources/cursors" stringByAppendingPathComponent:name];
    NSImage *picture = [[NSImage alloc] initWithContentsOfFile:[folder stringByAppendingPathComponent:@"cursor.pdf"]];
    NSDictionary *facts = [NSDictionary dictionaryWithContentsOfFile:[folder stringByAppendingPathComponent:@"info.plist"]];
    NSInteger frames = [facts[@"frames"] integerValue];
    if (picture && frames > 1) {
      NSImage *film = picture;
      NSSize one = NSMakeSize(film.size.width, film.size.height / frames);
      picture = [NSImage imageWithSize:one flipped:NO drawingHandler:^BOOL(NSRect at) {
        [film drawInRect:at fromRect:NSMakeRect(0, film.size.height - one.height, one.width, one.height) operation:NSCompositingOperationSourceOver fraction:1];
        return YES;
      }];
    }
    kept[name] = picture ? [[NSCursor alloc] initWithImage:picture hotSpot:NSMakePoint([facts[@"hotx"] doubleValue], [facts[@"hoty"] doubleValue])] : instead;
  }
  return kept[name];
}

static NSCursor *shape_of(uint32_t code) {
  switch (code) {
    case 1: return NSCursor.pointingHandCursor;
    case 2: return NSCursor.IBeamCursor;
    case 3: return NSCursor.crosshairCursor;
    case 4: return NSCursor.openHandCursor;
    case 5: return NSCursor.closedHandCursor;
    case 6: return kept_shape(@"move", NSCursor.openHandCursor);
    case 7: return hidden_shape(@"_windowResizeEastWestCursor", NSCursor.resizeLeftRightCursor);
    case 8: return hidden_shape(@"_windowResizeNorthSouthCursor", NSCursor.resizeUpDownCursor);
    case 9: return hidden_shape(@"_windowResizeNorthWestSouthEastCursor", NSCursor.crosshairCursor);
    case 10: return hidden_shape(@"_windowResizeNorthEastSouthWestCursor", NSCursor.crosshairCursor);
    case 11: return NSCursor.resizeLeftRightCursor;
    case 12: return NSCursor.resizeUpDownCursor;
    case 13: return NSCursor.operationNotAllowedCursor;
    case 14: return kept_shape(@"busybutclickable", NSCursor.arrowCursor);
    case 15: {
      static NSCursor *none;
      if (!none) none = [[NSCursor alloc] initWithImage:[[NSImage alloc] initWithSize:NSMakeSize(1, 1)] hotSpot:NSZeroPoint];
      return none;
    }
    default: return NSCursor.arrowCursor;
  }
}

static uint32_t shapes[2];

static uint32_t shape_over(NSView *view) { return shapes[view.window && view.window == named[1]]; }

static void lay_shapes(NSView *view, SEL cmd) {
  (void)cmd;
  [view discardCursorRects];
  if (!NSIsEmptyRect(view.bounds)) [view addCursorRect:view.bounds cursor:shape_of(shape_over(view))];
}

static void show_shape(NSView *view, SEL cmd, NSEvent *event) {
  (void)cmd, (void)event;
  [shape_of(shape_over(view)) set];
}

/* Shows this shape while the pointer is over the picture of a window, also while something in it is dragged. */
void nz_shell_point(bool preview, uint32_t code) {
  @autoreleasepool {
    shapes[preview] = code;
    NSWindow *window = named[preview];
    NSView *view = picture_of(window);
    if (!view) return;
    [window invalidateCursorRectsForView:view];
    NSPoint at = [view convertPoint:window.mouseLocationOutsideOfEventStream fromView:nil];
    if (NSEvent.pressedMouseButtons || (window.keyWindow && [view mouse:at inRect:view.bounds])) [shape_of(code) set];
  }
}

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

/* The preview has the system's own title bar over its picture, which keeps its size. */
static void give_title_bar(NSWindow *window) {
  NSSize inside = window.contentView.frame.size;
  window.styleMask &= ~NSWindowStyleMaskFullSizeContentView;
  window.titlebarAppearsTransparent = NO;
  window.titleVisibility = NSWindowTitleVisible;
  window.backgroundColor = NSColor.blackColor;
  [window setContentSize:inside];
  [window center];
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
    class_replaceMethod(view.class, @selector(resetCursorRects), (IMP)lay_shapes, "v@:");
    class_replaceMethod(view.class, @selector(cursorUpdate:), (IMP)show_shape, "v@:@");
    if (!own_insert) own_insert = take_over(view.class, @"insertText:replacementRange:", (IMP)insert_over);
    if (preview) {
      give_title_bar(window);
      return true;
    }
    own_press = take_over(view.class, @"mouseDown:", (IMP)pressed);
    class_addMethod(view.class, @selector(mouseDownCanMoveWindow), (IMP)moves_no_window, "c@:");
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

bool nz_shell_preview_full_screen(void) { return named[1] && (named[1].styleMask & NSWindowStyleMaskFullScreen); }

/* What the menu bar of Blood's ui lacks. */
@interface NzAbout : NSObject
@property(copy) NSString *version;
@end
@implementation NzAbout
- (void)show:(id)sender {
  (void)sender;
  [NSApp orderFrontStandardAboutPanelWithOptions:@{NSAboutPanelOptionApplicationName : @"Nuzky", NSAboutPanelOptionApplicationVersion : self.version}];
}
@end

static NSMenu *add_menu(NSString *title, NSInteger at) {
  NSMenuItem *item = [NSMenuItem new];
  item.submenu = [[NSMenu alloc] initWithTitle:title];
  [NSApp.mainMenu insertItem:item atIndex:at];
  return item.submenu;
}

/* About Nuzky with the version, Services, File and Help, as macOS apps have them. */
void nz_shell_fill_menus(const uint8_t *version, size_t len) {
  static NzAbout *about;
  if (about || NSApp.mainMenu.numberOfItems < 1) return;
  @autoreleasepool {
    about = [NzAbout new];
    about.version = [[NSString alloc] initWithBytes:version length:len encoding:NSUTF8StringEncoding];
    NSMenu *app = [NSApp.mainMenu itemAtIndex:0].submenu;
    [app insertItemWithTitle:@"About Nuzky" action:@selector(show:) keyEquivalent:@"" atIndex:0].target = about;
    [app insertItem:NSMenuItem.separatorItem atIndex:1];
    NSMenuItem *services = [app insertItemWithTitle:@"Services" action:NULL keyEquivalent:@"" atIndex:2];
    services.submenu = [NSMenu new];
    NSApp.servicesMenu = services.submenu;
    [app insertItem:NSMenuItem.separatorItem atIndex:3];
    [add_menu(@"File", 1) addItemWithTitle:@"Close Window" action:@selector(performClose:) keyEquivalent:@"w"];
    NSMenu *windows = NSApp.windowsMenu;
    NSInteger closes = [windows indexOfItemWithTarget:nil andAction:@selector(performClose:)];
    if (closes >= 0) {
      [windows itemAtIndex:closes].title = @"Close Window";
      [windows insertItem:NSMenuItem.separatorItem atIndex:closes];
    }
    NSApp.helpMenu = add_menu(@"Help", NSApp.mainMenu.numberOfItems);
  }
}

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

bool nz_shell_more_contrast(void) { return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldIncreaseContrast; }

/* How days and times are written, each text ended by a zero: days in the system's first language, times by the hours the
   person set. Six patterns, both halves of the day, then the short and the whole names of the months. */
uint64_t nz_shell_date_words(uint8_t *out, size_t room) {
  @autoreleasepool {
    NSLocale *here = NSLocale.currentLocale;
    NSLocale *language = [NSLocale localeWithLocaleIdentifier:NSLocale.preferredLanguages.firstObject ?: here.localeIdentifier];
    NSMutableArray<NSString *> *all = [NSMutableArray new];
    for (NSString *wanted in @[ @"dMMM", @"dMMMy", @"dMMMMy" ]) [all addObject:[NSDateFormatter dateFormatFromTemplate:wanted options:0 locale:language] ?: @""];
    for (NSString *wanted in @[ @"jjmm", @"jmm", @"jjmmss" ]) [all addObject:[NSDateFormatter dateFormatFromTemplate:wanted options:0 locale:here] ?: @""];
    NSDateFormatter *names = [NSDateFormatter new];
    names.locale = language;
    [all addObjectsFromArray:@[ names.AMSymbol, names.PMSymbol ]];
    [all addObjectsFromArray:names.shortMonthSymbols];
    [all addObjectsFromArray:names.monthSymbols];
    NSMutableData *bytes = [NSMutableData new];
    for (NSString *text in all) {
      NSString *plain = [text stringByReplacingOccurrencesOfString:@"\u202f" withString:@" "];
      [bytes appendBytes:plain.UTF8String length:strlen(plain.UTF8String) + 1];
    }
    if (bytes.length <= room) memcpy(out, bytes.bytes, bytes.length);
    return bytes.length;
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
