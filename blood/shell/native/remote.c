#include <stddef.h>
#include <stdint.h>
#include <string.h>

static const uint8_t page[] = {
#embed "../../../src-tauri/remote/index.html"
};
static const uint8_t script[] = {
#embed "../../../src-tauri/remote/app.js"
};
static const uint8_t style[] = {
#embed "../../../src-tauri/remote/app.css"
};

static bool named(const uint8_t *name, size_t len, const char *file) { return len == strlen(file) && !memcmp(name, file, len); }

/* A file of the page a phone opens. Answers how long it is, also when there is less room. */
uint64_t nz_shell_remote_file(const uint8_t *name, size_t len, uint8_t *out, size_t room) {
  const uint8_t *file = named(name, len, "index.html") ? page : named(name, len, "app.js") ? script : style;
  size_t size = file == page ? sizeof page : file == script ? sizeof script : sizeof style;
  if (size <= room) memcpy(out, file, size);
  return size;
}
