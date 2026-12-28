#include <CoreFoundation/CoreFoundation.h>
#include <IOKit/pwr_mgt/IOPMLib.h>

#include "shell.h"

int32_t nz_shell_awake_hold(const uint8_t *reason, size_t len, uint32_t *id) {
  CFStringRef why = CFStringCreateWithBytes(NULL, reason, (CFIndex)len, kCFStringEncodingUTF8, false);
  if (!why) return -1;
  IOReturn status = IOPMAssertionCreateWithName(kIOPMAssertionTypePreventUserIdleSystemSleep, kIOPMAssertionLevelOn, why, id);
  CFRelease(why);
  return status;
}

void nz_shell_awake_release(uint32_t id) { IOPMAssertionRelease(id); }
