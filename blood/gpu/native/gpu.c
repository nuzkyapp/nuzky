#include <webgpu/webgpu.h>
#include <webgpu/wgpu.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

typedef struct {
  WGPUInstance instance;
  size_t count;
  WGPUAdapter *adapters;
  WGPUAdapterInfo *infos;
} NzAdapters;

/* What the callbacks say, which come on any thread, the one of a loss more than once and perhaps after the device is let go.
   So this is never freed, only what it holds. */
typedef struct {
  pthread_mutex_t lock;
  int closed, lost_reason;
  char *errors, *lost;
  size_t errors_len, lost_len;
} NzNews;

typedef struct {
  WGPUDevice device;
  WGPUQueue queue;
  NzNews *news;
} NzGpu;

/* Whether a buffer is mapped. The reader and the callback each hold it once. */
typedef struct {
  _Atomic int held, state;
} NzMap;

typedef struct {
  uint32_t binding, kind;
  uint64_t raw;
} NzBinding;

typedef struct {
  uint32_t kind, dimension, flag;
} NzEntry;

typedef struct {
  uint64_t stride;
  uint32_t per_instance, first, count;
} NzVertices;

typedef struct {
  uint64_t offset;
  uint32_t location, floats;
} NzAttribute;

typedef struct {
  uint32_t format, blend, strip, samples, depth, depth_write;
  int32_t constant_bias;
  float slope_bias;
} NzPipeline;

typedef struct {
  float color[4], depth;
  uint32_t clear_color, clear_depth;
} NzAttach;

_Static_assert(WGPUTextureFormat_RGBA8Unorm == 0x16 && WGPUTextureFormat_RGBA16Float == 0x28 && WGPUTextureFormat_RGBA32Float == 0x29 &&
                   WGPUTextureFormat_R32Float == 0x0E && WGPUTextureFormat_Depth32Float == 0x30,
               "Format.number");
_Static_assert(WGPUTextureViewDimension_1D == 1 && WGPUTextureViewDimension_2D == 2 && WGPUTextureViewDimension_2DArray == 3 &&
                   WGPUTextureViewDimension_3D == 6 && WGPUTextureDimension_1D == 1 && WGPUTextureDimension_2D == 2 && WGPUTextureDimension_3D == 3,
               "Dimension.number");
_Static_assert(WGPUAdapterType_DiscreteGPU == 1 && WGPUAdapterType_IntegratedGPU == 2 && WGPUAdapterType_CPU == 3 && WGPUAdapterType_Unknown == 4,
               "kind_of");
_Static_assert(WGPUBackendType_D3D12 == 4 && WGPUBackendType_Metal == 5 && WGPUBackendType_Vulkan == 6 && WGPUBackendType_OpenGL == 7 &&
                   WGPUBackendType_OpenGLES == 8,
               "backend_name");
_Static_assert(WGPUVertexFormat_Float32x4 == WGPUVertexFormat_Float32 + 3, "NzAttribute.floats");

static WGPUStringView text(const uint8_t *s, size_t n) { return (WGPUStringView){(const char *)s, n}; }
static size_t length(WGPUStringView m) { return !m.data ? 0 : m.length == WGPU_STRLEN ? strlen(m.data) : m.length; }
static uint64_t copy_out(WGPUStringView m, uint8_t *out, size_t n) {
  size_t len = length(m) < n ? length(m) : n;
  if (len) memcpy(out, m.data, len);
  return len;
}
static void append(NzNews *w, WGPUStringView m) {
  size_t n = length(m), gap = w->errors_len ? 2 : 0;
  if (w->errors_len + gap + n > 8192) return;
  char *grown = realloc(w->errors, w->errors_len + gap + n + 1);
  if (!grown) return;
  if (gap) memcpy(grown + w->errors_len, "; ", 2);
  if (n) memcpy(grown + w->errors_len + gap, m.data, n);
  w->errors = grown;
  w->errors_len += gap + n;
}
static void on_error(WGPUDevice const *d, WGPUErrorType t, WGPUStringView m, void *news, void *none) {
  NzNews *w = news;
  pthread_mutex_lock(&w->lock);
  if (!w->closed) append(w, t == WGPUErrorType_OutOfMemory ? (WGPUStringView){"Out of Memory", 13} : m);
  pthread_mutex_unlock(&w->lock);
}
static void on_lost(WGPUDevice const *d, WGPUDeviceLostReason reason, WGPUStringView m, void *news, void *none) {
  NzNews *w = news;
  pthread_mutex_lock(&w->lock);
  if (!w->closed && !w->lost_reason) {
    w->lost_reason = reason;
    w->lost = malloc(length(m) + 1);
    w->lost_len = w->lost ? copy_out(m, (uint8_t *)w->lost, length(m)) : 0;
  }
  pthread_mutex_unlock(&w->lock);
}

uint32_t nz_gpu_backends(void) {
#if defined(__APPLE__)
  return WGPUInstanceBackend_Metal;
#elif defined(_WIN32)
  return WGPUInstanceBackend_DX12 | WGPUInstanceBackend_Vulkan | WGPUInstanceBackend_GL;
#else
  return WGPUInstanceBackend_Vulkan | WGPUInstanceBackend_GL;
#endif
}
uint32_t nz_gpu_backend(uint32_t which) {
  const uint64_t all[] = {WGPUInstanceBackend_Vulkan, WGPUInstanceBackend_DX12, WGPUInstanceBackend_Metal, WGPUInstanceBackend_GL};
  return which < 4 ? (uint32_t)all[which] : 0;
}
NzAdapters *nz_gpu_adapters(uint32_t backends) {
  NzAdapters *a = calloc(1, sizeof *a);
  /* Without names for its objects: Vulkan loaders before 1.4.345 look a device up for each without a lock. */
  WGPUInstanceExtras extras = {.chain = {.sType = (WGPUSType)WGPUSType_InstanceExtras}, .backends = backends, .flags = WGPUInstanceFlag_WithEnv};
  a->instance = wgpuCreateInstance(&(WGPUInstanceDescriptor){.nextInChain = &extras.chain});
  if (!a->instance) return a;
  a->count = wgpuInstanceEnumerateAdapters(a->instance, NULL, NULL);
  a->adapters = calloc(a->count + 1, sizeof *a->adapters);
  a->infos = calloc(a->count + 1, sizeof *a->infos);
  a->count = wgpuInstanceEnumerateAdapters(a->instance, NULL, a->adapters);
  for (size_t i = 0; i < a->count; i++) wgpuAdapterGetInfo(a->adapters[i], &a->infos[i]);
  return a;
}
uint64_t nz_gpu_adapters_count(NzAdapters *a) { return a->count; }
void nz_gpu_adapter_kind(NzAdapters *a, uint64_t i, uint32_t *kind, uint32_t *backend) {
  *kind = a->infos[i].adapterType;
  *backend = a->infos[i].backendType;
}
uint64_t nz_gpu_adapter_name(NzAdapters *a, uint64_t i, uint8_t *out, size_t n) { return copy_out(a->infos[i].device, out, n); }
uint64_t nz_gpu_adapter_vendor(NzAdapters *a, uint64_t i, uint8_t *out, size_t n) { return copy_out(a->infos[i].vendor, out, n); }
uint64_t nz_gpu_adapter_description(NzAdapters *a, uint64_t i, uint8_t *out, size_t n) { return copy_out(a->infos[i].description, out, n); }
void nz_gpu_adapters_free(NzAdapters *a) {
  for (size_t i = 0; i < a->count; i++) { wgpuAdapterInfoFreeMembers(a->infos[i]); wgpuAdapterRelease(a->adapters[i]); }
  if (a->instance) wgpuInstanceRelease(a->instance);
  free(a->adapters); free(a->infos); free(a);
}
static void on_adapter(WGPURequestAdapterStatus s, WGPUAdapter a, WGPUStringView m, void *to, void *none) { *(WGPUAdapter *)to = a; }
/* The name of the adapter wgpu itself takes for speed. */
uint64_t nz_gpu_preferred(NzAdapters *a, uint8_t *out, size_t n) {
  WGPUAdapter chosen = NULL;
  wgpuInstanceRequestAdapter(a->instance, &(WGPURequestAdapterOptions){.powerPreference = WGPUPowerPreference_HighPerformance},
                             (WGPURequestAdapterCallbackInfo){.mode = WGPUCallbackMode_AllowSpontaneous, .callback = on_adapter, .userdata1 = &chosen});
  if (!chosen) return 0;
  WGPUAdapterInfo info = {0};
  wgpuAdapterGetInfo(chosen, &info);
  uint64_t len = copy_out(info.device, out, n);
  wgpuAdapterInfoFreeMembers(info);
  wgpuAdapterRelease(chosen);
  return len;
}

typedef struct { WGPUDevice device; uint8_t *why; size_t room, len; } Request;
static void on_device(WGPURequestDeviceStatus s, WGPUDevice d, WGPUStringView m, void *request, void *none) {
  Request *r = request;
  if (s == WGPURequestDeviceStatus_Success) r->device = d; else r->len = copy_out(m, r->why, r->room);
}
/* wgpu's default limits, lowered to those of an adapter that has less. */
static WGPULimits limits_for(WGPUAdapter a) {
  WGPULimits want = WGPU_LIMITS_INIT, have = WGPU_LIMITS_INIT;
  wgpuAdapterGetLimits(a, &have);
#define MOST(field, usual) if (have.field < (usual)) want.field = have.field
#define LEAST(field, usual) if (have.field > (usual)) want.field = have.field
  MOST(maxTextureDimension1D, 8192); MOST(maxTextureDimension2D, 8192); MOST(maxTextureDimension3D, 2048); MOST(maxTextureArrayLayers, 256);
  MOST(maxBindGroups, 4); MOST(maxBindingsPerBindGroup, 1000); MOST(maxDynamicUniformBuffersPerPipelineLayout, 8);
  MOST(maxDynamicStorageBuffersPerPipelineLayout, 4); MOST(maxSampledTexturesPerShaderStage, 16); MOST(maxSamplersPerShaderStage, 16);
  MOST(maxStorageBuffersPerShaderStage, 8); MOST(maxStorageTexturesPerShaderStage, 4); MOST(maxUniformBuffersPerShaderStage, 12);
  MOST(maxUniformBufferBindingSize, 64u << 10); MOST(maxStorageBufferBindingSize, 128u << 20); MOST(maxVertexBuffers, 8);
  MOST(maxBufferSize, 256u << 20); MOST(maxVertexAttributes, 16); MOST(maxVertexBufferArrayStride, 2048); MOST(maxInterStageShaderVariables, 16);
  LEAST(minUniformBufferOffsetAlignment, 256); LEAST(minStorageBufferOffsetAlignment, 256);
  MOST(maxColorAttachments, 8); MOST(maxColorAttachmentBytesPerSample, 32); MOST(maxComputeWorkgroupStorageSize, 16384);
  MOST(maxComputeInvocationsPerWorkgroup, 256); MOST(maxComputeWorkgroupSizeX, 256); MOST(maxComputeWorkgroupSizeY, 256);
  MOST(maxComputeWorkgroupSizeZ, 64); MOST(maxComputeWorkgroupsPerDimension, 65535);
#undef MOST
#undef LEAST
  return want;
}
static void silence(NzNews *w) {
  pthread_mutex_lock(&w->lock);
  w->closed = 1;
  free(w->errors);
  free(w->lost);
  w->errors = w->lost = NULL;
  w->errors_len = w->lost_len = 0;
  pthread_mutex_unlock(&w->lock);
}
NzGpu *nz_gpu_open(NzAdapters *a, uint64_t i, uint8_t *why, size_t n, uint64_t *why_len) {
  NzNews *w = calloc(1, sizeof *w);
  NzGpu *g = calloc(1, sizeof *g);
  pthread_mutex_init(&w->lock, NULL);
  WGPULimits limits = limits_for(a->adapters[i]);
  WGPUDeviceDescriptor d = WGPU_DEVICE_DESCRIPTOR_INIT;
  d.label = (WGPUStringView){"nuzky", 5};
  d.requiredLimits = &limits;
  d.uncapturedErrorCallbackInfo = (WGPUUncapturedErrorCallbackInfo){.callback = on_error, .userdata1 = w};
  d.deviceLostCallbackInfo = (WGPUDeviceLostCallbackInfo){.mode = WGPUCallbackMode_AllowSpontaneous, .callback = on_lost, .userdata1 = w};
  Request r = {.why = why, .room = n};
  wgpuAdapterRequestDevice(a->adapters[i], &d,
                           (WGPURequestDeviceCallbackInfo){.mode = WGPUCallbackMode_AllowSpontaneous, .callback = on_device, .userdata1 = &r});
  *why_len = r.len;
  if (!r.device) { silence(w); free(g); return NULL; }
  *g = (NzGpu){.device = r.device, .queue = wgpuDeviceGetQueue(r.device), .news = w};
  return g;
}
void nz_gpu_close(NzGpu *g) {
  wgpuQueueRelease(g->queue);
  wgpuDeviceRelease(g->device);
  silence(g->news);
  free(g);
}
void nz_gpu_destroy(NzGpu *g) { wgpuDeviceDestroy(g->device); }
uint32_t nz_gpu_max_side(NzGpu *g) {
  WGPULimits l = WGPU_LIMITS_INIT;
  wgpuDeviceGetLimits(g->device, &l);
  return l.maxTextureDimension2D;
}
/* Takes the errors since the last call. */
uint64_t nz_gpu_errors(NzGpu *g, uint8_t *out, size_t n) {
  pthread_mutex_lock(&g->news->lock);
  uint64_t len = copy_out((WGPUStringView){g->news->errors, g->news->errors_len}, out, n);
  g->news->errors_len = 0;
  pthread_mutex_unlock(&g->news->lock);
  return len;
}
/* wgpu-native tells of a loss only once an encoder is made; a poll or another object does not bring it out. */
int32_t nz_gpu_lost(NzGpu *g, uint8_t *out, size_t n, uint64_t *len) {
  wgpuDevicePoll(g->device, 0, NULL);
  wgpuCommandEncoderRelease(wgpuDeviceCreateCommandEncoder(g->device, NULL));
  pthread_mutex_lock(&g->news->lock);
  int reason = g->news->lost_reason;
  *len = copy_out((WGPUStringView){g->news->lost, g->news->lost_len}, out, n);
  pthread_mutex_unlock(&g->news->lock);
  return reason;
}

WGPUBindGroupLayout nz_gpu_layout(NzGpu *g, const NzEntry *entries, size_t n) {
  WGPUBindGroupLayoutEntry e[16] = {0};
  if (n > 16) n = 16;
  for (size_t i = 0; i < n; i++) {
    const NzEntry *from = &entries[i];
    e[i].binding = (uint32_t)i;
    e[i].visibility = WGPUShaderStage_Fragment;
    switch (from->kind) {
    case 0: e[i].visibility |= WGPUShaderStage_Vertex; e[i].buffer.type = WGPUBufferBindingType_Uniform; break;
    case 1:
      e[i].texture.sampleType = from->flag ? WGPUTextureSampleType_Float : WGPUTextureSampleType_UnfilterableFloat;
      e[i].texture.viewDimension = from->dimension;
      break;
    case 2:
      e[i].texture.sampleType = WGPUTextureSampleType_Depth;
      e[i].texture.viewDimension = from->dimension;
      e[i].texture.multisampled = from->flag;
      break;
    case 3: e[i].sampler.type = WGPUSamplerBindingType_Filtering; break;
    default: e[i].sampler.type = WGPUSamplerBindingType_Comparison;
    }
  }
  return wgpuDeviceCreateBindGroupLayout(g->device, &(WGPUBindGroupLayoutDescriptor){.entryCount = n, .entries = e});
}

typedef struct { uint8_t *why; size_t room, len; int answers; } Scope;
static void on_scope(WGPUPopErrorScopeStatus s, WGPUErrorType t, WGPUStringView m, void *scope, void *none) {
  Scope *to = scope;
  to->answers++;
  if (t == WGPUErrorType_NoError || to->len) return;
  to->len = copy_out(t == WGPUErrorType_OutOfMemory ? (WGPUStringView){"Out of Memory", 13} : m, to->why, to->room);
}
WGPURenderPipeline nz_gpu_pipeline(NzGpu *g, const WGPUBindGroupLayout *layouts, size_t layouts_n, const uint8_t *wgsl, size_t wgsl_n,
                                   const uint8_t *vs, size_t vs_n, const uint8_t *fs, size_t fs_n, const NzPipeline *o,
                                   const NzVertices *vertices, size_t vertices_n, const NzAttribute *attributes, size_t attributes_n,
                                   uint8_t *why, size_t why_n, uint64_t *why_len) {
  WGPUVertexBufferLayout buffers[4] = {0};
  WGPUVertexAttribute all[32] = {0};
  if (vertices_n > 4) vertices_n = 4;
  if (attributes_n > 32) attributes_n = 32;
  for (size_t i = 0; i < attributes_n; i++)
    all[i] = (WGPUVertexAttribute){.format = WGPUVertexFormat_Float32 + attributes[i].floats - 1, .offset = attributes[i].offset, .shaderLocation = attributes[i].location};
  for (size_t i = 0; i < vertices_n; i++)
    buffers[i] = (WGPUVertexBufferLayout){.stepMode = vertices[i].per_instance ? WGPUVertexStepMode_Instance : WGPUVertexStepMode_Vertex,
                                          .arrayStride = vertices[i].stride, .attributeCount = vertices[i].count, .attributes = all + vertices[i].first};
  /* wgpu-native has no scope for internal errors, so what comes outside the two scopes meanwhile is taken for one. */
  pthread_mutex_lock(&g->news->lock);
  size_t before = g->news->errors_len;
  pthread_mutex_unlock(&g->news->lock);
  wgpuDevicePushErrorScope(g->device, WGPUErrorFilter_OutOfMemory);
  wgpuDevicePushErrorScope(g->device, WGPUErrorFilter_Validation);
  WGPUShaderSourceWGSL source = {.chain = {.sType = WGPUSType_ShaderSourceWGSL}, .code = text(wgsl, wgsl_n)};
  WGPUShaderModule module = wgpuDeviceCreateShaderModule(g->device, &(WGPUShaderModuleDescriptor){.nextInChain = &source.chain});
  WGPUPipelineLayout layout = wgpuDeviceCreatePipelineLayout(g->device, &(WGPUPipelineLayoutDescriptor){.bindGroupLayoutCount = layouts_n, .bindGroupLayouts = layouts});
  const WGPUBlendComponent parts[] = {{WGPUBlendOperation_Add, WGPUBlendFactor_One, WGPUBlendFactor_OneMinusSrcAlpha},
                                      {WGPUBlendOperation_Add, WGPUBlendFactor_One, WGPUBlendFactor_One},
                                      {WGPUBlendOperation_Add, WGPUBlendFactor_Constant, WGPUBlendFactor_One}};
  WGPUBlendState blend = o->blend ? (WGPUBlendState){parts[o->blend - 1], parts[o->blend - 1]} : (WGPUBlendState){0};
  WGPUColorTargetState target = {.format = o->format, .blend = o->blend ? &blend : NULL, .writeMask = WGPUColorWriteMask_All};
  WGPUFragmentState fragment = {.module = module, .entryPoint = text(fs, fs_n), .targetCount = o->format ? 1 : 0, .targets = &target};
  WGPUDepthStencilState depth = WGPU_DEPTH_STENCIL_STATE_INIT;
  depth.format = WGPUTextureFormat_Depth32Float;
  depth.depthWriteEnabled = o->depth_write ? WGPUOptionalBool_True : WGPUOptionalBool_False;
  depth.depthCompare = WGPUCompareFunction_LessEqual;
  depth.depthBias = o->constant_bias;
  depth.depthBiasSlopeScale = o->slope_bias;
  WGPURenderPipeline p = wgpuDeviceCreateRenderPipeline(
      g->device, &(WGPURenderPipelineDescriptor){
                     .layout = layout,
                     .vertex = {.module = module, .entryPoint = text(vs, vs_n), .bufferCount = vertices_n, .buffers = buffers},
                     .primitive = {.topology = o->strip ? WGPUPrimitiveTopology_TriangleStrip : WGPUPrimitiveTopology_TriangleList},
                     .depthStencil = o->depth ? &depth : NULL,
                     .multisample = {.count = o->samples, .mask = 0xffffffff},
                     .fragment = fs_n ? &fragment : NULL});
  Scope scope = {.why = why, .room = why_n};
  for (int i = 0; i < 2; i++)
    wgpuDevicePopErrorScope(g->device, (WGPUPopErrorScopeCallbackInfo){.mode = WGPUCallbackMode_AllowSpontaneous, .callback = on_scope, .userdata1 = &scope});
  if (scope.answers != 2) abort();
  pthread_mutex_lock(&g->news->lock);
  if (g->news->errors_len > before) {
    size_t from = before ? before + 2 : 0;
    if (from > g->news->errors_len) from = g->news->errors_len;
    if (!scope.len) scope.len = copy_out((WGPUStringView){g->news->errors + from, g->news->errors_len - from}, why, why_n);
    g->news->errors_len = before;
  }
  pthread_mutex_unlock(&g->news->lock);
  wgpuPipelineLayoutRelease(layout);
  wgpuShaderModuleRelease(module);
  *why_len = scope.len;
  if (!scope.len) return p;
  wgpuRenderPipelineRelease(p);
  return NULL;
}

WGPUTexture nz_gpu_texture(NzGpu *g, uint32_t dimension, uint32_t w, uint32_t h, uint32_t d, uint32_t format, uint32_t mips, uint32_t samples, uint32_t drawn) {
  WGPUTextureUsage usage = WGPUTextureUsage_TextureBinding | (drawn ? WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_CopySrc : WGPUTextureUsage_CopyDst);
  return wgpuDeviceCreateTexture(g->device, &(WGPUTextureDescriptor){.usage = usage, .dimension = dimension, .size = {w, h, d}, .format = format, .mipLevelCount = mips, .sampleCount = samples});
}
void nz_gpu_write_texture(NzGpu *g, WGPUTexture t, uint32_t mip, uint32_t layer, uint32_t w, uint32_t h, uint32_t d, uint32_t row, const void *data, uint64_t bytes) {
  wgpuQueueWriteTexture(g->queue, &(WGPUTexelCopyTextureInfo){.texture = t, .mipLevel = mip, .origin = {0, 0, layer}, .aspect = WGPUTextureAspect_All},
                        data, bytes, &(WGPUTexelCopyBufferLayout){0, row, h}, &(WGPUExtent3D){w, h, d});
}
WGPUTextureView nz_gpu_view(WGPUTexture t, int32_t mip, int32_t layer, uint32_t dimension) {
  WGPUTextureViewDescriptor d = WGPU_TEXTURE_VIEW_DESCRIPTOR_INIT;
  d.dimension = dimension;
  if (mip >= 0) { d.baseMipLevel = (uint32_t)mip; d.mipLevelCount = 1; }
  if (layer >= 0) { d.baseArrayLayer = (uint32_t)layer; d.arrayLayerCount = 1; }
  return wgpuTextureCreateView(t, &d);
}
WGPUSampler nz_gpu_sampler(NzGpu *g, uint32_t compare, uint32_t repeat) {
  WGPUAddressMode at = repeat ? WGPUAddressMode_Repeat : WGPUAddressMode_ClampToEdge;
  return wgpuDeviceCreateSampler(g->device, &(WGPUSamplerDescriptor){.addressModeU = at, .addressModeV = at, .addressModeW = at,
                                                                      .magFilter = WGPUFilterMode_Linear, .minFilter = WGPUFilterMode_Linear, .mipmapFilter = WGPUMipmapFilterMode_Linear,
                                                                      .lodMaxClamp = 32, .compare = compare ? WGPUCompareFunction_LessEqual : WGPUCompareFunction_Undefined, .maxAnisotropy = 1});
}
/* Written through the queue: a buffer mapped at creation ends the program on a lost device. */
WGPUBuffer nz_gpu_buffer(NzGpu *g, uint32_t kind, const void *data, uint64_t bytes) {
  const WGPUBufferUsage usages[] = {WGPUBufferUsage_Uniform, WGPUBufferUsage_Vertex, WGPUBufferUsage_Index, WGPUBufferUsage_MapRead};
  WGPUBuffer b = wgpuDeviceCreateBuffer(g->device, &(WGPUBufferDescriptor){.size = bytes, .usage = usages[kind & 3] | WGPUBufferUsage_CopyDst});
  if (data && bytes) wgpuQueueWriteBuffer(g->queue, b, 0, data, bytes);
  return b;
}
WGPUBindGroup nz_gpu_bind(NzGpu *g, WGPUBindGroupLayout l, const NzBinding *entries, size_t n) {
  WGPUBindGroupEntry e[16] = {0};
  if (n > 16) n = 16;
  for (size_t i = 0; i < n; i++) {
    e[i].binding = entries[i].binding;
    if (entries[i].kind == 0) { e[i].buffer = (WGPUBuffer)entries[i].raw; e[i].size = wgpuBufferGetSize(e[i].buffer); }
    else if (entries[i].kind == 1) e[i].textureView = (WGPUTextureView)entries[i].raw;
    else e[i].sampler = (WGPUSampler)entries[i].raw;
  }
  return wgpuDeviceCreateBindGroup(g->device, &(WGPUBindGroupDescriptor){.layout = l, .entryCount = n, .entries = e});
}
/* The kinds of nz.gpu.Made. */
void nz_gpu_free(uint32_t kind, void *raw) {
  switch (kind) {
  case 0: wgpuTextureRelease(raw); break;
  case 1: wgpuTextureViewRelease(raw); break;
  case 2: wgpuBufferRelease(raw); break;
  case 3: wgpuSamplerRelease(raw); break;
  case 4: wgpuBindGroupLayoutRelease(raw); break;
  case 5: wgpuRenderPipelineRelease(raw); break;
  default: wgpuBindGroupRelease(raw);
  }
}

WGPUCommandEncoder nz_gpu_encoder(NzGpu *g) { return wgpuDeviceCreateCommandEncoder(g->device, NULL); }
WGPURenderPassEncoder nz_gpu_pass(WGPUCommandEncoder e, WGPUTextureView color, WGPUTextureView resolve, WGPUTextureView depth, const NzAttach *o) {
  WGPURenderPassColorAttachment c = {.view = color, .depthSlice = WGPU_DEPTH_SLICE_UNDEFINED, .resolveTarget = resolve,
                                     .loadOp = o->clear_color ? WGPULoadOp_Clear : WGPULoadOp_Load, .storeOp = WGPUStoreOp_Store,
                                     .clearValue = {o->color[0], o->color[1], o->color[2], o->color[3]}};
  WGPURenderPassDepthStencilAttachment d = {.view = depth, .depthLoadOp = o->clear_depth ? WGPULoadOp_Clear : WGPULoadOp_Load,
                                            .depthStoreOp = WGPUStoreOp_Store, .depthClearValue = o->depth};
  return wgpuCommandEncoderBeginRenderPass(
      e, &(WGPURenderPassDescriptor){.colorAttachmentCount = color ? 1 : 0, .colorAttachments = &c, .depthStencilAttachment = depth ? &d : NULL});
}
void nz_gpu_blend_constant(WGPURenderPassEncoder p, float v) { wgpuRenderPassEncoderSetBlendConstant(p, &(WGPUColor){v, v, v, v}); }
void nz_gpu_viewport(WGPURenderPassEncoder p, float w, float h) { wgpuRenderPassEncoderSetViewport(p, 0, 0, w, h, 0, 1); }
void nz_gpu_set_bind(WGPURenderPassEncoder p, uint32_t at, WGPUBindGroup b) { wgpuRenderPassEncoderSetBindGroup(p, at, b, 0, NULL); }
void nz_gpu_set_vertices(WGPURenderPassEncoder p, uint32_t at, WGPUBuffer b) { wgpuRenderPassEncoderSetVertexBuffer(p, at, b, 0, WGPU_WHOLE_SIZE); }
void nz_gpu_set_indices(WGPURenderPassEncoder p, WGPUBuffer b) { wgpuRenderPassEncoderSetIndexBuffer(p, b, WGPUIndexFormat_Uint32, 0, WGPU_WHOLE_SIZE); }
void nz_gpu_end(WGPURenderPassEncoder p) { wgpuRenderPassEncoderEnd(p); wgpuRenderPassEncoderRelease(p); }
void nz_gpu_copy(WGPUCommandEncoder e, WGPUTexture from, WGPUBuffer to, uint32_t w, uint32_t h, uint32_t padded) {
  wgpuCommandEncoderCopyTextureToBuffer(e, &(WGPUTexelCopyTextureInfo){.texture = from, .aspect = WGPUTextureAspect_All},
                                        &(WGPUTexelCopyBufferInfo){.layout = {0, padded, h}, .buffer = to}, &(WGPUExtent3D){w, h, 1});
}
WGPUCommandBuffer nz_gpu_finish(WGPUCommandEncoder e) {
  WGPUCommandBuffer c = wgpuCommandEncoderFinish(e, NULL);
  wgpuCommandEncoderRelease(e);
  return c;
}
void nz_gpu_submit(NzGpu *g, WGPUCommandBuffer c) { wgpuQueueSubmit(g->queue, 1, &c); }

static void unhold(NzMap *m) { if (atomic_fetch_sub(&m->held, 1) == 1) free(m); }
static void on_map(WGPUMapAsyncStatus s, WGPUStringView message, void *map, void *none) {
  NzMap *m = map;
  atomic_store(&m->state, s == WGPUMapAsyncStatus_Success ? 1 : 2);
  unhold(m);
}
NzMap *nz_gpu_map(WGPUBuffer b) {
  NzMap *m = calloc(1, sizeof *m);
  atomic_store(&m->held, 2);
  wgpuBufferMapAsync(b, WGPUMapMode_Read, 0, wgpuBufferGetSize(b), (WGPUBufferMapCallbackInfo){.mode = WGPUCallbackMode_AllowSpontaneous, .callback = on_map, .userdata1 = m});
  return m;
}
/* 0 still working, 1 mapped, 2 failed */
int32_t nz_gpu_mapped(NzMap *m) { return atomic_load(&m->state); }
void nz_gpu_map_free(NzMap *m) { unhold(m); }
int32_t nz_gpu_read(WGPUBuffer b, uint8_t *out, uint32_t row, uint32_t rows, uint32_t padded) {
  const uint8_t *from = wgpuBufferGetConstMappedRange(b, 0, (uint64_t)padded * rows);
  if (from) for (size_t y = 0; y < rows; y++) memcpy(out + y * row, from + y * padded, row);
  wgpuBufferUnmap(b);
  return from ? 1 : 0;
}
void nz_gpu_rest(uint32_t microseconds) { nanosleep(&(struct timespec){microseconds / 1000000, microseconds % 1000000 * 1000}, NULL); }
