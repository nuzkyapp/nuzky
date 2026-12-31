#pragma once
#include <stddef.h>
#include <stdint.h>

typedef struct {
  size_t len;
  uint8_t data[];
} nz_bytes;

nz_bytes *nz_bytes_of(const void *data, size_t len);
