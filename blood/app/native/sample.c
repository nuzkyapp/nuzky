#include <stddef.h>
#include <stdint.h>
#include <string.h>

static const uint8_t video[] = {
#embed "../../../assets/sample/spotlight-effect.mp4"
};

uint64_t nz_app_sample_video(uint8_t *out, size_t cap) {
  if (cap >= sizeof video) memcpy(out, video, sizeof video);
  return sizeof video;
}
