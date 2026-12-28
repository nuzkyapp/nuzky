#include <pthread.h>
#include <stdint.h>
#include <sys/time.h>

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static uint64_t kept;

void nz_app_keep(uint64_t handle) {
  pthread_mutex_lock(&lock);
  kept = handle;
  pthread_mutex_unlock(&lock);
}

/* Nobody else has the handle until nz_app_kept_done. */
uint64_t nz_app_kept(void) {
  pthread_mutex_lock(&lock);
  return kept;
}

void nz_app_kept_done(void) { pthread_mutex_unlock(&lock); }

/* Sets the time a file was changed to now. */
void nz_app_touch(int32_t file) { futimes(file, NULL); }

int32_t nz_app_arm64(void) {
#if defined(__aarch64__) || defined(_M_ARM64)
  return 1;
#else
  return 0;
#endif
}
