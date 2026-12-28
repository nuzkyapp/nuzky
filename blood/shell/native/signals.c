#include <errno.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static char *marker;
static int read_end = -1;
static atomic_int write_end = -1;
static atomic_uint seen;

/* Only calls a handler may make: the signal then ends the app as it would without one. */
void nz_shell_end_by(int32_t number) {
  if (marker) unlink(marker);
  signal(number, SIG_DFL);
  raise(number);
}

static void heard(int number) {
  unsigned bit = 1u << number;
  bool again = (atomic_fetch_or(&seen, bit) & bit) && number != SIGHUP;
  unsigned char byte = (unsigned char)number;
  if (again || write(atomic_load(&write_end), &byte, 1) != 1) nz_shell_end_by(number);
}

/* From now on SIGTERM, SIGINT and SIGHUP wait for `nz_shell_next_signal`. The same one again ends the app at once, but for SIGHUP,
   which a shell may repeat when its terminal closes. `path` is the file that marks the app as running, which goes with it. */
bool nz_shell_watch_signals(const uint8_t *path, size_t len) {
  int ends[2];
  if (marker || pipe(ends)) return false;
  marker = strndup((const char *)path, len);
  read_end = ends[0];
  atomic_store(&write_end, ends[1]);
  signal(SIGTERM, heard);
  signal(SIGINT, heard);
  signal(SIGHUP, heard);
  return true;
}

/* Waits for a signal, 0 once `nz_shell_stop_signals` said that nobody waits any more. */
int32_t nz_shell_next_signal(void) {
  unsigned char number = 0;
  while (read(read_end, &number, 1) < 0 && errno == EINTR) {}
  return number;
}

void nz_shell_stop_signals(void) {
  int end = atomic_load(&write_end);
  if (end >= 0) (void)!write(end, "", 1);
}
