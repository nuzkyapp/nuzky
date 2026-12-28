#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __OBJC__
#import <Foundation/Foundation.h>

/* Keeps what the system said until the loop takes it, and wakes the loop. `kind` is one of those below, 0 for the wake alone. */
void nz_shell_say(int32_t kind, double x, double y, int64_t id, NSArray<NSString *> *texts);

/* The window with this name, "main" or "preview"; none before it was adopted. */
@class NSWindow;
NSWindow *nz_shell_window_named(NSString *name);
#endif

enum {
  NZ_FILES_OVER = 1,
  NZ_FILES_DROPPED = 2,
  NZ_FILES_LEFT = 3,
  NZ_FILES_OPENED = 4,
  NZ_PICKED = 5,
  NZ_DIALOG_HIDDEN = 6,
  NZ_PINCHED = 7,
};
