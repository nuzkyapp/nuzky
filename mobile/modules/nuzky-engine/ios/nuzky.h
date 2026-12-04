#include <stddef.h>
#include <stdint.h>

typedef void (*NzListener)(const char *kind, const char *json, const uint8_t *data, size_t len);

void nz_listen(NzListener listener);
char *nz_call(const char *method, const char *args);
void nz_free(char *answer);
