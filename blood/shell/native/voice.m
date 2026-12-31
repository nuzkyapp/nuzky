#import <AppKit/AppKit.h>
#import <objc/runtime.h>

#include "shell.h"

/* Blood's ui tells the system of its controls through objects of the class UiA11yElement, which know buttons, switches, fields
   and texts. What else they are stands in these tables by the id of the object, one for each window (`nz.ui.kit.Voice`). */
@interface NSObject (UiA11yElement)
@property(readonly) uint64_t nodeId;
@property(readonly, copy) NSString *labelText, *valueText;
@end

static NSDictionary<NSNumber *, NSNumber *> *tables[2];
static bool asked;

enum { TEXT = 1, HEADING, BUTTON, CHECKBOX, SWITCH, RADIO, SLIDER, FIELD, TAB, MENU, MENU_ITEM, DIALOG, OPTION, SEPARATOR, PROGRESS, IMAGE };

static uint32_t code_of(id element) {
  NSView *view = [element valueForKeyPath:@"store.hostView"];
  bool preview = view.window && view.window == nz_shell_window_named(@"preview");
  return tables[preview][@([element nodeId])].unsignedIntValue;
}

static NSAccessibilityRole role_of(uint32_t role) {
  switch (role) {
    case TEXT: return NSAccessibilityStaticTextRole;
    case HEADING: return @"AXHeading";
    case CHECKBOX: case SWITCH: return NSAccessibilityCheckBoxRole;
    case RADIO: case TAB: return NSAccessibilityRadioButtonRole;
    case SLIDER: return NSAccessibilitySliderRole;
    case FIELD: return NSAccessibilityTextAreaRole;
    case MENU: return NSAccessibilityMenuRole;
    case MENU_ITEM: return NSAccessibilityMenuItemRole;
    case SEPARATOR: return NSAccessibilitySplitterRole;
    case PROGRESS: return NSAccessibilityProgressIndicatorRole;
    case IMAGE: return NSAccessibilityImageRole;
    default: return nil;
  }
}

static IMP own_role, own_subrole, own_description, own_label, own_value, own_selected;

static NSAccessibilityRole role(id element, SEL cmd) {
  if (!asked) nz_shell_say(0, 0, 0, 0, nil);
  asked = true;
  return role_of(code_of(element) / 4) ?: ((id(*)(id, SEL))own_role)(element, cmd);
}

static NSAccessibilitySubrole subrole(id element, SEL cmd) {
  switch (code_of(element) / 4) {
    case SWITCH: return NSAccessibilitySwitchSubrole;
    case TAB: return NSAccessibilityTabButtonSubrole;
    case DIALOG: return NSAccessibilityDialogSubrole;
    default: return ((id(*)(id, SEL))own_subrole)(element, cmd);
  }
}

static NSString *description(id element, SEL cmd) {
  uint32_t code = code_of(element);
  if (code / 4 == DIALOG) return @"dialog";
  if (!role_of(code / 4)) return ((id(*)(id, SEL))own_description)(element, cmd);
  return NSAccessibilityRoleDescription(role(element, cmd), subrole(element, cmd));
}

static NSString *label(id element, SEL cmd) {
  uint32_t role = code_of(element) / 4;
  if (role == 0 || role == BUTTON || role == TEXT) return ((id(*)(id, SEL))own_label)(element, cmd);
  return [element labelText];
}

static id value(id element, SEL cmd) {
  uint32_t code = code_of(element);
  bool on = code % 4 == 2;
  switch (code / 4) {
    case CHECKBOX: case SWITCH: case RADIO: case TAB:
      if ([[element valueText] isEqualToString:@"mixed"]) return @2;
      return [element valueText].length ? [element valueText] : @(on);
    case TEXT: return [element labelText];
    case HEADING: case DIALOG: case MENU: case IMAGE: return nil;
    default: return ((id(*)(id, SEL))own_value)(element, cmd);
  }
}

static BOOL selected(id element, SEL cmd) {
  uint32_t code = code_of(element);
  if (code / 4 == OPTION || code / 4 == MENU_ITEM || code / 4 == TAB) return code % 4 == 2;
  return ((BOOL(*)(id, SEL))own_selected)(element, cmd);
}

/* A slider moves by the arrow keys, so the arrow is pressed on it. */
static BOOL step(id element, NSString *arrow, unsigned short key) {
  NSView *view = [element valueForKeyPath:@"store.hostView"];
  if (!view.window || code_of(element) / 4 != SLIDER) return NO;
  [element setAccessibilityFocused:YES];
  for (NSEventType type = NSEventTypeKeyDown; type <= NSEventTypeKeyUp; type++)
    [NSApp postEvent:[NSEvent keyEventWithType:type location:NSZeroPoint modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
                                  windowNumber:view.window.windowNumber context:nil characters:arrow charactersIgnoringModifiers:arrow isARepeat:NO keyCode:key]
             atStart:NO];
  return YES;
}

static BOOL more(id element, SEL cmd) { (void)cmd; return step(element, @"\uF703", 124); }
static BOOL less(id element, SEL cmd) { (void)cmd; return step(element, @"\uF702", 123); }

/* Whether anything reads the windows aloud or asks what stands in them, so that it is worth telling. */
bool nz_shell_is_read(void) {
  @autoreleasepool {
    if (!own_role) {
      Class class = NSClassFromString(@"UiA11yElement");
      if (!class) return false;
      own_role = class_replaceMethod(class, @selector(accessibilityRole), (IMP)role, "@@:");
      own_subrole = class_replaceMethod(class, @selector(accessibilitySubrole), (IMP)subrole, "@@:");
      own_description = class_replaceMethod(class, @selector(accessibilityRoleDescription), (IMP)description, "@@:");
      own_label = class_replaceMethod(class, @selector(accessibilityLabel), (IMP)label, "@@:");
      own_value = class_replaceMethod(class, @selector(accessibilityValue), (IMP)value, "@@:");
      own_selected = class_replaceMethod(class, @selector(isAccessibilitySelected), (IMP)selected, "c@:");
      class_replaceMethod(class, @selector(accessibilityPerformIncrement), (IMP)more, "c@:");
      class_replaceMethod(class, @selector(accessibilityPerformDecrement), (IMP)less, "c@:");
    }
    return asked || NSWorkspace.sharedWorkspace.voiceOverEnabled;
  }
}

/* What stands in a window: the ids and, at the same places, their codes. */
void nz_shell_stands(bool preview, const uint64_t *ids, size_t count, const uint32_t *codes, size_t length) {
  @autoreleasepool {
    NSMutableDictionary<NSNumber *, NSNumber *> *all = [NSMutableDictionary dictionaryWithCapacity:count];
    for (size_t i = 0; i < count && i < length; i++) all[@(ids[i])] = @(codes[i]);
    bool first = !tables[preview].count && all.count;
    tables[preview] = all;
    NSWindow *window = nz_shell_window_named(preview ? @"preview" : @"main");
    if (first && window) NSAccessibilityPostNotification(window, NSAccessibilityLayoutChangedNotification);
  }
}

/* Reads a text aloud; an urgent one at once. */
void nz_shell_announce(const uint8_t *text, size_t length, bool urgent) {
  @autoreleasepool {
    NSString *words = [[NSString alloc] initWithBytes:text length:length encoding:NSUTF8StringEncoding];
    NSWindow *window = nz_shell_window_named(@"main");
    if (!words || !window) return;
    NSAccessibilityPostNotificationWithUserInfo(window, NSAccessibilityAnnouncementRequestedNotification,
                                                @{NSAccessibilityAnnouncementKey : words, NSAccessibilityPriorityKey : @(urgent ? NSAccessibilityPriorityHigh : NSAccessibilityPriorityMedium)});
  }
}
