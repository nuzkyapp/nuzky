#include <stddef.h>
#include <stdint.h>
#include <string.h>

static const uint8_t guide_file[] = {
#embed "../../../skills/nuzky-edit/SKILL.md"
};
static const uint8_t fit_length_file[] = {
#embed "../../../skills/nuzky-edit/fit-length.md"
};
static const uint8_t asides_file[] = {
#embed "../../../skills/nuzky-edit/asides.md"
};
static const uint8_t speed_through_waits_file[] = {
#embed "../../../skills/nuzky-edit/speed-through-waits.md"
};
static const uint8_t cold_open_file[] = {
#embed "../../../skills/nuzky-edit/cold-open.md"
};
static const uint8_t punch_in_file[] = {
#embed "../../../skills/nuzky-edit/punch-in.md"
};
static const uint8_t choosing_transitions_file[] = {
#embed "../../../skills/nuzky-edit/choosing-transitions.md"
};
static const uint8_t cuts_between_shots_file[] = {
#embed "../../../skills/nuzky-edit/cuts-between-shots.md"
};
static const uint8_t color_match_file[] = {
#embed "../../../skills/nuzky-edit/color-match.md"
};
static const uint8_t frame_screen_file[] = {
#embed "../../../skills/nuzky-edit/frame-screen.md"
};
static const uint8_t sound_design_file[] = {
#embed "../../../skills/nuzky-edit/sound-design.md"
};
static const uint8_t sponsor_segue_file[] = {
#embed "../../../skills/nuzky-edit/sponsor-segue.md"
};
static const uint8_t motion_graphics_file[] = {
#embed "../../../skills/nuzky-edit/motion-graphics.md"
};
static const uint8_t graphics_3d_file[] = {
#embed "../../../skills/nuzky-edit/graphics-3d.md"
};
static const uint8_t how_to_3d_file[] = {
#embed "../../../skills/nuzky-edit/how-to-3d.md"
};
static const uint8_t colour_fields_file[] = {
#embed "../../../skills/nuzky-edit/colour-fields.md"
};
static const uint8_t noir_file[] = {
#embed "../../../skills/nuzky-edit/noir.md"
};
static const uint8_t visual_plan_file[] = {
#embed "../../../skills/nuzky-edit/visual-plan.md"
};
static const uint8_t plugin_guide_file[] = {
#embed "../../../skills/nuzky-plugin/SKILL.md"
};
static const uint8_t thumbnail_presets_file[] = {
#embed "../../../assets/presets/thumbnails.json"
};
static const uint8_t sample_file[] = {
#embed "../../../assets/sample/manifest.json"
};
static const uint8_t sample_transcript_file[] = {
#embed "../../../assets/sample/transcript.json"
};
static const uint8_t types_file[] = {
#embed "../schemas/types.json"
};
static const uint8_t project_file[] = {
#embed "../schemas/project.json"
};

static const struct {
    const char *name;
    const uint8_t *bytes;
    size_t size;
} files[] = {
    {"guide", guide_file, sizeof guide_file},
    {"fit-length", fit_length_file, sizeof fit_length_file},
    {"asides", asides_file, sizeof asides_file},
    {"speed-through-waits", speed_through_waits_file, sizeof speed_through_waits_file},
    {"cold-open", cold_open_file, sizeof cold_open_file},
    {"punch-in", punch_in_file, sizeof punch_in_file},
    {"choosing-transitions", choosing_transitions_file, sizeof choosing_transitions_file},
    {"cuts-between-shots", cuts_between_shots_file, sizeof cuts_between_shots_file},
    {"color-match", color_match_file, sizeof color_match_file},
    {"frame-screen", frame_screen_file, sizeof frame_screen_file},
    {"sound-design", sound_design_file, sizeof sound_design_file},
    {"sponsor-segue", sponsor_segue_file, sizeof sponsor_segue_file},
    {"motion-graphics", motion_graphics_file, sizeof motion_graphics_file},
    {"graphics-3d", graphics_3d_file, sizeof graphics_3d_file},
    {"how-to-3d", how_to_3d_file, sizeof how_to_3d_file},
    {"colour-fields", colour_fields_file, sizeof colour_fields_file},
    {"noir", noir_file, sizeof noir_file},
    {"visual-plan", visual_plan_file, sizeof visual_plan_file},
    {"plugin-guide", plugin_guide_file, sizeof plugin_guide_file},
    {"thumbnail-presets", thumbnail_presets_file, sizeof thumbnail_presets_file},
    {"sample", sample_file, sizeof sample_file},
    {"sample-transcript", sample_transcript_file, sizeof sample_transcript_file},
    {"types", types_file, sizeof types_file},
    {"project", project_file, sizeof project_file},
};

int64_t nz_mcp_file_size(const uint8_t *name, size_t name_size) {
    for (size_t i = 0; i < sizeof files / sizeof *files; i++) {
        if (strlen(files[i].name) == name_size && !memcmp(files[i].name, name, name_size)) return (int64_t)files[i].size;
    }
    return -1;
}

void nz_mcp_file_read(const uint8_t *name, size_t name_size, uint8_t *out, size_t out_size) {
    for (size_t i = 0; i < sizeof files / sizeof *files; i++) {
        if (strlen(files[i].name) == name_size && !memcmp(files[i].name, name, name_size) && files[i].size == out_size) {
            memcpy(out, files[i].bytes, out_size);
        }
    }
}
