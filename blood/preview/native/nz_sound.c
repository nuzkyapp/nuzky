#include <AudioToolbox/AudioToolbox.h>
#include <CoreAudio/CoreAudio.h>
#include <CoreFoundation/CoreFoundation.h>
#include <dispatch/dispatch.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static uint64_t now_ns(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }

typedef struct {
    float *samples;
    size_t size;
    _Atomic size_t taken, put;
} ring;

static size_t ring_held(ring *r) {
    size_t put = atomic_load_explicit(&r->put, memory_order_acquire);
    return put - atomic_load_explicit(&r->taken, memory_order_relaxed);
}

static size_t ring_put(ring *r, const float *in, size_t n) {
    size_t put = atomic_load_explicit(&r->put, memory_order_relaxed);
    size_t room = r->size - (put - atomic_load_explicit(&r->taken, memory_order_acquire));
    if (n > room) n = room;
    size_t at = put % r->size, first = n < r->size - at ? n : r->size - at;
    memcpy(r->samples + at, in, first * sizeof(float));
    memcpy(r->samples, in + first, (n - first) * sizeof(float));
    atomic_store_explicit(&r->put, put + n, memory_order_release);
    return n;
}

static size_t ring_take(ring *r, float *out, size_t n) {
    size_t held = ring_held(r), taken = atomic_load_explicit(&r->taken, memory_order_relaxed);
    if (n > held) n = held;
    size_t at = taken % r->size, first = n < r->size - at ? n : r->size - at;
    memcpy(out, r->samples + at, first * sizeof(float));
    memcpy(out + first, r->samples, (n - first) * sizeof(float));
    atomic_store_explicit(&r->taken, taken + n, memory_order_release);
    return n;
}

static OSStatus object_get(AudioObjectID object, AudioObjectPropertySelector what, AudioObjectPropertyScope scope, void *out,
                           UInt32 size) {
    AudioObjectPropertyAddress at = {what, scope, kAudioObjectPropertyElementMain};
    return AudioObjectGetPropertyData(object, &at, 0, NULL, &size, out);
}

uint32_t nz_sound_device(int32_t input) {
    AudioDeviceID device = kAudioObjectUnknown;
    AudioObjectPropertySelector what = input ? kAudioHardwarePropertyDefaultInputDevice : kAudioHardwarePropertyDefaultOutputDevice;
    if (object_get(kAudioObjectSystemObject, what, kAudioObjectPropertyScopeGlobal, &device, sizeof device)) return 0;
    return device;
}

size_t nz_sound_name(uint32_t device, uint8_t *out, size_t size) {
    CFStringRef name = NULL;
    if (object_get(device, kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal, &name, sizeof name) || !name) return 0;
    CFIndex used = 0;
    CFStringGetBytes(name, CFRangeMake(0, CFStringGetLength(name)), kCFStringEncodingUTF8, '?', false, out, (CFIndex)size, &used);
    CFRelease(name);
    return (size_t)used;
}

typedef struct {
    double rate;
    uint32_t channels;
} device_format;

device_format nz_sound_format(uint32_t device, int32_t input) {
    AudioStreamBasicDescription d = {0};
    AudioObjectPropertyScope scope = input ? kAudioObjectPropertyScopeInput : kAudioObjectPropertyScopeOutput;
    if (object_get(device, kAudioDevicePropertyStreamFormat, scope, &d, sizeof d)) return (device_format){0, 0};
    return (device_format){d.mSampleRate, d.mChannelsPerFrame};
}

static AudioStreamBasicDescription floats(double rate, uint32_t channels) {
    UInt32 frame = channels * sizeof(float);
    return (AudioStreamBasicDescription){rate, kAudioFormatLinearPCM, kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked, frame, 1, frame, channels, 32, 0};
}

static OSStatus unit_new(OSType kind, AudioUnit *unit) {
    AudioComponentDescription d = {kAudioUnitType_Output, kind, kAudioUnitManufacturer_Apple, 0, 0};
    AudioComponent c = AudioComponentFindNext(NULL, &d);
    return c ? AudioComponentInstanceNew(c, unit) : kAudioUnitErr_NoConnection;
}

static OSStatus unit_set(AudioUnit unit, AudioUnitPropertyID what, AudioUnitScope scope, AudioUnitElement element, const void *v, UInt32 size) {
    return AudioUnitSetProperty(unit, what, scope, element, v, size);
}

static UInt32 unit_u32(AudioUnit unit, AudioUnitPropertyID what, AudioUnitScope scope) {
    UInt32 v = 0, size = sizeof v;
    return AudioUnitGetProperty(unit, what, scope, 0, &v, &size) ? 0 : v;
}

static void unit_end(AudioUnit unit) {
    AudioOutputUnitStop(unit);
    AudioUnitUninitialize(unit);
    AudioComponentInstanceDispose(unit);
}

typedef struct {
    ring ring;
    uint32_t channels;
    _Atomic bool muted;
    _Atomic uint64_t heard, last_ns, latency_ns;
    _Atomic bool gone;
    AudioUnit unit;
    dispatch_queue_t queue;
    AudioObjectPropertyListenerBlock listener;
} sound;

static const AudioObjectPropertyAddress DEFAULT_OUTPUT = {kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};

sound *nz_sound_new(uint32_t channels, size_t frames, bool muted) {
    sound *s = calloc(1, sizeof *s);
    if (!s) return NULL;
    s->channels = channels;
    s->ring.size = frames * channels;
    s->ring.samples = calloc(s->ring.size, sizeof(float));
    if (!s->ring.samples) {
        free(s);
        return NULL;
    }
    atomic_store(&s->muted, muted);
    atomic_store(&s->last_ns, now_ns());
    return s;
}

static void fill(sound *s, float *out, size_t samples, uint64_t at_ns) {
    size_t n = ring_take(&s->ring, out, samples);
    size_t audible = atomic_load_explicit(&s->muted, memory_order_relaxed) ? 0 : n;
    memset(out + audible, 0, (samples - audible) * sizeof(float));
    atomic_fetch_add_explicit(&s->heard, n / s->channels, memory_order_acq_rel);
    atomic_store_explicit(&s->last_ns, at_ns, memory_order_release);
}

void nz_sound_take(sound *s, float *out, size_t samples, uint64_t at_ns) { fill(s, out, samples, at_ns); }

static OSStatus render(void *user, AudioUnitRenderActionFlags *flags, const AudioTimeStamp *time, UInt32 bus, UInt32 frames, AudioBufferList *io) {
    (void)flags, (void)time, (void)bus, (void)frames;
    fill(user, io->mBuffers[0].mData, io->mBuffers[0].mDataByteSize / sizeof(float), now_ns());
    return noErr;
}

static void measure(sound *s) {
    AudioStreamBasicDescription d = {0};
    UInt32 size = sizeof d;
    if (AudioUnitGetProperty(s->unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Output, 0, &d, &size) || d.mSampleRate <= 0) return;
    double frames = (double)unit_u32(s->unit, kAudioDevicePropertyBufferFrameSize, kAudioUnitScope_Global) +
                    unit_u32(s->unit, kAudioDevicePropertyLatency, kAudioUnitScope_Output) +
                    unit_u32(s->unit, kAudioDevicePropertySafetyOffset, kAudioUnitScope_Output);
    atomic_store(&s->latency_ns, (uint64_t)(frames * 1e9 / d.mSampleRate));
}

int32_t nz_sound_play(sound *s, double rate) {
    AudioUnit unit = NULL;
    OSStatus e = unit_new(kAudioUnitSubType_DefaultOutput, &unit);
    if (e) return e;
    AudioStreamBasicDescription format = floats(rate, s->channels);
    AURenderCallbackStruct callback = {render, s};
    e = unit_set(unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 0, &format, sizeof format);
    if (!e) e = unit_set(unit, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0, &callback, sizeof callback);
    if (!e) e = AudioUnitInitialize(unit);
    s->unit = unit;
    if (!e) measure(s);
    if (!e) e = AudioOutputUnitStart(unit);
    if (e) {
        unit_end(unit);
        s->unit = NULL;
        return e;
    }
    s->queue = dispatch_queue_create("nuzky.sound", DISPATCH_QUEUE_SERIAL);
    AudioObjectPropertyListenerBlock listener = ^(UInt32 n, const AudioObjectPropertyAddress *all) {
      (void)n, (void)all;
      atomic_store(&s->gone, nz_sound_device(0) == 0);
      measure(s);
    };
    s->listener = Block_copy(listener);
    AudioObjectAddPropertyListenerBlock(kAudioObjectSystemObject, &DEFAULT_OUTPUT, s->queue, s->listener);
    return 0;
}

size_t nz_sound_put(sound *s, const float *in, size_t samples) { return ring_put(&s->ring, in, samples); }
void nz_sound_mute(sound *s, bool muted) { atomic_store_explicit(&s->muted, muted, memory_order_relaxed); }
uint64_t nz_sound_heard(sound *s) { return atomic_load_explicit(&s->heard, memory_order_acquire); }
uint64_t nz_sound_last(sound *s) { return atomic_load_explicit(&s->last_ns, memory_order_acquire); }
uint64_t nz_sound_latency(sound *s) { return atomic_load_explicit(&s->latency_ns, memory_order_relaxed); }
int32_t nz_sound_gone(sound *s) { return atomic_load(&s->gone); }

void nz_sound_stop(sound *s) {
    if (!s->unit) return;
    AudioObjectRemovePropertyListenerBlock(kAudioObjectSystemObject, &DEFAULT_OUTPUT, s->queue, s->listener);
    dispatch_sync(s->queue, ^{});
    dispatch_release(s->queue);
    Block_release(s->listener);
    unit_end(s->unit);
    s->unit = NULL;
}

void nz_sound_close(sound *s) {
    free(s->ring.samples);
    free(s);
}

typedef struct {
    ring ring;
    AudioUnit unit;
    AudioDeviceID device;
    uint32_t channels;
    UInt32 most;
    float *block;
    _Atomic bool lost;
    dispatch_queue_t queue;
    AudioObjectPropertyListenerBlock listener;
} microphone;

static const AudioObjectPropertyAddress ALIVE = {kAudioDevicePropertyDeviceIsAlive, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
static const AudioObjectPropertyAddress RATE = {kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};

static OSStatus capture(void *user, AudioUnitRenderActionFlags *flags, const AudioTimeStamp *time, UInt32 bus, UInt32 frames, AudioBufferList *io) {
    (void)io;
    microphone *m = user;
    if (frames > m->most) return kAudioUnitErr_TooManyFramesToProcess;
    AudioBufferList list = {1, {{m->channels, frames * m->channels * (UInt32)sizeof(float), m->block}}};
    OSStatus e = AudioUnitRender(m->unit, flags, time, bus, frames, &list);
    if (!e) ring_put(&m->ring, m->block, (size_t)frames * m->channels);
    return e;
}

static void mic_free(microphone *m) {
    if (m->unit) unit_end(m->unit);
    free(m->ring.samples);
    free(m->block);
    free(m);
}

microphone *nz_mic_open(uint32_t device, double rate, uint32_t channels, size_t frames, int32_t *status) {
    microphone *m = calloc(1, sizeof *m);
    if (!m) {
        *status = kAudio_MemFullError;
        return NULL;
    }
    m->device = device;
    m->channels = channels;
    UInt32 on = 1, off = 0, size = sizeof m->most;
    AudioStreamBasicDescription format = floats(rate, channels);
    AURenderCallbackStruct callback = {capture, m};
    OSStatus e = unit_new(kAudioUnitSubType_HALOutput, &m->unit);
    if (!e) e = unit_set(m->unit, kAudioOutputUnitProperty_EnableIO, kAudioUnitScope_Input, 1, &on, sizeof on);
    if (!e) e = unit_set(m->unit, kAudioOutputUnitProperty_EnableIO, kAudioUnitScope_Output, 0, &off, sizeof off);
    if (!e) e = unit_set(m->unit, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0, &m->device, sizeof m->device);
    if (!e) e = unit_set(m->unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Output, 1, &format, sizeof format);
    if (!e) e = unit_set(m->unit, kAudioOutputUnitProperty_SetInputCallback, kAudioUnitScope_Global, 0, &callback, sizeof callback);
    if (!e) e = AudioUnitGetProperty(m->unit, kAudioUnitProperty_MaximumFramesPerSlice, kAudioUnitScope_Global, 0, &m->most, &size);
    if (!e) {
        m->ring.size = frames * channels;
        m->ring.samples = calloc(m->ring.size, sizeof(float));
        m->block = calloc((size_t)m->most * channels, sizeof(float));
        if (!m->ring.samples || !m->block) e = kAudio_MemFullError;
    }
    if (!e) e = AudioUnitInitialize(m->unit);
    if (!e) e = AudioOutputUnitStart(m->unit);
    *status = e;
    if (e) {
        mic_free(m);
        return NULL;
    }
    m->queue = dispatch_queue_create("nuzky.microphone", DISPATCH_QUEUE_SERIAL);
    AudioObjectPropertyListenerBlock listener = ^(UInt32 n, const AudioObjectPropertyAddress *all) {
      (void)n, (void)all;
      atomic_store(&m->lost, true);
    };
    m->listener = Block_copy(listener);
    AudioObjectAddPropertyListenerBlock(m->device, &ALIVE, m->queue, m->listener);
    AudioObjectAddPropertyListenerBlock(m->device, &RATE, m->queue, m->listener);
    return m;
}

size_t nz_mic_take(microphone *m, float *out, size_t samples) { return ring_take(&m->ring, out, samples / m->channels * m->channels); }
int32_t nz_mic_lost(microphone *m) { return atomic_load(&m->lost); }

void nz_mic_close(microphone *m) {
    AudioObjectRemovePropertyListenerBlock(m->device, &ALIVE, m->queue, m->listener);
    AudioObjectRemovePropertyListenerBlock(m->device, &RATE, m->queue, m->listener);
    dispatch_sync(m->queue, ^{});
    dispatch_release(m->queue);
    Block_release(m->listener);
    mic_free(m);
}
