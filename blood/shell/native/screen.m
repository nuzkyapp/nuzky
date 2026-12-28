#import <AppKit/AppKit.h>
#include <pthread.h>

/* The windows of the last look, for the thread that asked. */
static _Thread_local CFArrayRef listed;

static NSDictionary *window_at(uint64_t i) {
  return listed && i < (uint64_t)CFArrayGetCount(listed) ? (__bridge NSDictionary *)CFArrayGetValueAtIndex(listed, (CFIndex)i) : nil;
}

static bool place_of(NSDictionary *window, CGRect *place) {
  NSDictionary *bounds = window[(__bridge NSString *)kCGWindowBounds];
  return bounds && CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)bounds, place);
}

/* How many windows are on the screen, frontmost first, without the desktop. */
uint64_t nz_shell_windows(void) {
  if (listed) CFRelease(listed);
  listed = CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID);
  return listed ? (uint64_t)CFArrayGetCount(listed) : 0;
}

bool nz_shell_window(uint64_t i, int64_t *layer, int64_t *pid, int64_t *number, double *w, double *h) {
  @autoreleasepool {
    NSDictionary *window = window_at(i);
    NSNumber *of_layer = window[(__bridge NSString *)kCGWindowLayer], *of_pid = window[(__bridge NSString *)kCGWindowOwnerPID];
    NSNumber *of_window = window[(__bridge NSString *)kCGWindowNumber];
    CGRect place;
    if (!of_layer || !of_pid || !of_window || !place_of(window, &place)) return false;
    *layer = of_layer.longLongValue;
    *pid = of_pid.longLongValue;
    *number = of_window.longLongValue;
    *w = place.size.width;
    *h = place.size.height;
    return true;
  }
}

/* The name of the window's app or its title, and how many bytes it takes. */
uint64_t nz_shell_window_text(uint64_t i, bool title, uint8_t *out, size_t length) {
  @autoreleasepool {
    NSString *text = window_at(i)[(__bridge NSString *)(title ? kCGWindowName : kCGWindowOwnerName)];
    if (!text) return 0;
    NSUInteger used = 0;
    [text getBytes:out maxLength:length usedLength:&used encoding:NSUTF8StringEncoding options:0 range:NSMakeRange(0, text.length) remainingRange:NULL];
    return used;
  }
}

bool nz_shell_window_place(uint32_t number, double *x, double *y, double *w, double *h) {
  @autoreleasepool {
    CFArrayRef list = CGWindowListCopyWindowInfo(kCGWindowListOptionIncludingWindow, number);
    if (!list) return false;
    CGRect place;
    bool there = CFArrayGetCount(list) > 0 && place_of((__bridge NSDictionary *)CFArrayGetValueAtIndex(list, 0), &place);
    CFRelease(list);
    if (there) *x = place.origin.x, *y = place.origin.y, *w = place.size.width, *h = place.size.height;
    return there;
  }
}

void nz_shell_main_display(double *x, double *y, double *w, double *h) {
  CGRect place = CGDisplayBounds(CGMainDisplayID());
  *x = place.origin.x, *y = place.origin.y, *w = place.size.width, *h = place.size.height;
}

bool nz_shell_may_record(void) { return CGPreflightScreenCaptureAccess(); }
bool nz_shell_ask_to_record(void) { return CGRequestScreenCaptureAccess(); }

/* From the bottom left of the main display, in points. */
void nz_shell_pointer(double *x, double *y) {
  NSPoint at = NSEvent.mouseLocation;
  *x = at.x, *y = at.y;
}

typedef struct { double at, x, y; } Click;
enum { MOST_CLICKS = 4096 };
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static Click clicks[MOST_CLICKS];
static size_t first_click, last_click;
static id monitor, activity;

static void clicked(NSEvent *event) {
  pthread_mutex_lock(&lock);
  if (last_click - first_click < MOST_CLICKS) clicks[last_click++ % MOST_CLICKS] = (Click){event.timestamp, event.locationInWindow.x, event.locationInWindow.y};
  pthread_mutex_unlock(&lock);
}

/* Clicks in other apps are noted while `on`, by the main thread, where AppKit gives them. Nuzky is in the background then, and App
   Nap would let it look at the pointer seldom. `*uptime` is the clock of the clicks. */
void nz_shell_follow_pointer(bool on, double *uptime) {
  NSProcessInfo *process = NSProcessInfo.processInfo;
  *uptime = process.systemUptime;
  pthread_mutex_lock(&lock);
  if (on) first_click = last_click = 0;
  pthread_mutex_unlock(&lock);
  if (on && !activity) activity = [process beginActivityWithOptions:NSActivityUserInitiated | NSActivityLatencyCritical
                                                             reason:@"Following the pointer while recording the screen"];
  if (!on && activity) {
    [process endActivity:activity];
    activity = nil;
  }
  dispatch_async(dispatch_get_main_queue(), ^{
    if (monitor) [NSEvent removeMonitor:monitor];
    monitor = nil;
    NSEventMask downs = NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown | NSEventMaskOtherMouseDown;
    if (on) monitor = [NSEvent addGlobalMonitorForEventsMatchingMask:downs handler:^(NSEvent *event) { clicked(event); }];
  });
}

bool nz_shell_has_clicks(void) {
  pthread_mutex_lock(&lock);
  bool any = first_click != last_click;
  pthread_mutex_unlock(&lock);
  return any;
}

/* The oldest click: when, in seconds since the computer started, and where, as `nz_shell_pointer` says it. */
bool nz_shell_next_click(double *at, double *x, double *y) {
  pthread_mutex_lock(&lock);
  bool any = first_click != last_click;
  if (any) {
    Click click = clicks[first_click++ % MOST_CLICKS];
    *at = click.at, *x = click.x, *y = click.y;
  }
  pthread_mutex_unlock(&lock);
  return any;
}
