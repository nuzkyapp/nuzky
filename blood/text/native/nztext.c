#include <dirent.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include <hb-ot.h>
#include <hb.h>

#include <ft2build.h>
#include FT_FREETYPE_H
#include FT_MULTIPLE_MASTERS_H
#include FT_OUTLINE_H
#include FT_PARAMETER_TAGS_H

#include <internal/ttobjs.h>

typedef struct {
    int32_t *out;
    size_t len, cap;
} Sink;

hb_blob_t *nzt_blob_open(const char *path) { return hb_blob_create_from_file_or_fail(path); }

hb_blob_t *nzt_blob_copy(const uint8_t *data, size_t len) {
    return hb_blob_create_or_fail((const char *)data, (unsigned)len, HB_MEMORY_MODE_DUPLICATE, NULL, NULL);
}

void nzt_blob_read(hb_blob_t *blob, uint32_t at, uint8_t *out, size_t len) {
    memcpy(out, hb_blob_get_data(blob, NULL) + at, len);
}

DIR *nzt_folder_open(const char *path) { return opendir(path); }

int64_t nzt_folder_next(DIR *folder, uint8_t *name, size_t cap) {
    struct dirent *entry = readdir(folder);
    if (!entry) return -1;
    size_t len = strlen(entry->d_name);
    if (len > cap) return 0;
    memcpy(name, entry->d_name, len);
    return (int64_t)len;
}

int32_t nzt_folder_close(DIR *folder) { return closedir(folder); }

hb_font_t *nzt_shaper_open(hb_blob_t *blob, uint32_t index) {
    hb_face_t *face = hb_face_create_or_fail(blob, index);
    if (!face) return NULL;
    hb_font_t *font = hb_font_create(face);
    hb_face_destroy(face);
    return font;
}

void nzt_shaper_vary(hb_font_t *font, uint32_t tag, float value) {
    hb_variation_t variation = {tag, value};
    hb_font_set_variations(font, &variation, 1);
}

uint32_t nzt_shaper_coords(hb_font_t *font, int32_t *out, size_t cap) {
    unsigned len;
    const int *coords = hb_font_get_var_coords_normalized(font, &len);
    for (size_t i = 0; i < len && i < cap; i++) out[i] = coords[i];
    return len;
}

uint32_t nzt_shaper_glyph(hb_font_t *font, uint32_t character) {
    hb_codepoint_t glyph = 0;
    hb_font_get_nominal_glyph(font, character, &glyph);
    return glyph;
}

uint32_t nzt_shape(hb_font_t *font, const uint8_t *text, size_t text_len, int32_t rtl, const uint32_t *features,
                   size_t features_len, int32_t *out, size_t cap) {
    hb_buffer_t *buffer = hb_buffer_create();
    hb_buffer_add_utf8(buffer, (const char *)text, (int)text_len, 0, (int)text_len);
    hb_buffer_set_direction(buffer, rtl ? HB_DIRECTION_RTL : HB_DIRECTION_LTR);
    hb_buffer_guess_segment_properties(buffer);
    hb_buffer_set_language(buffer, HB_LANGUAGE_INVALID);
    hb_shape(font, buffer, (const hb_feature_t *)features, (unsigned)(features_len / 4));
    unsigned len;
    hb_glyph_info_t *infos = hb_buffer_get_glyph_infos(buffer, &len);
    hb_glyph_position_t *positions = hb_buffer_get_glyph_positions(buffer, &len);
    for (size_t i = 0; i < len && (i + 1) * 6 <= cap; i++) {
        int32_t *to = out + i * 6;
        to[0] = (int32_t)infos[i].codepoint;
        to[1] = (int32_t)infos[i].cluster;
        to[2] = positions[i].x_advance;
        to[3] = positions[i].y_advance;
        to[4] = positions[i].x_offset;
        to[5] = positions[i].y_offset;
    }
    hb_buffer_destroy(buffer);
    return len;
}

FT_Library nzt_library_open(void) {
    FT_Library library = NULL;
    FT_Init_FreeType(&library);
    return library;
}

FT_Face nzt_scaler_open(FT_Library library, hb_blob_t *blob, uint32_t index) {
    FT_Face face = NULL;
    unsigned len;
    const char *data = hb_blob_get_data(blob, &len);
    FT_Parameter outlines_only = {FT_PARAM_TAG_IGNORE_SBIX, NULL};
    FT_Open_Args args = {
        .flags = FT_OPEN_MEMORY | FT_OPEN_PARAMS,
        .memory_base = (const FT_Byte *)data,
        .memory_size = (FT_Long)len,
        .num_params = 1,
        .params = &outlines_only,
    };
    FT_Open_Face(library, &args, (FT_Long)index, &face);
    return face;
}

int32_t nzt_scaler_vary(FT_Face face, const int32_t *coords, size_t len) {
    FT_Fixed fixed[64];
    size_t count = len < 64 ? len : 64;
    for (size_t i = 0; i < count; i++) fixed[i] = coords[i];
    return FT_Set_Var_Blend_Coordinates(face, (FT_UInt)count, fixed);
}

int32_t nzt_scaler_size(FT_Face face, int32_t size) {
    FT_Size_RequestRec request = {FT_SIZE_REQUEST_TYPE_NOMINAL, size, size, 0, 0};
    return FT_Request_Size(face, &request);
}

uint32_t nzt_scaler_instruct_control(FT_Face face) { return ((TT_Size)face->size)->GS.instruct_control; }

static int put(Sink *sink, int32_t verb, const FT_Vector *a, const FT_Vector *b, const FT_Vector *c) {
    if (sink->len + 7 <= sink->cap) {
        int32_t *to = sink->out + sink->len;
        to[0] = verb;
        to[1] = a ? (int32_t)a->x : 0;
        to[2] = a ? (int32_t)a->y : 0;
        to[3] = b ? (int32_t)b->x : 0;
        to[4] = b ? (int32_t)b->y : 0;
        to[5] = c ? (int32_t)c->x : 0;
        to[6] = c ? (int32_t)c->y : 0;
    }
    sink->len += 7;
    return 0;
}

static int move_to(const FT_Vector *a, void *sink) { return put(sink, 0, a, NULL, NULL); }
static int line_to(const FT_Vector *a, void *sink) { return put(sink, 1, a, NULL, NULL); }
static int quad_to(const FT_Vector *a, const FT_Vector *b, void *sink) { return put(sink, 2, a, b, NULL); }
static int cubic_to(const FT_Vector *a, const FT_Vector *b, const FT_Vector *c, void *sink) {
    return put(sink, 3, a, b, c);
}

int64_t nzt_scaler_outline(FT_Face face, int32_t *out, size_t cap) {
    FT_Outline_Funcs funcs = {move_to, line_to, quad_to, cubic_to, 0, 0};
    Sink sink = {out, 0, cap};
    int error = FT_Outline_Decompose(&face->glyph->outline, &funcs, &sink);
    return error ? -error : (int64_t)(sink.len / 7);
}
