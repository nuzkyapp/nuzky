// nuzky-speaker: has one voice model of audio.cpp say texts, for crates/vision/src/speak/natural.rs. It is a program of
// its own, as its ggml is not the one whisper.cpp brings, and ending it gives the model's memory back at once.
//
//   nuzky-speaker <family> <model.gguf> <tts|clon> [<backend> <device> <threads>]
//   nuzky-speaker devices
//
// Without a backend it takes the best there is. `devices` answers what it can compute on, {"devices":[{"backend":"vulkan",
// "index":0,"kind":"gpu","name":…,"bytes":…,"reads":…}]}, where "igpu" is graphics that share the computer's memory and
// "reads", but for the processor, how many bytes of a model it goes through in a second, which sets how fast a voice reads.
//
// It answers {"ready":true} once the model is loaded, then reads one request after another from the standard input until
// that closes. A request is a line of JSON, {"text":…, "language":…, "options":{…}}, with "voice":{"rate":…,"frames":…}
// when a recording of a voice follows the line as 32-bit floats. The answer is a line, {"rate":…,"channels":…,"frames":…,
// "text":…}, followed by the sound as 32-bit floats, or {"error":…}. Neither the text nor a recording is ever written to a file.
#include "audiocpp.h"
#include "cJSON.h"
#include "engine/framework/core/backend.h"
#include "ggml-alloc.h"
#include "ggml-backend.h"
#include "ggml.h"

#include <algorithm>
#include <cctype>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <iostream>
#include <memory>
#include <string>
#include <vector>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#define NOMINMAX
#include <windows.h>
#else
#include <thread>
#include <dlfcn.h>
#include <unistd.h>
#endif

namespace {

using Json = std::unique_ptr<cJSON, decltype(&cJSON_Delete)>;

void answer(const Json & json) {
    char * line = cJSON_PrintUnformatted(json.get());
    std::cout << line << '\n';
    cJSON_free(line);
}

void fail(const std::string & why) {
    Json json(cJSON_CreateObject(), cJSON_Delete);
    cJSON_AddStringToObject(json.get(), "error", why.c_str());
    answer(json);
    std::cout.flush();
}

const char * text_of(const cJSON * json, const char * key) {
    const char * text = cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(json, key));
    return text == nullptr ? "" : text;
}

void log_problems(audiocpp_log_level level, const char * text, void *) {
    if (level == AUDIOCPP_LOG_LEVEL_WARN || level == AUDIOCPP_LOG_LEVEL_ERROR) {
        std::fputs(text, stderr);
    }
}

// Whether the input still holds together, so another request can follow.
bool say(audiocpp_session * session, const std::string & line) {
    Json request(cJSON_Parse(line.c_str()), cJSON_Delete);
    if (request == nullptr) {
        fail("the request is not JSON");
        return false;
    }
    std::vector<float> recording;
    const cJSON * voice = cJSON_GetObjectItemCaseSensitive(request.get(), "voice");
    if (voice != nullptr) {
        const double frames = cJSON_GetNumberValue(cJSON_GetObjectItemCaseSensitive(voice, "frames"));
        // Two minutes at 48 kHz: far more than a voice is made of.
        if (!(frames > 0 && frames <= 120.0 * 48000)) {
            fail("the recording has a wrong length");
            return false;
        }
        recording.resize(static_cast<size_t>(frames));
        if (!std::cin.read(reinterpret_cast<char *>(recording.data()), static_cast<std::streamsize>(recording.size() * sizeof(float)))) {
            return false;
        }
    }

    std::unique_ptr<audiocpp_request, decltype(&audiocpp_request_free)> ask(audiocpp_request_create(), audiocpp_request_free);
    audiocpp_status status = audiocpp_request_set_text(ask.get(), text_of(request.get(), "text"), text_of(request.get(), "language"));
    const cJSON * option = nullptr;
    cJSON_ArrayForEach(option, cJSON_GetObjectItemCaseSensitive(request.get(), "options")) {
        const char * value = cJSON_GetStringValue(option);
        if (status == AUDIOCPP_OK && value != nullptr) {
            status = audiocpp_request_set_option(ask.get(), option->string, value);
        }
    }
    if (status == AUDIOCPP_OK && !recording.empty()) {
        const double rate = cJSON_GetNumberValue(cJSON_GetObjectItemCaseSensitive(voice, "rate"));
        status = audiocpp_request_set_voice_audio(ask.get(), recording.data(), recording.size(), static_cast<int>(rate), 1);
    }
    audiocpp_result * said = nullptr;
    if (status == AUDIOCPP_OK) {
        status = audiocpp_session_run(session, ask.get(), &said);
    }
    std::unique_ptr<audiocpp_result, decltype(&audiocpp_result_free)> result(said, audiocpp_result_free);
    const float * samples = nullptr;
    size_t frames = 0;
    int rate = 0;
    int channels = 0;
    if (status == AUDIOCPP_OK) {
        status = audiocpp_result_audio(result.get(), &samples, &frames, &rate, &channels);
    }
    if (status != AUDIOCPP_OK) {
        fail(audiocpp_last_error());
        return true;
    }
    if (!std::all_of(samples, samples + frames * static_cast<size_t>(channels), [](float sample) { return std::isfinite(sample); })) {
        fail("what it computed is no sound");
        return true;
    }
    Json json(cJSON_CreateObject(), cJSON_Delete);
    cJSON_AddNumberToObject(json.get(), "rate", rate);
    cJSON_AddNumberToObject(json.get(), "channels", channels);
    cJSON_AddNumberToObject(json.get(), "frames", static_cast<double>(frames));
    const char * text = nullptr;
    if (audiocpp_result_text(result.get(), &text, nullptr) == AUDIOCPP_OK && text != nullptr) {
        cJSON_AddStringToObject(json.get(), "text", text);
    }
    answer(json);
    std::cout.write(reinterpret_cast<const char *>(samples), static_cast<std::streamsize>(frames * static_cast<size_t>(channels) * sizeof(float)));
    std::cout.flush();
    return true;
}

// What ggml's Vulkan backend needs around it. A computer without a graphics driver has no Vulkan loader, and there the
// backend must not even start; nor where the processor is `wanted`, as a broken driver would end the program.
void prepare_vulkan(bool wanted) {
#if defined(_WIN32)
    if (!wanted || LoadLibraryW(L"vulkan-1.dll") == nullptr) _putenv_s("GGML_DISABLE_VULKAN", "1");
    // On a Radeon RX 6800 XT its quick products of whole numbers made the sound of Ming 3.0 no numbers at all.
    _putenv_s("GGML_VK_DISABLE_INTEGER_DOT_PRODUCT", "1");
    // On a card other programs fill, what does not fit goes to the computer's memory instead of ending the speech.
    _putenv_s("GGML_VK_ALLOW_SYSMEM_FALLBACK", "1");
#elif defined(__linux__)
    if (!wanted || dlopen("libvulkan.so.1", RTLD_NOW) == nullptr) setenv("GGML_DISABLE_VULKAN", "1", 1);
    setenv("GGML_VK_DISABLE_INTEGER_DOT_PRODUCT", "1", 1);
    setenv("GGML_VK_ALLOW_SYSMEM_FALLBACK", "1", 1);
#endif
}

// Multiplies a quarter of a gigabyte of weights in 8 bits by a vector, as a voice's model does for every step of speech,
// and answers the bytes it went through in a second at its best, or 0 where that fails.
double measure(const std::string & name) try {
    constexpr int64_t WIDE = 4096;
    constexpr int64_t ROWS = 60000;
    constexpr double SECONDS = 0.25;
    ggml_backend_dev_t device = ggml_backend_dev_by_name(name.c_str());
    std::unique_ptr<ggml_backend, decltype(&ggml_backend_free)> backend(
        device == nullptr ? nullptr : ggml_backend_dev_init(device, nullptr), ggml_backend_free);
    if (backend == nullptr) return 0;
    const ggml_init_params params{ggml_tensor_overhead() * 8 + ggml_graph_overhead(), nullptr, true};
    std::unique_ptr<ggml_context, decltype(&ggml_free)> context(ggml_init(params), ggml_free);
    ggml_tensor * weights = ggml_new_tensor_2d(context.get(), GGML_TYPE_Q8_0, WIDE, ROWS);
    ggml_tensor * vector = ggml_new_tensor_1d(context.get(), GGML_TYPE_F32, WIDE);
    ggml_cgraph * graph = ggml_new_graph(context.get());
    ggml_build_forward_expand(graph, ggml_mul_mat(context.get(), weights, vector));
    std::unique_ptr<ggml_backend_buffer, decltype(&ggml_backend_buffer_free)> buffer(
        ggml_backend_alloc_ctx_tensors(context.get(), backend.get()), ggml_backend_buffer_free);
    if (buffer == nullptr) return 0;
    ggml_backend_buffer_clear(buffer.get(), 0);
    using Clock = std::chrono::steady_clock;
    const auto began = Clock::now();
    double best = 0;
    do {
        const auto from = Clock::now();
        if (ggml_backend_graph_compute(backend.get(), graph) != GGML_STATUS_SUCCESS) return 0;
        const std::chrono::duration<double> took = Clock::now() - from;
        best = std::max(best, static_cast<double>(ggml_nbytes(weights)) / took.count());
    } while (std::chrono::duration<double>(Clock::now() - began).count() < SECONDS);
    return best;
} catch (const std::exception & error) {
    // ggml refuses graphics it does not support, and the processor is still there.
    std::fprintf(stderr, "%s cannot compute: %s\n", name.c_str(), error.what());
    return 0;
}

int list_devices() {
    Json json(cJSON_CreateObject(), cJSON_Delete);
    cJSON * devices = cJSON_AddArrayToObject(json.get(), "devices");
    for (const auto & device : engine::core::list_backend_devices(true)) {
        cJSON * entry = cJSON_CreateObject();
        std::string kind = device.type;
        for (char & c : kind) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
        cJSON_AddStringToObject(entry, "backend", device.backend_option.c_str());
        cJSON_AddNumberToObject(entry, "index", device.index);
        cJSON_AddStringToObject(entry, "kind", kind.c_str());
        cJSON_AddStringToObject(entry, "name", device.name.c_str());
        cJSON_AddNumberToObject(entry, "bytes", device.memory.available ? static_cast<double>(device.memory.total_bytes) : 0);
        // A processor busy with something else at the moment would seem many times slower than it is.
        if (kind != "cpu") cJSON_AddNumberToObject(entry, "reads", measure(device.device_name));
        cJSON_AddItemToArray(devices, entry);
    }
    answer(json);
    std::cout.flush();
    return 0;
}

}  // namespace

int main(int argc, char ** argv) {
    const bool listing = argc == 2 && std::strcmp(argv[1], "devices") == 0;
    if (!listing && argc != 4 && argc != 7) {
        std::fputs("usage: nuzky-speaker devices | <family> <model.gguf> <tts|clon> [<backend> <device> <threads>]\n", stderr);
        return 2;
    }
#ifdef _WIN32
    _setmode(_fileno(stdin), _O_BINARY);
    _setmode(_fileno(stdout), _O_BINARY);
#endif
    std::ios::sync_with_stdio(false);
    const bool chosen = argc == 7;
    prepare_vulkan(!chosen || std::strcmp(argv[4], "cpu") != 0);
    if (listing) return list_devices();
#ifndef _WIN32
    // When Nuzky crashes, the rest of a sentence is not worth 7 GB of memory.
    std::thread([parent = getppid()] {
        while (getppid() == parent) {
            std::this_thread::sleep_for(std::chrono::milliseconds(500));
        }
        _exit(1);
    }).detach();
#endif
    audiocpp_log_set(log_problems, nullptr);

    audiocpp_registry * registry = nullptr;
    audiocpp_model * model = nullptr;
    audiocpp_session * session = nullptr;
    const audiocpp_model_config config{argv[1], nullptr, nullptr, nullptr};
    const audiocpp_backend_config backend{chosen ? argv[4] : "best", chosen ? std::atoi(argv[5]) : 0, chosen ? std::atoi(argv[6]) : 4};
    if (audiocpp_registry_create(nullptr, &registry) != AUDIOCPP_OK ||
        audiocpp_model_load(registry, argv[2], &config, nullptr, &model) != AUDIOCPP_OK ||
        audiocpp_session_create(model, argv[3], "offline", &backend, nullptr, &session) != AUDIOCPP_OK) {
        fail(audiocpp_last_error());
        return 1;
    }
    std::cout << "{\"ready\":true}" << std::endl;
    std::string line;
    while (std::getline(std::cin, line) && say(session, line)) {
    }
    audiocpp_session_free(session);
    audiocpp_model_free(model);
    audiocpp_registry_free(registry);
    return 0;
}
