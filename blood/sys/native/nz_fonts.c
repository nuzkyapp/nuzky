#include <CoreText/CoreText.h>

/* Makes the fonts of a file known to this process alone. A file already known counts as success. */
int32_t nz_fonts_register(const uint8_t *path, size_t len) {
  CFURLRef url = CFURLCreateFromFileSystemRepresentation(NULL, path, (CFIndex)len, false);
  if (!url) return -1;
  CFErrorRef error = NULL;
  bool done = CTFontManagerRegisterFontsForURL(url, kCTFontManagerScopeProcess, &error);
  if (!done && error) done = CFErrorGetCode(error) == kCTFontManagerErrorAlreadyRegistered;
  if (error) CFRelease(error);
  CFRelease(url);
  return done ? 0 : -1;
}
