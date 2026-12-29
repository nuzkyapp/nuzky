/* Writes how the app crashes into the file that marks it as running: the signal, the library it happened in, the thread and
   how long the app had run. The handler runs while the app falls apart, so it neither allocates nor locks, needs little stack
   and lets the crash go on. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <pthread.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#ifdef __APPLE__
#include <sys/ucontext.h>
#else
#include <sys/syscall.h>
#include <ucontext.h>
#endif

enum { LINE_BYTES = 512 };

/* Each buffer has one writer, which its flag lets in once. */
typedef struct {
  char bytes[LINE_BYTES];
  size_t len;
} line;

static line crash_line, note_line;
static atomic_flag crashed = ATOMIC_FLAG_INIT, noted = ATOMIC_FLAG_INIT;
static atomic_int marker = -1;
static struct timespec started;
/* A crash in the app's own files names Nuzky, never the file, which a person may rename. */
static void *own_library, *own_program;

static const struct {
  int number;
  const char *name;
} signals[] = {
    {SIGSEGV, "SIGSEGV"}, {SIGBUS, "SIGBUS"}, {SIGILL, "SIGILL"}, {SIGFPE, "SIGFPE"}, {SIGABRT, "SIGABRT"}, {SIGTRAP, "SIGTRAP"},
};
enum { SIGNALS = sizeof signals / sizeof *signals };
static struct sigaction previous[SIGNALS];

static bool continues(char byte) { return ((unsigned char)byte & 0xC0) == 0x80; }

static void push(line *l, const char *text, size_t len) {
  size_t n = LINE_BYTES - 1 - l->len;
  if (len <= n) n = len;
  else while (n && continues(text[n])) n--;
  memcpy(l->bytes + l->len, text, n);
  l->len += n;
}

static void push_text(line *l, const char *text) { push(l, text, strlen(text)); }

/* Text from elsewhere, kept on its line. */
static void push_value(line *l, const char *text) {
  while (*text) {
    unsigned char c = (unsigned char)*text;
    size_t len = 1;
    while (continues(text[len])) len++;
    bool control = c < 0x20 || c == 0x7F || (c == 0xC2 && (unsigned char)text[1] < 0xA0);
    push(l, control ? " " : text, control ? 1 : len);
    text += len;
  }
}

static void push_number(line *l, uint64_t n, unsigned base) {
  char digits[20];
  size_t at = sizeof digits;
  do digits[--at] = "0123456789abcdef"[n % base];
  while (n /= base);
  push(l, digits + at, sizeof digits - at);
}

static void flush(line *l) {
  push_text(l, "\n");
  int file = atomic_load(&marker);
  if (file >= 0) (void)!write(file, l->bytes, l->len);
  l->len = 0;
}

static void *base_of(const void *address, Dl_info *info) { return dladdr(address, info) ? info->dli_fbase : NULL; }

static uintptr_t instruction(void *context) {
  if (!context) return 0;
  ucontext_t *c = context;
#if defined(__APPLE__) && defined(__aarch64__)
  return (uintptr_t)__darwin_arm_thread_state64_get_pc(c->uc_mcontext->__ss);
#elif defined(__APPLE__) && defined(__x86_64__)
  return (uintptr_t)c->uc_mcontext->__ss.__rip;
#elif defined(__linux__) && defined(__aarch64__)
  return (uintptr_t)c->uc_mcontext.pc;
#elif defined(__linux__) && defined(__x86_64__)
  return (uintptr_t)c->uc_mcontext.gregs[REG_RIP];
#else
  (void)c;
  return 0;
#endif
}

/* The file name of the library the address is in and how far into it. */
static void push_library(line *l, uintptr_t address) {
  Dl_info info;
  void *base = address ? base_of((const void *)address, &info) : NULL;
  if (!base || !info.dli_fname) return;
  push_text(l, "in: ");
  if (base == own_library || base == own_program) {
    push_text(l, "Nuzky");
  } else {
    const char *slash = strrchr(info.dli_fname, '/');
    push_value(l, slash ? slash + 1 : info.dli_fname);
  }
  push_text(l, " +0x");
  push_number(l, address - (uintptr_t)base, 16);
  flush(l);
}

static bool on_main_thread(void) {
#ifdef __APPLE__
  return pthread_main_np() == 1;
#else
  return syscall(SYS_gettid) == getpid();
#endif
}

static void push_thread(line *l) {
  char name[64] = {0};
  bool named = !pthread_getname_np(pthread_self(), name, sizeof name) && *name;
  push_text(l, "thread: ");
  if (on_main_thread()) push_text(l, "main");
  else if (named) push_value(l, name);
  else push_text(l, "unnamed");
  flush(l);
}

static void push_crash(line *l, const char *kind) {
  struct timespec now;
  clock_gettime(CLOCK_MONOTONIC, &now);
  push_text(l, "crash: ");
  push_value(l, kind);
  push_text(l, "\nafter: ");
  push_number(l, (uint64_t)(now.tv_sec - started.tv_sec - (now.tv_nsec < started.tv_nsec)), 10);
  flush(l);
}

/* Another process's kill -SEGV is no crash here. An abort counts however it came, as abort() raises it as if sent. macOS
   gives kill() 0 rather than SI_USER and SI_QUEUE, which its headers name. */
static bool sent_by_a_process(int code) {
#ifdef __APPLE__
  return code <= 0 || code == 0x10001 || code == 0x10002;
#else
  return code <= 0;
#endif
}

static void on_signal(int number, siginfo_t *info, void *context) {
  int which = 0;
  for (int i = 0; i < SIGNALS; i++)
    if (signals[i].number == number) which = i;
  bool sent = number != SIGABRT && info && sent_by_a_process(info->si_code);
  if (!sent && !atomic_flag_test_and_set(&crashed)) {
    push_crash(&crash_line, signals[which].name);
    /* Finding the library can wait on a lock of the system's loader, which the crashed thread may hold: then the app ends
       after two seconds rather than hangs. */
    signal(SIGALRM, SIG_DFL);
    alarm(2);
    /* An abort's instruction is in the C library; who called it is not known here. */
    if (number != SIGABRT) push_library(&crash_line, instruction(context));
    push_thread(&crash_line);
    alarm(0);
  }
  struct sigaction *before = &previous[which];
  if (before->sa_handler == SIG_DFL || before->sa_handler == SIG_IGN) {
    signal(number, SIG_DFL);
    raise(number);
  } else if (before->sa_flags & SA_SIGINFO) {
    before->sa_sigaction(number, info, context);
  } else {
    before->sa_handler(number);
  }
}

extern void nz_traps_signal_stack(void);

/* Writes how this process crashes into the file, which stays open until it quits. Only the first call installs. */
void nz_app_crash_install(int32_t file) {
  int none = -1;
  if (!atomic_compare_exchange_strong(&marker, &none, file)) return;
  clock_gettime(CLOCK_MONOTONIC, &started);
  Dl_info info;
  own_library = base_of((const void *)nz_app_crash_install, &info);
  void *program = dlsym(RTLD_DEFAULT, "main");
  own_program = program ? base_of(program, &info) : NULL;
  for (int i = 0; i < SIGNALS; i++) sigaction(signals[i].number, NULL, &previous[i]);
  nz_traps_signal_stack();
  for (int i = 0; i < SIGNALS; i++) {
    struct sigaction action = {.sa_flags = SA_SIGINFO | SA_ONSTACK};
    action.sa_sigaction = on_signal;
    sigemptyset(&action.sa_mask);
    sigaction(signals[i].number, &action, NULL);
  }
}

/* Why whisper.cpp stops the app, which it says just before it aborts. */
void nz_app_crash_note(const char *message) {
  if (atomic_flag_test_and_set(&noted)) return;
  push_text(&note_line, "note: ");
  push_value(&note_line, message);
  flush(&note_line);
}

/* A trap that ends the app, in the words of the runtime. */
void nz_app_crash_trap(const char *said) {
  if (atomic_flag_test_and_set(&crashed)) return;
  push_crash(&crash_line, said);
  push_thread(&crash_line);
}
