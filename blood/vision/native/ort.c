#ifdef _WIN32
#include <windows.h>
#else
#include <dlfcn.h>
#include <pthread.h>
#include <unistd.h>
#endif
#ifdef __APPLE__
#include <mach-o/dyld.h>
#endif
#include <stdint.h>
#include <string.h>

#include "onnxruntime_c_api.h"

static const OrtApi *api;
static OrtEnv *env;
static OrtAllocator *memory;

/// The length of `text`, put into `out` as far as it fits, as a negative number.
static int32_t say(uint8_t *out, size_t room, const char *text) {
  size_t length = strlen(text);
  if (length > room) length = room;
  memcpy(out, text, length);
  return -(int32_t)(length ? length : 1);
}

static int32_t answer(OrtStatus *status, uint8_t *out, size_t room) {
  if (!status) return 0;
  int32_t code = say(out, room, api->GetErrorMessage(status));
  api->ReleaseStatus(status);
  return code;
}

#ifdef _WIN32
static SRWLOCK opening = SRWLOCK_INIT;
static void lock(void) { AcquireSRWLockExclusive(&opening); }
static void unlock(void) { ReleaseSRWLockExclusive(&opening); }
static void *library(const char *path) {
  wchar_t wide[4096];
  if (!MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path, -1, wide, 4096)) return NULL;
  return LoadLibraryW(wide);
}
static void *symbol(void *opened, const char *name) { return (void *)GetProcAddress(opened, name); }
static int32_t failed(uint8_t *out, size_t room) {
  char text[512];
  DWORD length = FormatMessageA(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, NULL, GetLastError(), 0, text, 511, NULL);
  text[length] = 0;
  return say(out, room, text);
}
#else
static pthread_mutex_t opening = PTHREAD_MUTEX_INITIALIZER;
static void lock(void) { pthread_mutex_lock(&opening); }
static void unlock(void) { pthread_mutex_unlock(&opening); }
static void *library(const char *path) { return dlopen(path, RTLD_NOW | RTLD_LOCAL); }
static void *symbol(void *opened, const char *name) { return dlsym(opened, name); }
static int32_t failed(uint8_t *out, size_t room) {
  const char *text = dlerror();
  return say(out, room, text ? text : "unknown error");
}
#endif

static int32_t opened(const char *path, uint8_t *out, size_t room) {
  if (env) return 0;
  void *found = library(path);
  if (!found) return failed(out, room);
  const OrtApiBase *(*base)(void) = (const OrtApiBase *(*)(void))symbol(found, "OrtGetApiBase");
  if (!base) return failed(out, room);
  api = base()->GetApi(ORT_API_VERSION);
  if (!api) return say(out, room, base()->GetVersionString());
  OrtEnv *made = NULL;
  OrtStatus *status = api->CreateEnv(ORT_LOGGING_LEVEL_WARNING, "nuzky", &made);
  if (!status) status = api->DisableTelemetryEvents(made);
  if (!status) status = api->GetAllocatorWithDefaultOptions(&memory);
  if (!status) env = made;
  return answer(status, out, room);
}

int32_t nz_ort_open(const char *path, uint8_t *out, size_t room) {
  lock();
  int32_t code = opened(path, out, room);
  unlock();
  return code;
}

int64_t nz_vision_program(uint8_t *out, size_t room) {
#ifdef _WIN32
  wchar_t wide[4096];
  DWORD length = GetModuleFileNameW(NULL, wide, 4096);
  if (!length || length == 4096) return -1;
  return WideCharToMultiByte(CP_UTF8, 0, wide, (int)length, (char *)out, (int)room, NULL, NULL);
#elif defined(__APPLE__)
  uint32_t size = (uint32_t)room;
  return _NSGetExecutablePath((char *)out, &size) ? -1 : (int64_t)strlen((char *)out);
#else
  return readlink("/proc/self/exe", (char *)out, room);
#endif
}

/// The file this was compiled from in a build without optimisation, else nothing.
int64_t nz_vision_source(uint8_t *out, size_t room) {
#ifdef __OPTIMIZE__
  (void)out;
  (void)room;
  return 0;
#else
  return -say(out, room, __FILE__);
#endif
}

OrtSessionOptions *nz_ort_options(void) {
  OrtSessionOptions *options = NULL;
  OrtStatus *status = api->CreateSessionOptions(&options);
  if (status) api->ReleaseStatus(status);
  return options;
}
void nz_ort_options_free(OrtSessionOptions *options) { api->ReleaseSessionOptions(options); }

int32_t nz_ort_options_level(OrtSessionOptions *options, int32_t level, uint8_t *out, size_t room) {
  return answer(api->SetSessionGraphOptimizationLevel(options, (GraphOptimizationLevel)level), out, room);
}
int32_t nz_ort_options_threads(OrtSessionOptions *options, int32_t threads, uint8_t *out, size_t room) {
  return answer(api->SetIntraOpNumThreads(options, threads), out, room);
}
int32_t nz_ort_options_entry(OrtSessionOptions *options, const char *key, const char *value, uint8_t *out, size_t room) {
  return answer(api->AddSessionConfigEntry(options, key, value), out, room);
}
int32_t nz_ort_options_without_pattern(OrtSessionOptions *options, uint8_t *out, size_t room) {
  return answer(api->DisableMemPattern(options), out, room);
}
int32_t nz_ort_options_without_arena(OrtSessionOptions *options, uint8_t *out, size_t room) {
  return answer(api->DisableCpuMemArena(options), out, room);
}
int32_t nz_ort_options_dimension(OrtSessionOptions *options, const char *name, int64_t size, uint8_t *out, size_t room) {
  return answer(api->AddFreeDimensionOverrideByName(options, name, size), out, room);
}
/// `entries` are `count` keys, each followed by its value, every one ended by a zero byte.
int32_t nz_ort_options_provider(OrtSessionOptions *options, const char *name, const uint8_t *entries, size_t length, uint64_t count, uint8_t *out, size_t room) {
  (void)length;
  const char *keys[16], *values[16], *at = (const char *)entries;
  if (count > 16) return say(out, room, "too many options");
  for (size_t i = 0; i < count; i++) {
    keys[i] = at;
    at += strlen(at) + 1;
    values[i] = at;
    at += strlen(at) + 1;
  }
  return answer(api->SessionOptionsAppendExecutionProvider(options, name, keys, values, count), out, room);
}

int32_t nz_ort_session_file(OrtSessionOptions *options, const char *path, OrtSession **session, uint8_t *out, size_t room) {
#ifdef _WIN32
  wchar_t wide[4096];
  if (!MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path, -1, wide, 4096)) return failed(out, room);
  return answer(api->CreateSession(env, wide, options, session), out, room);
#else
  return answer(api->CreateSession(env, path, options, session), out, room);
#endif
}
int32_t nz_ort_session_bytes(OrtSessionOptions *options, const uint8_t *model, size_t length, OrtSession **session, uint8_t *out, size_t room) {
  return answer(api->CreateSessionFromArray(env, model, length, options, session), out, room);
}
void nz_ort_session_free(OrtSession *session) { api->ReleaseSession(session); }

/// The names of the inputs or outputs in the model's order, each ended by a zero byte, and how long they are together.
int32_t nz_ort_session_names(OrtSession *session, bool outputs, uint8_t *names, size_t space, uint8_t *out, size_t room) {
  size_t count = 0, at = 0;
  OrtStatus *status = outputs ? api->SessionGetOutputCount(session, &count) : api->SessionGetInputCount(session, &count);
  for (size_t i = 0; i < count && !status; i++) {
    char *name = NULL;
    status = outputs ? api->SessionGetOutputName(session, i, memory, &name) : api->SessionGetInputName(session, i, memory, &name);
    if (status) break;
    size_t length = strlen(name) + 1;
    bool fits = at + length <= space;
    if (fits) memcpy(names + at, name, length);
    at += length;
    status = api->AllocatorFree(memory, name);
    if (!fits && !status) return say(out, room, "the names are too long");
  }
  return status ? answer(status, out, room) : (int32_t)at;
}

/// A tensor of the kind `kind` with a copy of `bytes`.
int32_t nz_ort_value(int32_t kind, const int64_t *shape, size_t rank, const void *bytes, size_t length, OrtValue **value, uint8_t *out, size_t room) {
  OrtValue *made = NULL;
  void *data = NULL;
  size_t size = 0;
  OrtStatus *status = api->CreateTensorAsOrtValue(memory, shape, rank, (ONNXTensorElementDataType)kind, &made);
  if (!status) status = api->GetTensorSizeInBytes(made, &size);
  if (!status) status = api->GetTensorMutableData(made, &data);
  if (!status && size == length) {
    if (length) memcpy(data, bytes, length);
    *value = made;
    return 0;
  }
  if (made) api->ReleaseValue(made);
  return status ? answer(status, out, room) : say(out, room, "the data does not fill the shape");
}
int32_t nz_ort_value_f32(const int64_t *shape, size_t rank, const float *data, size_t count, OrtValue **value, uint8_t *out, size_t room) {
  return nz_ort_value(ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT, shape, rank, data, count * 4, value, out, room);
}
int32_t nz_ort_value_i64(const int64_t *shape, size_t rank, const int64_t *data, size_t count, OrtValue **value, uint8_t *out, size_t room) {
  return nz_ort_value(ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64, shape, rank, data, count * 8, value, out, room);
}
void nz_ort_value_free(OrtValue *value) { api->ReleaseValue(value); }

/// How many dimensions the tensor has; `kind` is ONNX's number of what it holds.
int32_t nz_ort_value_shape(OrtValue *value, int64_t *shape, size_t space, int32_t *kind, uint8_t *out, size_t room) {
  OrtTensorTypeAndShapeInfo *info = NULL;
  size_t rank = 0;
  ONNXTensorElementDataType type = ONNX_TENSOR_ELEMENT_DATA_TYPE_UNDEFINED;
  OrtStatus *status = api->GetTensorTypeAndShape(value, &info);
  if (status) return answer(status, out, room);
  status = api->GetDimensionsCount(info, &rank);
  if (!status && rank <= space) status = api->GetDimensions(info, shape, rank);
  if (!status) status = api->GetTensorElementType(info, &type);
  api->ReleaseTensorTypeAndShapeInfo(info);
  *kind = type;
  if (status) return answer(status, out, room);
  return rank <= space ? (int32_t)rank : say(out, room, "too many dimensions");
}
/// Copies `count` floats of the tensor, which has to hold as many.
int32_t nz_ort_value_floats(OrtValue *value, float *to, size_t count, uint8_t *out, size_t room) {
  void *data = NULL;
  int32_t code = answer(api->GetTensorMutableData(value, &data), out, room);
  if (!code && count) memcpy(to, data, count * 4);
  return code;
}

OrtRunOptions *nz_ort_run_options(void) {
  OrtRunOptions *options = NULL;
  OrtStatus *status = api->CreateRunOptions(&options);
  if (status) api->ReleaseStatus(status);
  return options;
}
void nz_ort_run_options_free(OrtRunOptions *options) { api->ReleaseRunOptions(options); }
void nz_ort_terminate(OrtRunOptions *options) {
  OrtStatus *status = api->RunOptionsSetTerminate(options);
  if (status) api->ReleaseStatus(status);
}

/// Names are ended by a zero byte each.
int32_t nz_ort_run(OrtSession *session, OrtRunOptions *options, const uint8_t *input_names, size_t input_length, OrtValue *const *inputs, size_t input_count, const uint8_t *output_names, size_t output_length, OrtValue **outputs, size_t output_count, uint8_t *out, size_t room) {
  (void)input_length;
  (void)output_length;
  const char *from[128], *to[128];
  if (input_count > 128 || output_count > 128) return say(out, room, "too many values");
  const char *at = (const char *)input_names;
  for (size_t i = 0; i < input_count; i++, at += strlen(at) + 1) from[i] = at;
  at = (const char *)output_names;
  for (size_t i = 0; i < output_count; i++, at += strlen(at) + 1) {
    to[i] = at;
    outputs[i] = NULL;
  }
  return answer(api->Run(session, options, from, (const OrtValue *const *)inputs, input_count, to, output_count, outputs), out, room);
}
