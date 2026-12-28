#include <stddef.h>
#include <stdint.h>
#include <string.h>

static const uint8_t sounds_json[] = {
#embed "../../../assets/sounds/manifest.json"
};
static const uint8_t stickers_json[] = {
#embed "../../../assets/stickers/catalog.json"
};
static const uint8_t stickers_pack[] = {
#embed "../../../assets/stickers/art.pack"
};
static const uint8_t quick_cuts_jpg[] = {
#embed "../../../assets/templates/quick-cuts.jpg"
};
static const uint8_t before_and_after_jpg[] = {
#embed "../../../assets/templates/before-and-after.jpg"
};
static const uint8_t three_tips_jpg[] = {
#embed "../../../assets/templates/three-tips.jpg"
};
static const uint8_t whoosh_ogg[] = {
#embed "../../../assets/sounds/whoosh.ogg"
};
static const uint8_t swoosh_ogg[] = {
#embed "../../../assets/sounds/swoosh.ogg"
};
static const uint8_t swish_short_ogg[] = {
#embed "../../../assets/sounds/swish-short.ogg"
};
static const uint8_t swish_tiny_ogg[] = {
#embed "../../../assets/sounds/swish-tiny.ogg"
};
static const uint8_t swish_tiny_2_ogg[] = {
#embed "../../../assets/sounds/swish-tiny-2.ogg"
};
static const uint8_t riser_retro_ogg[] = {
#embed "../../../assets/sounds/riser-retro.ogg"
};
static const uint8_t phaser_sweep_ogg[] = {
#embed "../../../assets/sounds/phaser-sweep.ogg"
};
static const uint8_t swipe_in_ogg[] = {
#embed "../../../assets/sounds/swipe-in.ogg"
};
static const uint8_t swipe_out_ogg[] = {
#embed "../../../assets/sounds/swipe-out.ogg"
};
static const uint8_t glitch_ogg[] = {
#embed "../../../assets/sounds/glitch.ogg"
};
static const uint8_t glitch_2_ogg[] = {
#embed "../../../assets/sounds/glitch-2.ogg"
};
static const uint8_t bubble_pop_ogg[] = {
#embed "../../../assets/sounds/bubble-pop.ogg"
};
static const uint8_t click_ogg[] = {
#embed "../../../assets/sounds/click.ogg"
};
static const uint8_t click_sharp_ogg[] = {
#embed "../../../assets/sounds/click-sharp.ogg"
};
static const uint8_t tap_ogg[] = {
#embed "../../../assets/sounds/tap.ogg"
};
static const uint8_t wood_tap_ogg[] = {
#embed "../../../assets/sounds/wood-tap.ogg"
};
static const uint8_t key_press_ogg[] = {
#embed "../../../assets/sounds/key-press.ogg"
};
static const uint8_t ding_ogg[] = {
#embed "../../../assets/sounds/ding.ogg"
};
static const uint8_t bell_ogg[] = {
#embed "../../../assets/sounds/bell.ogg"
};
static const uint8_t bell_long_ogg[] = {
#embed "../../../assets/sounds/bell-long.ogg"
};
static const uint8_t notification_ogg[] = {
#embed "../../../assets/sounds/notification.ogg"
};
static const uint8_t success_ogg[] = {
#embed "../../../assets/sounds/success.ogg"
};
static const uint8_t success_chime_ogg[] = {
#embed "../../../assets/sounds/success-chime.ogg"
};
static const uint8_t error_ogg[] = {
#embed "../../../assets/sounds/error.ogg"
};
static const uint8_t boom_ogg[] = {
#embed "../../../assets/sounds/boom.ogg"
};
static const uint8_t punch_ogg[] = {
#embed "../../../assets/sounds/punch.ogg"
};
static const uint8_t soft_hit_ogg[] = {
#embed "../../../assets/sounds/soft-hit.ogg"
};
static const uint8_t metal_hit_ogg[] = {
#embed "../../../assets/sounds/metal-hit.ogg"
};
static const uint8_t crunch_ogg[] = {
#embed "../../../assets/sounds/crunch.ogg"
};
static const uint8_t rimshot_ogg[] = {
#embed "../../../assets/sounds/rimshot.ogg"
};
static const uint8_t boing_ogg[] = {
#embed "../../../assets/sounds/boing.ogg"
};
static const uint8_t slime_ogg[] = {
#embed "../../../assets/sounds/slime.ogg"
};
static const uint8_t power_up_ogg[] = {
#embed "../../../assets/sounds/power-up.ogg"
};
static const uint8_t record_scratch_ogg[] = {
#embed "../../../assets/sounds/record-scratch.ogg"
};
static const uint8_t sparkle_ogg[] = {
#embed "../../../assets/sounds/sparkle.ogg"
};
static const uint8_t laugh_ogg[] = {
#embed "../../../assets/sounds/laugh.ogg"
};
static const uint8_t applause_ogg[] = {
#embed "../../../assets/sounds/applause.ogg"
};
static const uint8_t camera_shutter_ogg[] = {
#embed "../../../assets/sounds/camera-shutter.ogg"
};
static const uint8_t cash_register_ogg[] = {
#embed "../../../assets/sounds/cash-register.ogg"
};
static const uint8_t coins_ogg[] = {
#embed "../../../assets/sounds/coins.ogg"
};
static const uint8_t typing_ogg[] = {
#embed "../../../assets/sounds/typing.ogg"
};
static const uint8_t typing_steady_ogg[] = {
#embed "../../../assets/sounds/typing-steady.ogg"
};
static const uint8_t heartbeat_ogg[] = {
#embed "../../../assets/sounds/heartbeat.ogg"
};
static const uint8_t scissors_snip_ogg[] = {
#embed "../../../assets/sounds/scissors-snip.ogg"
};
static const uint8_t scissors_snip_2_ogg[] = {
#embed "../../../assets/sounds/scissors-snip-2.ogg"
};
static const uint8_t scissors_snip_3_ogg[] = {
#embed "../../../assets/sounds/scissors-snip-3.ogg"
};
static const uint8_t dancing_ogg[] = {
#embed "../../../assets/sounds/dancing.ogg"
};
static const uint8_t into_the_mist_ogg[] = {
#embed "../../../assets/sounds/into-the-mist.ogg"
};
static const uint8_t walking_away_ogg[] = {
#embed "../../../assets/sounds/walking-away.ogg"
};
static const uint8_t bouncing_ogg[] = {
#embed "../../../assets/sounds/bouncing.ogg"
};
static const uint8_t dangerous_voyage_ogg[] = {
#embed "../../../assets/sounds/dangerous-voyage.ogg"
};

static const struct {
    const char *name;
    const uint8_t *bytes;
    size_t size;
} files[] = {
    {"sounds.json", sounds_json, sizeof sounds_json},
    {"stickers.json", stickers_json, sizeof stickers_json},
    {"stickers.pack", stickers_pack, sizeof stickers_pack},
    {"quick-cuts.jpg", quick_cuts_jpg, sizeof quick_cuts_jpg},
    {"before-and-after.jpg", before_and_after_jpg, sizeof before_and_after_jpg},
    {"three-tips.jpg", three_tips_jpg, sizeof three_tips_jpg},
    {"whoosh.ogg", whoosh_ogg, sizeof whoosh_ogg},
    {"swoosh.ogg", swoosh_ogg, sizeof swoosh_ogg},
    {"swish-short.ogg", swish_short_ogg, sizeof swish_short_ogg},
    {"swish-tiny.ogg", swish_tiny_ogg, sizeof swish_tiny_ogg},
    {"swish-tiny-2.ogg", swish_tiny_2_ogg, sizeof swish_tiny_2_ogg},
    {"riser-retro.ogg", riser_retro_ogg, sizeof riser_retro_ogg},
    {"phaser-sweep.ogg", phaser_sweep_ogg, sizeof phaser_sweep_ogg},
    {"swipe-in.ogg", swipe_in_ogg, sizeof swipe_in_ogg},
    {"swipe-out.ogg", swipe_out_ogg, sizeof swipe_out_ogg},
    {"glitch.ogg", glitch_ogg, sizeof glitch_ogg},
    {"glitch-2.ogg", glitch_2_ogg, sizeof glitch_2_ogg},
    {"bubble-pop.ogg", bubble_pop_ogg, sizeof bubble_pop_ogg},
    {"click.ogg", click_ogg, sizeof click_ogg},
    {"click-sharp.ogg", click_sharp_ogg, sizeof click_sharp_ogg},
    {"tap.ogg", tap_ogg, sizeof tap_ogg},
    {"wood-tap.ogg", wood_tap_ogg, sizeof wood_tap_ogg},
    {"key-press.ogg", key_press_ogg, sizeof key_press_ogg},
    {"ding.ogg", ding_ogg, sizeof ding_ogg},
    {"bell.ogg", bell_ogg, sizeof bell_ogg},
    {"bell-long.ogg", bell_long_ogg, sizeof bell_long_ogg},
    {"notification.ogg", notification_ogg, sizeof notification_ogg},
    {"success.ogg", success_ogg, sizeof success_ogg},
    {"success-chime.ogg", success_chime_ogg, sizeof success_chime_ogg},
    {"error.ogg", error_ogg, sizeof error_ogg},
    {"boom.ogg", boom_ogg, sizeof boom_ogg},
    {"punch.ogg", punch_ogg, sizeof punch_ogg},
    {"soft-hit.ogg", soft_hit_ogg, sizeof soft_hit_ogg},
    {"metal-hit.ogg", metal_hit_ogg, sizeof metal_hit_ogg},
    {"crunch.ogg", crunch_ogg, sizeof crunch_ogg},
    {"rimshot.ogg", rimshot_ogg, sizeof rimshot_ogg},
    {"boing.ogg", boing_ogg, sizeof boing_ogg},
    {"slime.ogg", slime_ogg, sizeof slime_ogg},
    {"power-up.ogg", power_up_ogg, sizeof power_up_ogg},
    {"record-scratch.ogg", record_scratch_ogg, sizeof record_scratch_ogg},
    {"sparkle.ogg", sparkle_ogg, sizeof sparkle_ogg},
    {"laugh.ogg", laugh_ogg, sizeof laugh_ogg},
    {"applause.ogg", applause_ogg, sizeof applause_ogg},
    {"camera-shutter.ogg", camera_shutter_ogg, sizeof camera_shutter_ogg},
    {"cash-register.ogg", cash_register_ogg, sizeof cash_register_ogg},
    {"coins.ogg", coins_ogg, sizeof coins_ogg},
    {"typing.ogg", typing_ogg, sizeof typing_ogg},
    {"typing-steady.ogg", typing_steady_ogg, sizeof typing_steady_ogg},
    {"heartbeat.ogg", heartbeat_ogg, sizeof heartbeat_ogg},
    {"scissors-snip.ogg", scissors_snip_ogg, sizeof scissors_snip_ogg},
    {"scissors-snip-2.ogg", scissors_snip_2_ogg, sizeof scissors_snip_2_ogg},
    {"scissors-snip-3.ogg", scissors_snip_3_ogg, sizeof scissors_snip_3_ogg},
    {"dancing.ogg", dancing_ogg, sizeof dancing_ogg},
    {"into-the-mist.ogg", into_the_mist_ogg, sizeof into_the_mist_ogg},
    {"walking-away.ogg", walking_away_ogg, sizeof walking_away_ogg},
    {"bouncing.ogg", bouncing_ogg, sizeof bouncing_ogg},
    {"dangerous-voyage.ogg", dangerous_voyage_ogg, sizeof dangerous_voyage_ogg},
};

int64_t nz_mcp_library_size(const uint8_t *name, size_t name_size) {
    for (size_t i = 0; i < sizeof files / sizeof *files; i++) {
        if (strlen(files[i].name) == name_size && !memcmp(files[i].name, name, name_size)) return (int64_t)files[i].size;
    }
    return -1;
}

void nz_mcp_library_read(const uint8_t *name, size_t name_size, uint64_t from, uint8_t *out, size_t out_size) {
    for (size_t i = 0; i < sizeof files / sizeof *files; i++) {
        if (strlen(files[i].name) != name_size || memcmp(files[i].name, name, name_size)) continue;
        if (from <= files[i].size && out_size <= files[i].size - from) memcpy(out, files[i].bytes + from, out_size);
    }
}
