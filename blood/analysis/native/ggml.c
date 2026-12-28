#include <stdint.h>
#include <stdlib.h>

#include "ggml-backend.h"
#include "ggml.h"

#ifdef __APPLE__
#include <CoreFoundation/CoreFoundation.h>
void *MTLCreateSystemDefaultDevice(void);

bool nz_ggml_metal(void) {
  void *device = MTLCreateSystemDefaultDevice();
  if (device) CFRelease(device);
  return device != NULL;
}
#else
bool nz_ggml_metal(void) { return false; }
#endif

typedef struct {
  /// 1 for a graphics card, 2 for integrated graphics, 0 for another device.
  int32_t kind;
  int32_t reserved;
  uint64_t memory;
} Device;

void nz_ggml_on_abort(void (*hook)(const char *)) { ggml_set_abort_callback(hook); }

bool nz_ggml_has_processor(void) { return ggml_backend_dev_by_type(GGML_BACKEND_DEVICE_TYPE_CPU) != NULL; }

uint64_t nz_ggml_devices(void) { return ggml_backend_dev_count(); }

Device nz_ggml_device(uint64_t i) {
  ggml_backend_dev_t device = ggml_backend_dev_get(i);
  size_t free = 0, total = 0;
  switch (ggml_backend_dev_type(device)) {
    case GGML_BACKEND_DEVICE_TYPE_GPU:
      ggml_backend_dev_memory(device, &free, &total);
      return (Device){.kind = 1, .memory = total};
    case GGML_BACKEND_DEVICE_TYPE_IGPU:
      return (Device){.kind = 2};
    default:
      return (Device){0};
  }
}

bool nz_ggml_set_variable(const char *name, const char *value) {
#ifdef _WIN32
  return _putenv_s(name, value) == 0;
#else
  return setenv(name, value, 0) == 0;
#endif
}
