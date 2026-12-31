#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/channel_layout.h>
#include <libavutil/display.h>
#include <libavutil/hwcontext.h>
#include <libavutil/imgutils.h>
#include <libavutil/opt.h>
#include <libavutil/pixdesc.h>
#include <libswresample/swresample.h>
#include <libswscale/swscale.h>
#include <stdint.h>
#include <string.h>

typedef struct {
  int64_t start, duration;
  int32_t medium, codec, tag, disposition, width, height, format;
  int32_t matrix, primaries, transfer, range, profile;
  int32_t base_num, base_den, rate_num, rate_den, average_num, average_den;
  int32_t sample_rate, channels, extradata, turned;
  int32_t display[9];
} NzStream;

typedef struct {
  int64_t pts, best;
  uint64_t layout;
  int32_t width, height, format, matrix, primaries, transfer, range;
  int32_t samples, sample_rate, channels, key, turned;
  int32_t display[9];
} NzFrame;

typedef struct {
  int32_t kind, disposition, tiles, coded_width, coded_height, left, top, width, height, turned;
  int32_t display[9];
} NzGroup;

typedef struct {
  int64_t bit_rate, max_rate;
  int32_t buffer_size, width, height, format, base_num, base_den, rate_num, rate_den;
  int32_t matrix, primaries, transfer, range, profile, gop, b_frames, threads, thread_type, quality, global_header;
} NzVideo;

_Static_assert(AVCOL_SPC_BT709 == 1 && AVCOL_SPC_UNSPECIFIED == 2 && AVCOL_SPC_FCC == 4 && AVCOL_SPC_BT470BG == 5 &&
                   AVCOL_SPC_SMPTE170M == 6 && AVCOL_SPC_SMPTE240M == 7 && AVCOL_SPC_BT2020_NCL == 9 && AVCOL_SPC_BT2020_CL == 10,
               "nz.ff.color");
_Static_assert(AVCOL_PRI_BT709 == 1 && AVCOL_PRI_BT2020 == 9 && AVCOL_TRC_BT709 == 1 && AVCOL_TRC_SMPTE2084 == 16 &&
                   AVCOL_TRC_ARIB_STD_B67 == 18 && AVCOL_RANGE_MPEG == 1 && AVCOL_RANGE_JPEG == 2,
               "nz.ff.color");
_Static_assert(SWS_CS_ITU709 == 1 && SWS_CS_FCC == 4 && SWS_CS_ITU601 == 5 && SWS_CS_DEFAULT == 5 && SWS_CS_SMPTE240M == 7 &&
                   SWS_CS_BT2020 == 9,
               "nz.ff.space");
_Static_assert(SWS_BILINEAR == 2 && SWS_BICUBIC == 4 && SWS_POINT == 0x10 && SWS_FULL_CHR_H_INT == 0x2000 &&
                   SWS_ACCURATE_RND == 0x40000,
               "nz.ff.scale");
_Static_assert(AVMEDIA_TYPE_VIDEO == 0 && AVMEDIA_TYPE_AUDIO == 1 && AV_DISPOSITION_DEFAULT == 1 && AV_DISPOSITION_ATTACHED_PIC == 1024, "stream_of");
_Static_assert(FF_THREAD_FRAME == 1 && FF_THREAD_SLICE == 2, "threads_of");
_Static_assert(AV_PROFILE_HEVC_MAIN == 1 && AV_PROFILE_HEVC_MAIN_10 == 2, "nz.ff.profile");

__attribute__((constructor)) static void quiet(void) { av_log_set_level(AV_LOG_ERROR); }

int32_t nz_ff_eagain(void) { return AVERROR(EAGAIN); }
int32_t nz_ff_eof(void) { return AVERROR_EOF; }
int32_t nz_ff_invalid_data(void) { return AVERROR_INVALIDDATA; }
int32_t nz_ff_no_memory(void) { return AVERROR(ENOMEM); }
int32_t nz_ff_no_encoder(void) { return AVERROR_ENCODER_NOT_FOUND; }
int32_t nz_ff_no_device(void) { return AVERROR(ENODEV); }
int32_t nz_ff_invalid_argument(void) { return AVERROR(EINVAL); }
uint64_t nz_ff_error(int32_t code, uint8_t *out, size_t n) {
  av_strerror(code, (char *)out, n);
  return strnlen((char *)out, n);
}

/* `packed` is key, NUL, value, NUL and so on. */
static AVDictionary *dictionary(const uint8_t *packed, size_t n) {
  AVDictionary *d = NULL;
  const char *at = (const char *)packed, *end = at + n;
  while (at < end) {
    const char *value = at + strlen(at) + 1;
    av_dict_set(&d, at, value, 0);
    at = value + strlen(value) + 1;
  }
  return d;
}

static int32_t matrix_of(const AVPacketSideData *all, int n, int32_t *out) {
  const AVPacketSideData *d = av_packet_side_data_get(all, n, AV_PKT_DATA_DISPLAYMATRIX);
  if (!d || d->size < 36) return 0;
  memcpy(out, d->data, 36);
  return 1;
}

const char *nz_ff_demuxer(uint64_t *at) {
  void *opaque = (void *)(uintptr_t)*at;
  const AVInputFormat *f = av_demuxer_iterate(&opaque);
  *at = (uint64_t)(uintptr_t)opaque;
  return f ? f->name : NULL;
}
int32_t nz_ff_x86(void) {
#if defined(__x86_64__) || defined(_M_X64) || defined(__i386__) || defined(_M_IX86)
  return 1;
#else
  return 0;
#endif
}
AVFormatContext *nz_ff_open(const char *path, const uint8_t *options, size_t n, int32_t find_info, int32_t *code) {
  AVFormatContext *f = NULL;
  AVDictionary *o = dictionary(options, n);
  *code = avformat_open_input(&f, path, NULL, &o);
  av_dict_free(&o);
  if (*code < 0) return NULL;
  if (find_info && (*code = avformat_find_stream_info(f, NULL)) < 0) avformat_close_input(&f);
  return f;
}
void nz_ff_close(AVFormatContext *f) { avformat_close_input(&f); }
const char *nz_ff_format(AVFormatContext *f) { return f->iformat->name; }
int64_t nz_ff_duration(AVFormatContext *f) { return f->duration; }
int64_t nz_ff_start(AVFormatContext *f) { return f->start_time; }
int64_t nz_ff_no_time(void) { return AV_NOPTS_VALUE; }
uint32_t nz_ff_streams(AVFormatContext *f) { return f->nb_streams; }
uint32_t nz_ff_groups(AVFormatContext *f) { return f->nb_stream_groups; }
const AVDictionaryEntry *nz_ff_tag(AVFormatContext *f, int32_t stream, const AVDictionaryEntry *before) {
  return av_dict_iterate(stream < 0 ? f->metadata : f->streams[stream]->metadata, before);
}
uint64_t nz_ff_tag_key(const AVDictionaryEntry *e, uint8_t *out, size_t n) {
  size_t len = strlen(e->key);
  memcpy(out, e->key, len < n ? len : n);
  return len;
}
uint64_t nz_ff_tag_value(const AVDictionaryEntry *e, uint8_t *out, size_t n) {
  size_t len = strlen(e->value);
  memcpy(out, e->value, len < n ? len : n);
  return len;
}
void nz_ff_stream(AVFormatContext *f, uint32_t i, NzStream *out) {
  AVStream *s = f->streams[i];
  AVCodecParameters *p = s->codecpar;
  *out = (NzStream){
      .start = s->start_time, .duration = s->duration, .medium = p->codec_type, .codec = p->codec_id, .tag = (int32_t)p->codec_tag,
      .disposition = s->disposition, .width = p->width, .height = p->height, .format = p->format,
      .matrix = p->color_space, .primaries = p->color_primaries, .transfer = p->color_trc, .range = p->color_range,
      .profile = p->profile, .base_num = s->time_base.num, .base_den = s->time_base.den,
      .rate_num = s->r_frame_rate.num, .rate_den = s->r_frame_rate.den,
      .average_num = s->avg_frame_rate.num, .average_den = s->avg_frame_rate.den,
      .sample_rate = p->sample_rate, .channels = p->ch_layout.nb_channels, .extradata = p->extradata ? p->extradata_size : 0};
  out->turned = matrix_of(p->coded_side_data, p->nb_coded_side_data, out->display);
}
void nz_ff_stream_extradata(AVFormatContext *f, uint32_t i, uint8_t *out, size_t n) { memcpy(out, f->streams[i]->codecpar->extradata, n); }
void nz_ff_group(AVFormatContext *f, uint32_t i, NzGroup *out) {
  AVStreamGroup *g = f->stream_groups[i];
  *out = (NzGroup){.kind = g->type, .disposition = g->disposition};
  if (g->type != AV_STREAM_GROUP_PARAMS_TILE_GRID) return;
  AVStreamGroupTileGrid *t = g->params.tile_grid;
  *out = (NzGroup){.kind = g->type, .disposition = g->disposition, .tiles = (int32_t)t->nb_tiles,
                   .coded_width = t->coded_width, .coded_height = t->coded_height,
                   .left = t->horizontal_offset, .top = t->vertical_offset, .width = t->width, .height = t->height};
#if LIBAVFORMAT_VERSION_MAJOR >= 62
  out->turned = matrix_of(t->coded_side_data, t->nb_coded_side_data, out->display);
#endif
}
int32_t nz_ff_is_grid(int32_t kind) { return kind == AV_STREAM_GROUP_PARAMS_TILE_GRID; }
void nz_ff_tile(AVFormatContext *f, uint32_t group, uint32_t i, int32_t *stream, int32_t *x, int32_t *y) {
  AVStreamGroup *g = f->stream_groups[group];
  AVStreamGroupTileGrid *t = g->params.tile_grid;
  *stream = g->streams[t->offsets[i].idx]->index;
  *x = t->offsets[i].horizontal;
  *y = t->offsets[i].vertical;
}
int32_t nz_ff_best(AVFormatContext *f, int32_t medium, int32_t decodable) {
  const AVCodec *c = NULL;
  return av_find_best_stream(f, medium, -1, -1, decodable ? &c : NULL, 0);
}
int64_t nz_ff_keyframe_before(AVFormatContext *f, uint32_t stream, int64_t ts) {
  AVStream *s = f->streams[stream];
  const AVIndexEntry *e = avformat_index_get_entry(s, av_index_search_timestamp(s, ts, AVSEEK_FLAG_BACKWARD));
  return e ? e->timestamp : AV_NOPTS_VALUE;
}

int32_t nz_ff_decodes_on(int32_t codec, int32_t device) {
  const AVCodec *c = avcodec_find_decoder(codec);
  const AVCodecHWConfig *h;
  for (int i = 0; c && (h = avcodec_get_hw_config(c, i)); i++)
    if (h->device_type == device && h->methods & AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX) return 1;
  return 0;
}
int32_t nz_ff_videotoolbox(void) { return AV_HWDEVICE_TYPE_VIDEOTOOLBOX; }
int32_t nz_ff_d3d11(void) { return AV_HWDEVICE_TYPE_D3D11VA; }
AVCodecContext *nz_ff_decoder(AVFormatContext *f, uint32_t stream, int32_t threads, int32_t thread_type, int64_t max_pixels, int32_t device,
                              int32_t explode, int32_t *code) {
  AVCodecParameters *p = f->streams[stream]->codecpar;
  const AVCodec *c = avcodec_find_decoder(p->codec_id);
  if (!c) { *code = AVERROR_DECODER_NOT_FOUND; return NULL; }
  AVCodecContext *x = avcodec_alloc_context3(c);
  if (!x) { *code = AVERROR(ENOMEM); return NULL; }
  *code = avcodec_parameters_to_context(x, p);
  x->thread_count = threads;
  x->thread_type = thread_type;
  if (max_pixels >= 0) x->max_pixels = max_pixels;
  if (explode) x->err_recognition |= AV_EF_EXPLODE;
  if (*code >= 0 && device >= 0) *code = av_hwdevice_ctx_create(&x->hw_device_ctx, device, NULL, NULL, 0);
  if (*code >= 0) *code = avcodec_open2(x, c, NULL);
  if (*code < 0) avcodec_free_context(&x);
  return x;
}
void nz_ff_free_codec(AVCodecContext *x) { avcodec_free_context(&x); }
void nz_ff_decoder_facts(AVCodecContext *x, NzFrame *out) {
  *out = (NzFrame){.width = x->width, .height = x->height, .format = x->pix_fmt, .matrix = x->colorspace, .primaries = x->color_primaries,
                   .transfer = x->color_trc, .range = x->color_range};
}

void nz_ff_free_packet(AVPacket *p) { av_packet_free(&p); }
void nz_ff_packet_facts(AVPacket *p, int32_t *stream, int32_t *key, int64_t *pts, int64_t *dts, int64_t *duration, int32_t *size) {
  *stream = p->stream_index; *key = p->flags & AV_PKT_FLAG_KEY; *pts = p->pts; *dts = p->dts; *duration = p->duration;
  *size = p->data ? p->size : 0;
}
void nz_ff_packet_set_times(AVPacket *p, int64_t pts, int64_t dts, int64_t duration) { p->pts = pts; p->dts = dts; p->duration = duration; }
void nz_ff_packet_bytes(AVPacket *p, uint8_t *out, size_t n) { memcpy(out, p->data, n); }

void nz_ff_free_frame(AVFrame *f) { av_frame_free(&f); }
AVFrame *nz_ff_video_frame(int32_t format, int32_t w, int32_t h, int32_t *code) {
  AVFrame *f = av_frame_alloc();
  if (!f) { *code = AVERROR(ENOMEM); return NULL; }
  f->format = format; f->width = w; f->height = h;
  if ((*code = av_frame_get_buffer(f, 0)) < 0) av_frame_free(&f);
  return f;
}
AVFrame *nz_ff_stereo_frame(int32_t format, int32_t samples, int32_t *code) {
  AVFrame *f = av_frame_alloc();
  if (!f) { *code = AVERROR(ENOMEM); return NULL; }
  f->format = format; f->nb_samples = samples; f->sample_rate = 48000; f->ch_layout = (AVChannelLayout)AV_CHANNEL_LAYOUT_STEREO;
  if ((*code = av_frame_get_buffer(f, 0)) < 0) av_frame_free(&f);
  return f;
}
void nz_ff_frame_facts(AVFrame *f, NzFrame *out) {
  *out = (NzFrame){.pts = f->pts, .best = f->best_effort_timestamp,
                   .layout = f->ch_layout.order == AV_CHANNEL_ORDER_NATIVE ? f->ch_layout.u.mask : 0,
                   .width = f->width, .height = f->height, .format = f->format, .matrix = f->colorspace, .primaries = f->color_primaries,
                   .transfer = f->color_trc, .range = f->color_range, .samples = f->nb_samples, .sample_rate = f->sample_rate,
                   .channels = f->ch_layout.nb_channels, .key = f->flags & AV_FRAME_FLAG_KEY ? 1 : 0};
  const AVFrameSideData *d = av_frame_get_side_data(f, AV_FRAME_DATA_DISPLAYMATRIX);
  if (d && d->size >= 36) { memcpy(out->display, d->data, 36); out->turned = 1; }
}
void nz_ff_frame_set_pts(AVFrame *f, int64_t pts) { f->pts = pts; }
void nz_ff_frame_set_quality(AVFrame *f, int32_t quality) { f->quality = quality * FF_QP2LAMBDA; }
void nz_ff_frame_set_colors(AVFrame *f, int32_t matrix, int32_t primaries, int32_t transfer, int32_t range) {
  f->colorspace = matrix; f->color_primaries = primaries; f->color_trc = transfer; f->color_range = range;
}
/* The bytes a row of the plane holds, its rows and its stride. */
int32_t nz_ff_frame_plane(AVFrame *f, uint32_t plane, int32_t *row, int32_t *rows, int32_t *stride) {
  if (f->nb_samples > 0) {
    int planar = av_sample_fmt_is_planar(f->format), channels = f->ch_layout.nb_channels;
    if (plane >= (uint32_t)(planar ? channels : 1)) return 0;
    *row = *stride = f->nb_samples * av_get_bytes_per_sample(f->format) * (planar ? 1 : channels);
    *rows = 1;
    return 1;
  }
  const AVPixFmtDescriptor *d = av_pix_fmt_desc_get(f->format);
  if (!d || plane >= 4 || !f->data[plane] || (int)plane >= av_pix_fmt_count_planes(f->format)) return 0;
  *row = av_image_get_linesize(f->format, f->width, plane);
  *rows = plane == 1 || plane == 2 ? AV_CEIL_RSHIFT(f->height, d->log2_chroma_h) : f->height;
  *stride = f->linesize[plane];
  return 1;
}
void nz_ff_frame_read(AVFrame *f, uint32_t plane, int32_t row, int32_t rows, int32_t stride, uint8_t *out) {
  av_image_copy_plane(out, row, f->extended_data[plane], stride, row, rows);
}
void nz_ff_frame_write(AVFrame *f, uint32_t plane, int32_t row, int32_t rows, int32_t stride, const void *in) {
  av_image_copy_plane(f->extended_data[plane], stride, in, row, row, rows);
}
void nz_ff_frame_copy_part(AVFrame *to, const AVFrame *from, uint32_t plane, int32_t left, int32_t top, int32_t row, int32_t rows) {
  av_image_copy_plane(to->data[plane] + (ptrdiff_t)top * to->linesize[plane] + left, to->linesize[plane], from->data[plane],
                      from->linesize[plane], row, rows);
}
int32_t nz_ff_fill_black(AVFrame *f) {
  ptrdiff_t strides[4] = {f->linesize[0], f->linesize[1], f->linesize[2], f->linesize[3]};
  return av_image_fill_black(f->data, strides, f->format, f->color_range, f->width, f->height);
}
int32_t nz_ff_frame_crop(AVFrame *f, uint32_t left, uint32_t top, uint32_t right, uint32_t bottom) {
  f->crop_left = left; f->crop_top = top; f->crop_right = right; f->crop_bottom = bottom;
  return av_frame_apply_cropping(f, AV_FRAME_CROP_UNALIGNED);
}
int32_t nz_ff_frame_map(AVFrame *to, const AVFrame *from) { return av_hwframe_map(to, from, AV_HWFRAME_MAP_READ); }

int32_t nz_ff_pixel(int32_t format, int32_t *planes, uint64_t *flags, int32_t *chroma_w, int32_t *chroma_h) {
  const AVPixFmtDescriptor *d = av_pix_fmt_desc_get(format);
  if (!d) return 0;
  *planes = av_pix_fmt_count_planes(format); *flags = d->flags; *chroma_w = d->log2_chroma_w; *chroma_h = d->log2_chroma_h;
  return 1;
}
uint64_t nz_ff_flag_alpha(void) { return AV_PIX_FMT_FLAG_ALPHA; }
uint64_t nz_ff_flag_rgb(void) { return AV_PIX_FMT_FLAG_RGB | AV_PIX_FMT_FLAG_PAL; }

int32_t nz_ff_set_int(void *object, const char *name, int64_t value) { return av_opt_set_int(object, name, value, 0); }
int64_t nz_ff_get_int(void *object, const char *name) {
  int64_t value = 0;
  av_opt_get_int(object, name, 0, &value);
  return value;
}
int32_t nz_ff_scaler_init(SwsContext *s) { return sws_init_context(s, NULL, NULL); }
int32_t nz_ff_scaler_threads(const SwsContext *s) { return s->threads; }
void nz_ff_scaler_spaces(SwsContext *s, int32_t from, int32_t from_full, int32_t to, int32_t to_full) {
  int *inverse, *table, from_range, to_range, brightness, contrast, saturation;
  if (sws_getColorspaceDetails(s, &inverse, &from_range, &table, &to_range, &brightness, &contrast, &saturation) < 0) return;
  sws_setColorspaceDetails(s, sws_getCoefficients(from), from_full, sws_getCoefficients(to), to_full, brightness, contrast, saturation);
}

SwrContext *nz_ff_resampler(uint64_t mask, int32_t channels, int32_t format, int32_t rate, int32_t to_channels, int32_t to_rate, int32_t *code) {
  AVChannelLayout in = {0}, out = {0};
  if (!mask || av_channel_layout_from_mask(&in, mask) < 0) av_channel_layout_default(&in, channels);
  av_channel_layout_default(&out, to_channels);
  SwrContext *s = NULL;
  *code = swr_alloc_set_opts2(&s, &out, AV_SAMPLE_FMT_FLT, to_rate, &in, format, rate, 0, NULL);
  if (*code >= 0) *code = swr_init(s);
  if (*code < 0) swr_free(&s);
  av_channel_layout_uninit(&in);
  av_channel_layout_uninit(&out);
  return s;
}
void nz_ff_free_resampler(SwrContext *s) { swr_free(&s); }
int32_t nz_ff_resample(SwrContext *s, const AVFrame *f, float *out, int32_t samples) {
  uint8_t *planes[] = {(uint8_t *)out};
  return swr_convert(s, planes, samples, f ? (const uint8_t **)f->extended_data : NULL, f ? f->nb_samples : 0);
}

const char *nz_ff_encoder_named(const char *name) {
  const AVCodec *c = avcodec_find_encoder_by_name(name);
  return c ? c->name : NULL;
}
const char *nz_ff_encoder_of(const char *codec) {
  const AVCodecDescriptor *d = avcodec_descriptor_get_by_name(codec);
  const AVCodec *c = d ? avcodec_find_encoder(d->id) : NULL;
  return c ? c->name : NULL;
}
AVCodecContext *nz_ff_video_encoder(const char *name, const NzVideo *o, const uint8_t *private, size_t n, int32_t *code) {
  const AVCodec *c = avcodec_find_encoder_by_name(name);
  if (!c) { *code = AVERROR_ENCODER_NOT_FOUND; return NULL; }
  AVCodecContext *x = avcodec_alloc_context3(c);
  if (!x) { *code = AVERROR(ENOMEM); return NULL; }
  x->width = o->width; x->height = o->height; x->pix_fmt = o->format;
  x->time_base = (AVRational){o->base_num, o->base_den};
  x->framerate = (AVRational){o->rate_num, o->rate_den};
  x->colorspace = o->matrix; x->color_primaries = o->primaries; x->color_trc = o->transfer; x->color_range = o->range;
  if (o->bit_rate >= 0) x->bit_rate = o->bit_rate;
  if (o->max_rate >= 0) x->rc_max_rate = o->max_rate;
  if (o->buffer_size >= 0) x->rc_buffer_size = o->buffer_size;
  if (o->profile >= 0) x->profile = o->profile;
  if (o->gop >= 0) x->gop_size = o->gop;
  if (o->b_frames >= 0) x->max_b_frames = o->b_frames;
  if (o->threads >= 0) { x->thread_count = o->threads; x->thread_type = o->thread_type; }
  if (o->quality >= 0) { x->flags = AV_CODEC_FLAG_QSCALE; x->global_quality = o->quality * FF_QP2LAMBDA; }
  if (o->global_header) x->flags = AV_CODEC_FLAG_GLOBAL_HEADER;
  AVDictionary *d = dictionary(private, n);
  *code = avcodec_open2(x, c, &d);
  av_dict_free(&d);
  if (*code < 0) avcodec_free_context(&x);
  return x;
}
AVCodecContext *nz_ff_sound_encoder(const char *name, int32_t format, int64_t bit_rate, int32_t raw_bits, int32_t global_header, int32_t *code) {
  const AVCodec *c = avcodec_find_encoder_by_name(name);
  if (!c) { *code = AVERROR_ENCODER_NOT_FOUND; return NULL; }
  AVCodecContext *x = avcodec_alloc_context3(c);
  if (!x) { *code = AVERROR(ENOMEM); return NULL; }
  x->sample_rate = 48000; x->ch_layout = (AVChannelLayout)AV_CHANNEL_LAYOUT_STEREO; x->sample_fmt = format; x->time_base = (AVRational){1, 48000};
  if (bit_rate >= 0) x->bit_rate = bit_rate;
  if (raw_bits >= 0) x->bits_per_raw_sample = raw_bits;
  if (global_header) x->flags = AV_CODEC_FLAG_GLOBAL_HEADER;
  if ((*code = avcodec_open2(x, c, NULL)) < 0) avcodec_free_context(&x);
  return x;
}
int32_t nz_ff_frame_size(AVCodecContext *x) { return x->frame_size; }
AVCodecParameters *nz_ff_parameters(AVCodecContext *x, int32_t *code) {
  AVCodecParameters *p = avcodec_parameters_alloc();
  if (!p) { *code = AVERROR(ENOMEM); return NULL; }
  if ((*code = avcodec_parameters_from_context(p, x)) < 0) avcodec_parameters_free(&p);
  return p;
}
void nz_ff_free_parameters(AVCodecParameters *p) { avcodec_parameters_free(&p); }
int32_t nz_ff_extradata_size(AVCodecParameters *p) { return p->extradata ? p->extradata_size : 0; }
void nz_ff_extradata(AVCodecParameters *p, uint8_t *out, size_t n) { memcpy(out, p->extradata, n); }

AVFormatContext *nz_ff_create(const char *path, const char *muxer, int32_t *code) {
  AVFormatContext *f = NULL;
  if ((*code = avformat_alloc_output_context2(&f, NULL, muxer, path)) < 0) return NULL;
  if ((*code = avio_open(&f->pb, path, AVIO_FLAG_WRITE)) < 0) { avformat_free_context(f); return NULL; }
  return f;
}
int32_t nz_ff_wants_global_header(AVFormatContext *f) { return f->oformat->flags & AVFMT_GLOBALHEADER ? 1 : 0; }
int32_t nz_ff_add_stream(AVFormatContext *f, const AVCodecParameters *p, int32_t base_num, int32_t base_den, uint32_t tag, int32_t set_tag) {
  AVStream *s = avformat_new_stream(f, NULL);
  if (!s) return AVERROR(ENOMEM);
  int code = avcodec_parameters_copy(s->codecpar, p);
  if (code < 0) return code;
  if (set_tag) s->codecpar->codec_tag = tag;
  s->time_base = (AVRational){base_num, base_den};
  return s->index;
}
int32_t nz_ff_add_copied(AVFormatContext *f, AVFormatContext *from, uint32_t stream) {
  AVRational base = from->streams[stream]->time_base;
  return nz_ff_add_stream(f, from->streams[stream]->codecpar, base.num, base.den, 0, 1);
}
int32_t nz_ff_header(AVFormatContext *f, const uint8_t *options, size_t n) {
  AVDictionary *d = dictionary(options, n);
  int code = avformat_write_header(f, &d);
  av_dict_free(&d);
  return code;
}
void nz_ff_time_base(AVFormatContext *f, uint32_t stream, int32_t *num, int32_t *den) {
  *num = f->streams[stream]->time_base.num;
  *den = f->streams[stream]->time_base.den;
}
int32_t nz_ff_write(AVFormatContext *f, AVPacket *p, uint32_t stream, int32_t from_num, int32_t from_den, int32_t interleaved) {
  p->stream_index = (int)stream;
  p->pos = -1;
  av_packet_rescale_ts(p, (AVRational){from_num, from_den}, f->streams[stream]->time_base);
  return interleaved ? av_interleaved_write_frame(f, p) : av_write_frame(f, p);
}
int32_t nz_ff_close_output(AVFormatContext *f) {
  int code = avio_closep(&f->pb);
  avformat_free_context(f);
  return code;
}
int64_t nz_ff_rescale(int64_t value, int32_t from_num, int32_t from_den, int32_t to_num, int32_t to_den, int32_t down) {
  return av_rescale_q_rnd(value, (AVRational){from_num, from_den}, (AVRational){to_num, to_den}, down ? AV_ROUND_DOWN : AV_ROUND_NEAR_INF);
}
