/// Notes a crash in an open file from the handler of the crash, where only a few calls are allowed. The card's file is
/// opened, read and removed in card.blood.
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define NONE (-1)

/// The descriptor or handle of the open file.
static _Atomic intptr_t open_file = NONE;
static const char CRASHED[] = "crashed\n";

/// The process ends in order from here on: the driver's own cleanup, which can crash under a recognition that still runs,
/// says nothing about the card.
static void quitting(void) { atomic_store(&open_file, NONE); }

#ifdef _WIN32
#include <io.h>
#include <signal.h>
#include <windows.h>

BOOLEAN NTAPI RtlDllShutdownInProgress(void);

static LPTOP_LEVEL_EXCEPTION_FILTER filter_before;
static void (*abort_before)(int);
static INIT_ONCE once = INIT_ONCE_STATIC_INIT;

static void note(void) {
  if (RtlDllShutdownInProgress()) return;
  intptr_t file = atomic_exchange(&open_file, NONE);
  DWORD written;
  if (file != NONE) WriteFile((HANDLE)file, CRASHED, sizeof CRASHED - 1, &written, NULL);
}

static LONG WINAPI on_exception(EXCEPTION_POINTERS *pointers) {
  note();
  return filter_before ? filter_before(pointers) : EXCEPTION_CONTINUE_SEARCH;
}

static void on_abort(int code) {
  note();
  if (abort_before != SIG_DFL && abort_before != SIG_IGN && abort_before != SIG_ERR) abort_before(code);
}

static BOOL CALLBACK watch(PINIT_ONCE o, void *a, void **b) {
  (void)o, (void)a, (void)b;
  atexit(quitting);
  filter_before = SetUnhandledExceptionFilter(on_exception);
  abort_before = signal(SIGABRT, on_abort);
  return TRUE;
}

static void watch_once(void) { InitOnceExecuteOnce(&once, watch, NULL, NULL); }
static intptr_t handle_of(int32_t file) { return _get_osfhandle(file); }
#else
#include <pthread.h>
#include <signal.h>
#include <unistd.h>

static const int SIGNALS[] = {SIGABRT, SIGSEGV, SIGBUS, SIGILL, SIGFPE};
#define COUNT (sizeof SIGNALS / sizeof *SIGNALS)

/// The handlers before, such as the crash report's, which run after this one.
static struct sigaction before[COUNT];
static pthread_once_t once = PTHREAD_ONCE_INIT;

static void on_signal(int number, siginfo_t *info, void *context) {
  // Another process's `kill` is no crash; abort() sends its signal from this one.
  bool killed = info && info->si_code <= 0 && info->si_pid != getpid();
  if (!killed) {
    intptr_t file = atomic_exchange(&open_file, NONE);
    if (file != NONE) (void)!write((int)file, CRASHED, sizeof CRASHED - 1);
  }
  size_t i = 0;
  while (i + 1 < COUNT && SIGNALS[i] != number) i++;
  if ((before[i].sa_flags & SA_SIGINFO) && before[i].sa_sigaction) {
    before[i].sa_sigaction(number, info, context);
  } else if (before[i].sa_handler != SIG_DFL && before[i].sa_handler != SIG_IGN) {
    before[i].sa_handler(number);
  } else {
    // Raised now with the default action, it ends the process once this handler returns.
    signal(number, SIG_DFL);
    raise(number);
  }
}

static void watch(void) {
  atexit(quitting);
  for (size_t i = 0; i < COUNT; i++) sigaction(SIGNALS[i], NULL, &before[i]);
  for (size_t i = 0; i < COUNT; i++) {
    struct sigaction action;
    memset(&action, 0, sizeof action);
    action.sa_sigaction = on_signal;
    action.sa_flags = SA_SIGINFO | SA_ONSTACK;
    sigemptyset(&action.sa_mask);
    sigaction(SIGNALS[i], &action, NULL);
  }
}

static void watch_once(void) { pthread_once(&once, watch); }
static intptr_t handle_of(int32_t file) { return file; }
#endif

/// Notes a crash from now on in the open file; false when another one is noted in already.
bool nz_card_watch(int32_t file) {
  watch_once();
  intptr_t none = NONE;
  return atomic_compare_exchange_strong(&open_file, &none, handle_of(file));
}

void nz_card_leave(void) { atomic_store(&open_file, NONE); }

/// Ends the process as whisper.cpp does when a C++ exception leaves it.
void nz_card_crash(void) { abort(); }
