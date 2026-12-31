#include <stdint.h>
#include <time.h>

/* The processor time this thread has used, which grows neither while it waits nor while others have the processor. */
uint64_t nz_shell_thread_ns(void) {
  struct timespec used;
  if (clock_gettime(CLOCK_THREAD_CPUTIME_ID, &used)) return 0;
  return (uint64_t)used.tv_sec * 1000000000u + (uint64_t)used.tv_nsec;
}
