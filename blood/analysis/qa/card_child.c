// A process that recognises speech on the graphics card and ends as its first argument says; the second is the card's file.
// The handlers there before end a crash with code 77, so it leaves no report with the system.
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

bool nz_card_watch(int32_t file);
void nz_card_leave(void);
void nz_card_crash(void);

static const char *how, *path;
static int file;

static void end(int number) {
  (void)number;
  _exit(77);
}

static void *recognise(void *unused) {
  (void)unused;
  if (!strcmp(how, "abort")) nz_card_crash();
  if (!strcmp(how, "driver")) {
    volatile int *volatile nowhere = NULL;
    *nowhere = 1;
  }
  if (!strcmp(how, "quit")) exit(0);
  if (!strcmp(how, "kill")) {
    puts("ready");
    fflush(stdout);
    sleep(60);
  }
  nz_card_leave();
  close(file);
  unlink(path);
  return NULL;
}

int main(int count, char **arguments) {
  if (count != 3) return 2;
  how = arguments[1];
  path = arguments[2];
  signal(SIGABRT, end);
  signal(SIGSEGV, end);
  signal(SIGBUS, end);
  // A driver that crashes while the process cleans up.
  atexit(nz_card_crash);
  file = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
  if (file < 0 || !nz_card_watch(file)) return 3;
  pthread_t thread;
  if (pthread_create(&thread, NULL, recognise, NULL)) return 4;
  pthread_join(thread, NULL);
  _exit(0);
}
