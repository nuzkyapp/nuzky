/* A trap in a program ends the process. In a library, which the app is, it ends the outermost call into Blood or the thread,
   and Blood keeps what it said until the next call or the thread's end. */
#include <dlfcn.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>

#include "nz_bytes.h"

enum { SAID_MAX = 1024, STACK_BYTES = 64 * 1024 };

typedef struct said {
  struct said *next;
  uint64_t thread;
  char text[SAID_MAX];
} said;

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static said *all;
static uint64_t last_thread;

static int32_t trap_code(void) {
  int32_t (*code)(void) = (int32_t (*)(void))dlsym(RTLD_DEFAULT, "blood_last_trap_code");
  return code ? code() : 0;
}

static const char *trap_text(void) {
  const char *(*text)(void) = (const char *(*)(void))dlsym(RTLD_DEFAULT, "blood_last_trap_msg");
  return text ? text() : NULL;
}

static size_t copied(const char *text, uint8_t *out, size_t cap) {
  size_t n = strnlen(text, SAID_MAX);
  if (n > cap) n = cap;
  memcpy(out, text, n);
  return n;
}

/* The runtime (0.0.25 and 0.0.26) clears a caught trap of a thread by its first byte before this runs. */
static void thread_ends(void *thread) {
  static const char rest[] = "rap: ";
  const char *text = trap_text();
  if (!text || strncmp(text + 1, rest, sizeof rest - 1)) return;
  said *s = calloc(1, sizeof *s);
  if (!s) return;
  s->thread = (uint64_t)(uintptr_t)thread;
  s->text[0] = 't';
  strlcpy(s->text + 1, text + 1, sizeof s->text - 1);
  pthread_mutex_lock(&lock);
  s->next = all;
  all = s;
  pthread_mutex_unlock(&lock);
}

static void stack_ends(void *stack) {
  stack_t off = {.ss_flags = SS_DISABLE};
  sigaltstack(&off, NULL);
  munmap(stack, STACK_BYTES);
}

#ifdef __APPLE__
extern void _tlv_atexit(void (*run)(void *), void *with);
static void at_thread_end(void (*run)(void *), void *with) { _tlv_atexit(run, with); }
#else
extern int __cxa_thread_atexit_impl(void (*run)(void *), void *with, void *of);
extern void *__dso_handle;
static void at_thread_end(void (*run)(void *), void *with) { __cxa_thread_atexit_impl(run, with, &__dso_handle); }
#endif

/* Lets the crash handler run after a stack overflow of the calling thread. */
void nz_traps_signal_stack(void) {
  stack_t now;
  if (sigaltstack(NULL, &now) || !(now.ss_flags & SS_DISABLE)) return;
  void *stack = mmap(NULL, STACK_BYTES, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
  if (stack == MAP_FAILED) return;
  stack_t on = {.ss_sp = stack, .ss_size = STACK_BYTES};
  if (sigaltstack(&on, NULL)) munmap(stack, STACK_BYTES);
  else at_thread_end(stack_ends, stack);
}

uint64_t nz_traps_number(void) {
  pthread_mutex_lock(&lock);
  uint64_t thread = ++last_thread;
  pthread_mutex_unlock(&lock);
  return thread;
}

/* Keeps what a trap that ends the calling thread says, under the thread's number. */
void nz_traps_watch(uint64_t thread) {
  nz_traps_signal_stack();
  at_thread_end(thread_ends, (void *)(uintptr_t)thread);
}

/* The length of what the trap of that thread said, 0 when none is known. */
uint64_t nz_traps_said(uint64_t thread, uint8_t *out, size_t cap) {
  uint64_t n = 0;
  pthread_mutex_lock(&lock);
  for (said **at = &all; *at; at = &(*at)->next) {
    said *s = *at;
    if (s->thread != thread) continue;
    n = copied(s->text, out, cap);
    *at = s->next;
    free(s);
    break;
  }
  pthread_mutex_unlock(&lock);
  return n;
}

extern void nz_traps_join(uint64_t thread);

/* Joins the thread behind a handle, which traps again when it ended in a trap. Answers the trap's code. */
int32_t nz_traps_joined(uint64_t handle) {
  nz_traps_join(handle);
  return trap_code();
}

/* What the call into Blood that just returned to C trapped with: the length of the text, 0 for no trap. */
uint64_t nz_traps_call_said(uint8_t *out, size_t cap) { return trap_code() ? copied(trap_text(), out, cap) : 0; }

static char *provoked;

/* Keeps where a test asks for bugs, until the program ends. */
void nz_traps_provoke(const char *file) { provoked = strdup(file); }

nz_bytes *nz_traps_provoked(void) { return provoked ? nz_bytes_of(provoked, strlen(provoked)) : NULL; }
