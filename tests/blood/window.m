/* The app's own code for its windows and menu bar, blood/shell/native/window.m, over the real window code of Blood's ui, in
   windows that nobody sees: AppKit gives a press only to a window that is on, so the main one is wholly see-through and lies
   outside of every display. Whatever else would show a window, move it, open a panel or make this program an app of the Dock
   is only counted. Ends with 0 when all holds. */
#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <objc/runtime.h>
#include "ui_abi.h"
#include "ui_host_abi.h"
#include "shell.h"

uint64_t blood_ui_open(uint64_t w, uint64_t h, const uint8_t *title, uint64_t title_len, uint64_t kind);
uint64_t blood_ui_poll(uint64_t host, uint64_t wait_ms, HostEvent *ev_buf, uint64_t ev_cap);
uint64_t blood_ui_close(uint64_t host);
uint64_t blood_ui_set_min_size(uint64_t host, float w, float h);
void nz_shell_listen(int32_t end);
int32_t nz_shell_said(double *x, double *y, int64_t *number, uint64_t *length);
void nz_shell_take(uint8_t *out, size_t room);
void nz_shell_prepare(void);
bool nz_shell_adopt(const uint8_t *title, size_t len, bool preview);
void nz_shell_fill_menus(const uint8_t *version, size_t len);
void nz_shell_press_bar(void);
bool nz_shell_preview_place(double *x, double *y, double *w, double *h);
void nz_shell_put_preview(double x, double y);

static int shown, drags, zoomed, small, symbols;
static NSDictionary *about;

static void check(bool ok, NSString *what) {
  if (ok) return;
  fprintf(stderr, "%s\n", what.UTF8String);
  exit(1);
}

static void never(id self, SEL cmd, id sender) { (void)self, (void)cmd, (void)sender; shown++; }
static void never_regardless(id self, SEL cmd) { (void)self, (void)cmd; shown++; }
static void activate(id self, SEL cmd, BOOL all) { (void)self, (void)cmd, (void)all; }
static BOOL (*set_policy)(id, SEL, NSInteger);
static BOOL stay_out(id self, SEL cmd, NSInteger policy) { (void)policy; return set_policy(self, cmd, NSApplicationActivationPolicyProhibited); }
static void drag(id self, SEL cmd, NSEvent *event) { (void)self, (void)cmd, (void)event; drags++; }
static void zoom(id self, SEL cmd, id sender) { (void)self, (void)cmd, (void)sender; zoomed++; }
static void miniaturize(id self, SEL cmd, id sender) { (void)self, (void)cmd, (void)sender; small++; }
static void palette(id self, SEL cmd, id sender) { (void)self, (void)cmd, (void)sender; symbols++; }
static void about_panel(id self, SEL cmd, NSDictionary *options) { (void)self, (void)cmd; about = options; }

static IMP replace(Class class, SEL name, IMP with) { return method_setImplementation(class_getInstanceMethod(class, name), with); }

static NSRect as_asked(id self, SEL cmd, NSRect frame, NSScreen *screen) { (void)self, (void)cmd, (void)screen; return frame; }

static HostEvent got[256];
static uint64_t count;

static void poll_all(uint64_t host) {
  count = 0;
  for (int i = 0; i < 4; i++) count += blood_ui_poll(host, 0, got + count, 256 - count);
}

static bool heard(uint32_t kind) {
  for (uint64_t i = 0; i < count; i++) if (got[i].kind == kind) return true;
  return false;
}

static NSWindow *window_called(NSString *title) {
  for (NSWindow *window in NSApp.windows) if ([window.title isEqualToString:title]) return window;
  return nil;
}

static void mouse(NSWindow *window, NSEventType type, double x, double under_top, int clicks) {
  NSPoint at = NSMakePoint(x, window.contentView.frame.size.height - under_top);
  [NSApp postEvent:[NSEvent mouseEventWithType:type location:at modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber context:nil eventNumber:1 clickCount:clicks pressure:1] atStart:NO];
}

static NSString *titles(NSMenu *menu) {
  NSMutableArray *all = [NSMutableArray new];
  for (NSMenuItem *item in menu.itemArray) [all addObject:item.separatorItem ? @"-" : [item.title isEqual:@"NSMenuItem"] ? item.submenu.title : item.title];
  return [all componentsJoinedByString:@", "];
}

static void double_click(uint64_t host, NSWindow *window, NSString *setting) {
  [NSUserDefaults.standardUserDefaults setVolatileDomain:@{@"AppleActionOnDoubleClick" : setting} forName:NSArgumentDomain];
  mouse(window, NSEventTypeLeftMouseDown, 700, 45, 2);
  poll_all(host);
  nz_shell_press_bar();
  mouse(window, NSEventTypeLeftMouseUp, 700, 45, 2);
  poll_all(host);
  [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.05]];
}

int main(void) {
  @autoreleasepool {
    set_policy = (BOOL(*)(id, SEL, NSInteger))replace(NSApplication.class, @selector(setActivationPolicy:), (IMP)stay_out);
    replace(NSApplication.class, @selector(activateIgnoringOtherApps:), (IMP)activate);
    replace(NSApplication.class, @selector(orderFrontCharacterPalette:), (IMP)palette);
    replace(NSApplication.class, @selector(orderFrontStandardAboutPanelWithOptions:), (IMP)about_panel);
    void (*order_back)(id, SEL, id) = (void (*)(id, SEL, id))method_getImplementation(class_getInstanceMethod(NSWindow.class, @selector(orderBack:)));
    replace(NSWindow.class, @selector(constrainFrameRect:toScreen:), (IMP)as_asked);
    for (NSString *name in @[ @"makeKeyAndOrderFront:", @"orderFront:", @"orderBack:" ]) replace(NSWindow.class, NSSelectorFromString(name), (IMP)never);
    replace(NSWindow.class, @selector(orderFrontRegardless), (IMP)never_regardless);
    replace(NSWindow.class, @selector(performWindowDragWithEvent:), (IMP)drag);
    replace(NSWindow.class, @selector(zoom:), (IMP)zoom);
    replace(NSWindow.class, @selector(miniaturize:), (IMP)miniaturize);

    int ends[2];
    pipe(ends);
    nz_shell_listen(ends[1]);
    nz_shell_prepare();
    uint64_t host = blood_ui_open(1440, 900, (const uint8_t *)"Nuzky", 5, UI_WINDOW_START_HIDDEN);
    check(host != 0, @"the window does not open");
    check(nz_shell_adopt((const uint8_t *)"Nuzky", 5, false), @"the window is not found");
    nz_shell_fill_menus((const uint8_t *)"1.2.3", 5);
    NSWindow *main = window_called(@"Nuzky");
    main.alphaValue = 0;
    [main setFrameOrigin:NSMakePoint(-30000, -30000)];
    order_back(main, @selector(orderBack:), nil);
    poll_all(host);

    for (int under = 4; under < 68; under += 8) {
      mouse(main, NSEventTypeLeftMouseDown, 700, under, 1);
      poll_all(host);
      check(heard(4), [NSString stringWithFormat:@"a press %d points under the top is not heard", under]);
      check(drags == 0, [NSString stringWithFormat:@"a press %d points under the top moves the window by itself", under]);
      mouse(main, NSEventTypeLeftMouseUp, 700, under, 1);
      poll_all(host);
      check(heard(5), @"the lifting is not heard");
      nz_shell_press_bar();
      check(drags == 0, @"a press that is over moves the window");
    }
    mouse(main, NSEventTypeLeftMouseDown, 700, 50, 1);
    poll_all(host);
    nz_shell_press_bar();
    check(drags == 1, @"a press on the empty bar does not move the window");
    mouse(main, NSEventTypeMouseMoved, 300, 400, 0);
    poll_all(host);
    check(heard(5) && heard(3), @"the lifting that macOS kept is not made up for");
    check(zoomed == 0 && small == 0, @"a single press zooms");

    double_click(host, main, @"Maximize");
    check(zoomed == 1 && small == 0 && drags == 1, @"a double click does not zoom");
    double_click(host, main, @"Minimize");
    check(zoomed == 1 && small == 1, @"a double click does not minimize when the system says so");
    double_click(host, main, @"None");
    check(zoomed == 1 && small == 1, @"a double click does something when the system says nothing");

    check([titles(NSApp.mainMenu) isEqual:@"Nuzky, File, Edit, View, Window, Help"], titles(NSApp.mainMenu));
    NSMenu *app = [NSApp.mainMenu itemAtIndex:0].submenu;
    check([titles(app) hasPrefix:@"About Nuzky, -, Services, -, Hide Nuzky, Hide Others"] && [titles(app) hasSuffix:@"Quit Nuzky"], titles(app));
    check([titles([NSApp.mainMenu itemAtIndex:1].submenu) isEqual:@"Close Window"], @"File holds something else");
    check(NSApp.servicesMenu == [app itemWithTitle:@"Services"].submenu && NSApp.helpMenu == NSApp.mainMenu.itemArray.lastObject.submenu, @"macOS does not know Services or Help");
    [app performActionForItemAtIndex:0];
    check([about[NSAboutPanelOptionApplicationVersion] isEqual:@"1.2.3"], @"About tells no version");

    [NSApp postEvent:[NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint modifierFlags:NSEventModifierFlagCommand | NSEventModifierFlagControl timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:main.windowNumber context:nil characters:@" " charactersIgnoringModifiers:@" " isARepeat:NO keyCode:kVK_Space] atStart:NO];
    poll_all(host);
    check(symbols == 1 && !heard(7), @"Ctrl+Cmd+Space does not open the symbols alone");

    check([NSApp.delegate applicationShouldHandleReopen:NSApp hasVisibleWindows:NO], @"a press in the Dock does not bring the window back");
    [(id)main.delegate windowDidResignKey:[NSNotification notificationWithName:NSWindowDidResignKeyNotification object:main]];
    poll_all(host);
    check(heard(UI_EV_BLUR), @"going to another app is not heard");

    NSAppleEventDescriptor *open = [NSAppleEventDescriptor appleEventWithEventClass:kCoreEventClass eventID:kAEOpenDocuments targetDescriptor:NSAppleEventDescriptor.currentProcessDescriptor returnID:kAutoGenerateReturnID transactionID:kAnyTransactionID];
    NSAppleEventDescriptor *files = NSAppleEventDescriptor.listDescriptor;
    [files insertDescriptor:[NSAppleEventDescriptor descriptorWithFileURL:[NSURL fileURLWithPath:@"/tmp/talk.nuzky"]] atIndex:0];
    [open setParamDescriptor:files forKeyword:keyDirectObject];
    [open sendEventWithOptions:NSAppleEventSendNoReply timeout:5 error:NULL];
    poll_all(host);
    double x = 0, y = 0;
    int64_t number = 0;
    uint64_t length = 0;
    int32_t kind;
    char path[1024] = {0};
    while ((kind = nz_shell_said(&x, &y, &number, &length)) && kind != NZ_FILES_OPENED) nz_shell_take((uint8_t *)path, length);
    nz_shell_take((uint8_t *)path, length);
    check(kind == NZ_FILES_OPENED && strstr(path, "talk.nuzky"), @"a file from the Finder does not arrive");

    uint64_t other = blood_ui_open(960, 600, (const uint8_t *)"Nuzky Preview", 13, UI_WINDOW_START_HIDDEN);
    blood_ui_set_min_size(other, 320, 240);
    check(nz_shell_adopt((const uint8_t *)"Nuzky Preview", 13, true), @"the preview window is not found");
    NSWindow *preview = window_called(@"Nuzky Preview");
    check(!(preview.styleMask & NSWindowStyleMaskFullSizeContentView) && preview.titleVisibility == NSWindowTitleVisible && !preview.titlebarAppearsTransparent, @"the preview window has no title bar");
    NSSize inside = preview.contentView.frame.size;
    check(inside.width == 960 && inside.height == 600 && preview.frame.size.height > 620, [NSString stringWithFormat:@"the preview is %@ in %@", NSStringFromSize(inside), NSStringFromRect(preview.frame)]);
    check(NSEqualSizes(preview.contentView.subviews.lastObject.frame.size, inside), @"the picture does not fill the preview window");
    check(preview.contentMinSize.width == 320 && preview.contentMinSize.height == 240, @"the preview window's least size changed");
    [preview setContentSize:NSMakeSize(700, 500)];
    nz_shell_put_preview(120, 140);
    double w = 960, h = 600;
    check(nz_shell_preview_place(&x, &y, &w, &h) && x == 120 && y == 140 && w == 700 && h == 500, [NSString stringWithFormat:@"the preview window was at %g, %g with %g x %g", x, y, w, h]);
    blood_ui_close(other);
    preview = nil;
    other = blood_ui_open((uint64_t)w, (uint64_t)h, (const uint8_t *)"Nuzky Preview", 13, UI_WINDOW_START_HIDDEN);
    [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.05]];
    check(nz_shell_adopt((const uint8_t *)"Nuzky Preview", 13, true), @"the preview window is not found again");
    nz_shell_put_preview(x, y);
    double x2 = 0, y2 = 0, w2 = 0, h2 = 0;
    check(nz_shell_preview_place(&x2, &y2, &w2, &h2) && x2 == x && y2 == y && w2 == w && h2 == h, [NSString stringWithFormat:@"the preview window comes back at %g, %g with %g x %g", x2, y2, w2, h2]);

    check(main.alphaValue == 0 && !NSIntersectsRect(main.frame, NSScreen.mainScreen.frame) && !preview.visible && shown == 0, @"a window showed");
    puts("ok");
  }
  return 0;
}
