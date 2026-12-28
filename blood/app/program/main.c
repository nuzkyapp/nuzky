/* The app is a library with this program around it: a trap ends a program, but in a library only the call or the thread it
   happens on (docs/BLOOD-PORT.md, "The app"). */
#include <stdint.h>
#include <string.h>

extern int32_t nuzky_main(void);
extern void nuzky_trapped(const char *said);
extern int32_t blood_last_trap_code(void);
extern const char *blood_last_trap_msg(void);

int main(void) {
  int32_t status = nuzky_main();
  if (!blood_last_trap_code()) return status;
  /* The next call into the library clears what the trap said. */
  static char said[1024];
  strncpy(said, blood_last_trap_msg(), sizeof said - 1);
  nuzky_trapped(said);
  return 101;
}
