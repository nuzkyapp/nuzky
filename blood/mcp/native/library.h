#pragma once
#include <stddef.h>
#include <stdint.h>

struct nz_mcp_file {
    const char *name;
    const uint8_t *bytes;
    size_t size;
};

extern const struct nz_mcp_file nz_mcp_stickers[2];
