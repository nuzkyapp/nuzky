#include "quickjs.h"
#include <pthread.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#ifdef __linux__
#include <sys/prctl.h>
#include <sys/resource.h>
#endif

/* Holds at most `most` bytes: what comes after them is left out, and it is `full`. */
typedef struct {
  uint8_t *at;
  size_t len, cap, most;
  int full;
} Buffer;

static void start(Buffer *b) { b->len = 0, b->full = 0; }

static void put(Buffer *b, const void *bytes, size_t n) {
  if (b->full || n > b->most - b->len) {
    b->full = 1;
    return;
  }
  if (b->len + n > b->cap) {
    size_t cap = (b->len + n) * 2 + 64;
    uint8_t *at = realloc(b->at, cap);
    if (!at) abort();
    b->at = at;
    b->cap = cap;
  }
  if (n) memcpy(b->at + b->len, bytes, n);
  b->len += n;
}

static void put_tag(Buffer *b, uint8_t tag) { put(b, &tag, 1); }

static void put_sized(Buffer *b, const void *bytes, uint64_t n) {
  put(b, &n, sizeof n);
  put(b, bytes, n);
}

/* What a value is written as: a tag, then its content. script.blood reads and writes the same. */
enum {
  UNDEFINED, NIL, NO, YES, INT, FLOAT, TEXT, BYTES, LIST, OBJECT,
  SYMBOL, CONSTRUCTOR, FUNCTION, PROMISE, EXCEPTION, PROXY, MODULE, BIG_INT, UNINITIALIZED, UNKNOWN,
  END, THROW, THROW_TYPE,
};

enum { RUNNING, ASKING, ANSWERED, ENDED };

typedef struct {
  pthread_t thread;
  pthread_mutex_t lock;
  pthread_cond_t turn;
  int state;
  uint64_t deadline_ns;
  int64_t memory, stack;
  int late;
  char *source, *input, *names;
  size_t source_len, input_len;
  int has_input;
  Buffer said, answer;
} Script;

static uint64_t now_ns(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return (uint64_t)t.tv_sec * 1000000000u + (uint64_t)t.tv_nsec;
}

static int over(JSContext *c, void *script) {
  (void)c;
  return now_ns() >= ((Script *)script)->deadline_ns;
}

static int put_text(JSContext *c, Buffer *b, uint8_t tag, JSValueConst v) {
  size_t n = 0;
  const char *s = JS_ToCStringLen(c, &n, v);
  if (!s) return -1;
  put_tag(b, tag);
  put_sized(b, s, n);
  JS_FreeCString(c, s);
  return 0;
}

static uint8_t kind_of(JSContext *c, JSValueConst v) {
  if (JS_IsArray(v)) return LIST;
  if (JS_IsConstructor(c, v)) return CONSTRUCTOR;
  if (JS_IsFunction(c, v)) return FUNCTION;
  if (JS_IsPromise(v)) return PROMISE;
  if (JS_IsError(v)) return EXCEPTION;
  if (JS_IsProxy(v)) return PROXY;
  return OBJECT;
}

static int put_value(JSContext *c, Buffer *b, JSValueConst v, int depth);

/* A list up to its first item that is no text: only lists of texts are read, and one without items may say it has
   billions. */
static int put_list(JSContext *c, Buffer *b, JSValueConst v, int depth) {
  int64_t n = 0;
  if (JS_GetLength(c, v, &n) < 0) return -1;
  put_tag(b, LIST);
  for (int64_t i = 0; i < n && !b->full; i++) {
    JSValue held = JS_GetPropertyInt64(c, v, i);
    int last = !JS_IsString(held);
    int bad = JS_IsException(held) || put_value(c, b, held, depth - 1) < 0;
    JS_FreeValue(c, held);
    if (bad) return -1;
    if (last) break;
  }
  put_tag(b, END);
  return 0;
}

static int put_object(JSContext *c, Buffer *b, JSValueConst v, int depth) {
  JSPropertyEnum *names = NULL;
  uint32_t n = 0;
  int bad = 0;
  if (JS_GetOwnPropertyNames(c, &names, &n, v, JS_GPN_STRING_MASK | JS_GPN_ENUM_ONLY) < 0) return -1;
  for (uint32_t i = 0; i < n && !bad && !b->full; i++) {
    JSValue name = JS_AtomToString(c, names[i].atom);
    JSValue held = JS_GetProperty(c, v, names[i].atom);
    bad = JS_IsException(name) || JS_IsException(held) || put_text(c, b, TEXT, name) < 0 || put_value(c, b, held, depth - 1) < 0;
    JS_FreeValue(c, name);
    JS_FreeValue(c, held);
  }
  JS_FreePropertyEnum(c, names, n);
  put_tag(b, END);
  return bad ? -1 : 0;
}

/* A list or an object deeper than `depth` is written as one without content. */
static int put_value(JSContext *c, Buffer *b, JSValueConst v, int depth) {
  switch (JS_VALUE_GET_NORM_TAG(v)) {
  case JS_TAG_UNDEFINED: put_tag(b, UNDEFINED); return 0;
  case JS_TAG_NULL: put_tag(b, NIL); return 0;
  case JS_TAG_BOOL: put_tag(b, JS_VALUE_GET_BOOL(v) ? YES : NO); return 0;
  case JS_TAG_INT:
  case JS_TAG_FLOAT64: {
    int whole = JS_VALUE_GET_NORM_TAG(v) == JS_TAG_INT;
    double x = whole ? JS_VALUE_GET_INT(v) : JS_VALUE_GET_FLOAT64(v);
    put_tag(b, whole ? INT : FLOAT);
    put(b, &x, sizeof x);
    return 0;
  }
  case JS_TAG_STRING:
  case JS_TAG_STRING_ROPE: return put_text(c, b, TEXT, v);
  case JS_TAG_SYMBOL: put_tag(b, SYMBOL); return 0;
  case JS_TAG_MODULE: put_tag(b, MODULE); return 0;
  case JS_TAG_BIG_INT:
  case JS_TAG_SHORT_BIG_INT: put_tag(b, BIG_INT); return 0;
  case JS_TAG_UNINITIALIZED: put_tag(b, UNINITIALIZED); return 0;
  case JS_TAG_OBJECT: break;
  default: put_tag(b, UNKNOWN); return 0;
  }
  if (JS_GetTypedArrayType(v) == JS_TYPED_ARRAY_UINT8 || JS_IsArrayBuffer(v)) {
    size_t n = 0;
    uint8_t *bytes = JS_IsArrayBuffer(v) ? JS_GetArrayBuffer(c, &n, v) : JS_GetUint8Array(c, &n, v);
    if (!bytes) JS_FreeValue(c, JS_GetException(c));
    put_tag(b, BYTES);
    put_sized(b, bytes, bytes ? n : 0);
    return 0;
  }
  uint8_t kind = kind_of(c, v);
  if (kind == LIST && depth > 0) return put_list(c, b, v, depth);
  put_tag(b, kind);
  if (kind == OBJECT && depth > 0) return put_object(c, b, v, depth);
  if (kind == LIST || kind == OBJECT) put_tag(b, END);
  return 0;
}

static uint64_t take_size(const uint8_t **at) {
  uint64_t n;
  memcpy(&n, *at, sizeof n);
  *at += sizeof n;
  return n;
}

/* The value an answer says; one that says to throw is thrown. */
static JSValue taken(JSContext *c, const uint8_t **at) {
  uint8_t tag = *(*at)++;
  switch (tag) {
  case NIL: return JS_NULL;
  case NO: return JS_FALSE;
  case YES: return JS_TRUE;
  case INT:
  case FLOAT: {
    double x;
    memcpy(&x, *at, sizeof x);
    *at += sizeof x;
    return JS_NewNumber(c, x);
  }
  case TEXT:
  case BYTES:
  case THROW:
  case THROW_TYPE: {
    uint64_t n = take_size(at);
    const char *bytes = (const char *)*at;
    *at += n;
    if (tag == TEXT) return JS_NewStringLen(c, bytes, n);
    if (tag == BYTES) return JS_NewUint8ArrayCopy(c, (const uint8_t *)bytes, n);
    if (tag == THROW_TYPE) return JS_ThrowTypeError(c, "%.*s", (int)n, bytes);
    JSValue error = JS_NewError(c);
    if (JS_IsException(error)) return error;
    JSValue words = JS_NewStringLen(c, bytes, n);
    if (JS_IsException(words) || JS_SetPropertyStr(c, error, "message", words) < 0) {
      JS_FreeValue(c, error);
      return JS_EXCEPTION;
    }
    return JS_Throw(c, error);
  }
  case LIST: {
    JSValue list = JS_NewArray(c);
    for (int64_t i = 0; **at != END && !JS_IsException(list); i++) {
      JSValue held = taken(c, at);
      if (JS_IsException(held) || JS_SetPropertyInt64(c, list, i, held) < 0) {
        JS_FreeValue(c, list);
        return JS_EXCEPTION;
      }
    }
    ++*at;
    return list;
  }
  case OBJECT: {
    JSValue object = JS_NewObject(c);
    while (**at != END && !JS_IsException(object)) {
      ++*at;
      uint64_t length = take_size(at);
      JSAtom name = JS_NewAtomLen(c, (const char *)*at, length);
      *at += length;
      JSValue held = taken(c, at);
      int bad = JS_IsException(held) || JS_SetProperty(c, object, name, held) < 0;
      JS_FreeAtom(c, name);
      if (bad) {
        JS_FreeValue(c, object);
        return JS_EXCEPTION;
      }
    }
    ++*at;
    return object;
  }
  default: return JS_UNDEFINED;
  }
}

static void turn_to(Script *s, int state) {
  pthread_mutex_lock(&s->lock);
  s->state = state;
  pthread_cond_broadcast(&s->turn);
  pthread_mutex_unlock(&s->lock);
}

/* A function of the program: the number of its name, then what it was called with. It returns what is answered. */
static JSValue call_out(JSContext *c, JSValueConst self, int argc, JSValueConst *argv, int which) {
  (void)self;
  Script *s = JS_GetContextOpaque(c);
  int as_json = which < 0;
  uint32_t name = (uint32_t)(as_json ? -which - 1 : which);
  start(&s->said);
  put(&s->said, &name, sizeof name);
  for (int i = 0; i < argc; i++) {
    if (!as_json || JS_IsString(argv[i])) {
      if (put_value(c, &s->said, argv[i], 3) < 0) return JS_EXCEPTION;
      continue;
    }
    JSValue json = JS_JSONStringify(c, argv[i], JS_UNDEFINED, JS_UNDEFINED);
    int bad = JS_IsException(json) || put_value(c, &s->said, json, 0) < 0;
    JS_FreeValue(c, json);
    if (bad) return JS_EXCEPTION;
  }
  put_tag(&s->said, END);
  if (s->said.full) return JS_ThrowOutOfMemory(c);
  pthread_mutex_lock(&s->lock);
  s->state = ASKING;
  pthread_cond_broadcast(&s->turn);
  while (s->state != ANSWERED) pthread_cond_wait(&s->turn, &s->lock);
  s->state = RUNNING;
  pthread_mutex_unlock(&s->lock);
  const uint8_t *at = s->answer.at;
  return taken(c, &at);
}

/* Makes the object `nuzky`. Each line of `names` is a function; one with a dot belongs to an object of its own, and one
   that starts with `=` gets what it is called with as JSON. */
static int install(JSContext *c, char *names) {
  JSValue all = JS_GetGlobalObject(c);
  JSValue nuzky = JS_NewObject(c);
  int bad = JS_IsException(nuzky), which = 0;
  char *rest = names, *name;
  while (!bad && (name = strsep(&rest, "\n"))) {
    int as_json = *name == '=';
    name += as_json;
    char *dot = strchr(name, '.');
    JSValue owner = JS_DupValue(c, nuzky);
    if (dot) {
      *dot = 0;
      JS_FreeValue(c, owner);
      owner = JS_GetPropertyStr(c, nuzky, name);
      if (JS_IsUndefined(owner)) {
        owner = JS_NewObject(c);
        bad = JS_IsException(owner) || JS_SetPropertyStr(c, nuzky, name, JS_DupValue(c, owner)) < 0;
      }
      name = dot + 1;
    }
    if (!bad) {
      JSValue f = JS_NewCFunctionMagic(c, call_out, name, 0, JS_CFUNC_generic_magic, as_json ? -which - 1 : which);
      bad = JS_IsException(f) || JS_SetPropertyStr(c, owner, name, f) < 0;
    }
    JS_FreeValue(c, owner);
    which++;
  }
  if (bad) JS_FreeValue(c, nuzky);
  else bad = JS_SetPropertyStr(c, all, "nuzky", nuzky) < 0;
  JS_FreeValue(c, all);
  return bad ? -1 : 0;
}

static const char ASK[] = "typeof run === 'function' ? run : undefined";

static JSValue played(JSContext *c, Script *s) {
  if (install(c, s->names) < 0) return JS_EXCEPTION;
  JSValue v = JS_Eval(c, s->source, s->source_len, "plugin.js", JS_EVAL_TYPE_GLOBAL);
  if (JS_IsException(v)) return v;
  JS_FreeValue(c, v);
  JSValue run = JS_Eval(c, ASK, sizeof ASK - 1, "eval_script", JS_EVAL_TYPE_GLOBAL | JS_EVAL_FLAG_STRICT);
  if (JS_IsException(run)) return run;
  if (!JS_IsFunction(c, run)) return JS_ThrowTypeError(c, "plugin.js defines no function run(ctx)");
  if (!s->has_input) {
    JS_FreeValue(c, run);
    return JS_UNDEFINED;
  }
  JSValue given = JS_ParseJSON(c, s->input, s->input_len, "<input>");
  if (JS_IsException(given)) {
    JS_FreeValue(c, run);
    return given;
  }
  v = JS_Call(c, run, JS_UNDEFINED, 1, &given);
  JS_FreeValue(c, given);
  JS_FreeValue(c, run);
  if (JS_IsException(v)) return v;
  JSValue json = JS_JSONStringify(c, v, JS_UNDEFINED, JS_UNDEFINED);
  JS_FreeValue(c, v);
  return json;
}

/* A property of what was thrown as a text; a getter that throws leaves nothing. */
static void put_said(JSContext *c, Buffer *b, JSValueConst error, const char *name, int any) {
  JSValue v = JS_GetPropertyStr(c, error, name);
  int there = !JS_IsException(v) && !JS_IsUndefined(v) && !JS_IsNull(v) && (any || JS_IsString(v));
  if (!there || put_text(c, b, TEXT, v) < 0) put_tag(b, UNDEFINED);
  JS_FreeValue(c, v);
  JS_FreeValue(c, JS_GetException(c));
}

/* How it ended: what `run` returned as JSON, or what was thrown: null, an error with its name, message and stack, or
   another value as JSON. */
static void put_end(JSContext *c, Buffer *b, JSValue v) {
  start(b);
  if (!JS_IsException(v)) {
    put_tag(b, YES);
    if (put_value(c, b, v, 0) == 0) return;
    start(b);
  }
  JSValue error = JS_GetException(c);
  if (JS_IsNull(error)) {
    put_tag(b, NIL);
  } else if (JS_IsError(error)) {
    put_tag(b, EXCEPTION);
    put_said(c, b, error, "name", 0);
    put_said(c, b, error, "message", 1);
    put_said(c, b, error, "stack", 1);
  } else {
    put_tag(b, UNKNOWN);
    JSValue json = JS_JSONStringify(c, error, JS_UNDEFINED, JS_UNDEFINED);
    if (!JS_IsString(json) || put_text(c, b, TEXT, json) < 0) put_tag(b, UNDEFINED);
    JS_FreeValue(c, json);
    JS_FreeValue(c, JS_GetException(c));
  }
  JS_FreeValue(c, error);
}

static void *work(void *given) {
  Script *s = given;
  JSRuntime *rt = JS_NewRuntime();
  JSContext *c = NULL;
  if (rt) {
    JS_SetMemoryLimit(rt, (size_t)s->memory);
    JS_SetMaxStackSize(rt, (size_t)s->stack);
    JS_SetInterruptHandler(rt, over, s);
    c = JS_NewContext(rt);
  }
  if (c) {
    JS_SetContextOpaque(c, s);
    JSValue v = played(c, s);
    s->late = now_ns() >= s->deadline_ns;
    put_end(c, &s->said, v);
    if (s->said.full) {
      start(&s->said);
      put_tag(&s->said, NIL);
    }
    JS_FreeValue(c, v);
    JS_FreeContext(c);
  } else {
    start(&s->said);
    put_tag(&s->said, NO);
  }
  if (rt) JS_FreeRuntime(rt);
  turn_to(s, ENDED);
  return NULL;
}

static char *copy_of(const uint8_t *bytes, size_t n) {
  char *copy = malloc(n + 1);
  if (!copy) abort();
  if (n) memcpy(copy, bytes, n);
  copy[n] = 0;
  return copy;
}

/* Runs the script on a thread of its own; 0 when none starts. It may say `most` bytes at once. */
uint64_t nz_mcp_script_start(const uint8_t *source, size_t source_len, const uint8_t *input, size_t input_len, int32_t has_input,
                             const uint8_t *names, size_t names_len, uint64_t limit_ns, int64_t memory, int64_t stack, uint64_t most) {
  Script *s = calloc(1, sizeof *s);
  if (!s) return 0;
  s->source = copy_of(source, source_len);
  s->source_len = source_len;
  s->input = copy_of(input, input_len);
  s->input_len = input_len;
  s->has_input = has_input;
  s->names = copy_of(names, names_len);
  s->deadline_ns = now_ns() + limit_ns;
  s->said.most = most;
  s->answer.most = SIZE_MAX;
  s->memory = memory;
  s->stack = stack;
  pthread_mutex_init(&s->lock, NULL);
  pthread_cond_init(&s->turn, NULL);
  pthread_attr_t how;
  pthread_attr_init(&how);
  pthread_attr_setstacksize(&how, 8 << 20);
  int bad = pthread_create(&s->thread, &how, work, s);
  pthread_attr_destroy(&how);
  if (!bad) return (uint64_t)(uintptr_t)s;
  pthread_mutex_destroy(&s->lock);
  pthread_cond_destroy(&s->turn);
  free(s->source);
  free(s->input);
  free(s->names);
  free(s);
  return 0;
}

/* Waits until the script calls out, 1, or has ended, 0; `said` then holds what it says. */
int32_t nz_mcp_script_next(uint64_t script) {
  Script *s = (Script *)(uintptr_t)script;
  pthread_mutex_lock(&s->lock);
  while (s->state != ASKING && s->state != ENDED) pthread_cond_wait(&s->turn, &s->lock);
  int asks = s->state == ASKING;
  pthread_mutex_unlock(&s->lock);
  return asks;
}

int64_t nz_mcp_script_said_len(uint64_t script) { return (int64_t)((Script *)(uintptr_t)script)->said.len; }

/* Whether its time was over when it ended. */
int32_t nz_mcp_script_late(uint64_t script) { return ((Script *)(uintptr_t)script)->late; }

void nz_mcp_script_said(uint64_t script, uint8_t *out, size_t cap) {
  Script *s = (Script *)(uintptr_t)script;
  if (s->said.len <= cap && s->said.len) memcpy(out, s->said.at, s->said.len);
}

void nz_mcp_script_answer(uint64_t script, const uint8_t *answer, size_t n) {
  Script *s = (Script *)(uintptr_t)script;
  start(&s->answer);
  put(&s->answer, answer, n);
  turn_to(s, ANSWERED);
}

/* Lets go of a script that has ended. */
void nz_mcp_script_close(uint64_t script) {
  Script *s = (Script *)(uintptr_t)script;
  pthread_join(s->thread, NULL);
  pthread_mutex_destroy(&s->lock);
  pthread_cond_destroy(&s->turn);
  free(s->source);
  free(s->input);
  free(s->names);
  free(s->said.at);
  free(s->answer.at);
  free(s);
}

/* Holds this process to `memory` bytes where the system can, and keeps others from reading it. */
void nz_mcp_limit_memory(uint64_t memory) {
#ifdef __linux__
  struct rlimit limit = {memory, memory};
  setrlimit(RLIMIT_DATA, &limit);
  prctl(PR_SET_DUMPABLE, 0);
#else
  (void)memory;
#endif
}

/* Ends this process after `seconds`, whatever it does then. */
void nz_mcp_end_after(uint32_t seconds) { alarm(seconds); }
