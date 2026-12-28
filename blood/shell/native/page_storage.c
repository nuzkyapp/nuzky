#include <limits.h>
#include <sqlite3.h>
#include <string.h>

#include "shell.h"

static void put(uint8_t *out, size_t room, uint64_t at, const void *bytes, size_t len) {
  if (len && at + len <= room) memcpy(out + at, bytes, len);
}

/* Every row of the storage of a page in the SQLite file `path`: the length of the key in four bytes, the
   key, the length of the value and the value as WebKit wrote it. Answers how many bytes there are, which fill `out` when they fit,
   or minus SQLite's code when the file cannot be read. */
int64_t nz_shell_page_storage(const uint8_t *path, size_t len, uint8_t *out, size_t room) {
  char name[PATH_MAX];
  if (len >= sizeof name) return -SQLITE_CANTOPEN;
  memcpy(name, path, len);
  name[len] = 0;
  sqlite3 *file = NULL;
  sqlite3_stmt *rows = NULL;
  int code = sqlite3_open_v2(name, &file, SQLITE_OPEN_READWRITE, NULL);
  if (code == SQLITE_OK) code = sqlite3_prepare_v2(file, "SELECT key, value FROM ItemTable", -1, &rows, NULL);
  uint64_t at = 0;
  while (code == SQLITE_OK || code == SQLITE_ROW) {
    code = sqlite3_step(rows);
    if (code != SQLITE_ROW) break;
    const void *parts[2] = {sqlite3_column_text(rows, 0), sqlite3_column_blob(rows, 1)};
    for (int i = 0; i < 2; i++) {
      uint32_t size = (uint32_t)sqlite3_column_bytes(rows, i);
      put(out, room, at, &size, sizeof size);
      put(out, room, at + sizeof size, parts[i], size);
      at += sizeof size + size;
    }
  }
  sqlite3_finalize(rows);
  sqlite3_close(file);
  return code == SQLITE_DONE ? (int64_t)at : -(int64_t)(code ? code : SQLITE_ERROR);
}
