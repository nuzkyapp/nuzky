/* A file of its own, because Blood compiles a C source of over 64 MB after its #embeds anew in every build and then links the
   whole program again, even when nothing changed. */
#include "library.h"

static const uint8_t catalog[] = {
#embed "../../../assets/stickers/catalog.json"
};
static const uint8_t art[] = {
#embed "../../../assets/stickers/art.pack"
};

const struct nz_mcp_file nz_mcp_stickers[2] = {
    {"stickers.json", catalog, sizeof catalog},
    {"stickers.pack", art, sizeof art},
};
