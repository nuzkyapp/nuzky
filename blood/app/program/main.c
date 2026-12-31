/* The app is a library with this program around it: a trap ends a program, but in a library only the call or the thread it
   happens on (docs/BLOOD-PORT.md, "The app"). */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

extern int32_t nuzky_main(void);
extern void nuzky_trapped(const char *said);
extern int32_t blood_last_trap_code(void);
extern const char *blood_last_trap_msg(void);

#ifdef NUZKY_APART
/* A copy to try beside the installed Nuzky: folders of its own, and no updates, which would put the released app in its place. */
static int apart(void) {
  const char *home = getenv("HOME");
  char data[1024], cache[1024];
  if (!home || home[0] != '/') return 0;
  if (snprintf(data, sizeof data, "%s/Library/Application Support/" NUZKY_APART, home) >= (int)sizeof data) return 0;
  if (snprintf(cache, sizeof cache, "%s/Library/Caches/" NUZKY_APART, home) >= (int)sizeof cache) return 0;
  return !setenv("NUZKY_DATA_DIR", data, 0) && !setenv("NUZKY_CACHE_DIR", cache, 0) && !setenv("NUZKY_NO_UPDATE_CHECK", "1", 1);
}
#endif

int main(void) {
#ifdef NUZKY_APART
  if (!apart()) {
    fputs("This copy of Nuzky finds no folder of its own.\n", stderr);
    return 1;
  }
#endif
  int32_t status = nuzky_main();
  if (!blood_last_trap_code()) return status;
  /* The next call into the library clears what the trap said. */
  static char said[1024];
  strncpy(said, blood_last_trap_msg(), sizeof said - 1);
  nuzky_trapped(said);
  return 101;
}
