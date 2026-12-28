#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <unistd.h>

int32_t nz_app_wake_open(int32_t ends[2]) {
  int pair[2];
  if (pipe(pair)) return -1;
  for (int i = 0; i < 2; i++) {
    fcntl(pair[i], F_SETFD, FD_CLOEXEC);
    fcntl(pair[i], F_SETFL, O_NONBLOCK);
    ends[i] = pair[i];
  }
  return 0;
}

void nz_app_wake(int32_t end) {
  while (write(end, "", 1) < 0 && errno == EINTR) {}
}

void nz_app_wake_clear(int32_t end) {
  char bytes[64];
  while (read(end, bytes, sizeof bytes) > 0 || errno == EINTR) errno = 0;
}

void nz_app_wake_close(int32_t end) { close(end); }
