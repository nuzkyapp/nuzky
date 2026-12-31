#include <math.h>

/// The sine and the cosine of one angle as a compiler asks the system for them together, which on a Mac rounds the last bit
/// otherwise than `sinf` and `cosf`.
void nz_vision_sin_cos(float x, float *out) {
#ifdef __APPLE__
  __sincosf(x, &out[0], &out[1]);
#else
  out[0] = sinf(x);
  out[1] = cosf(x);
#endif
}
