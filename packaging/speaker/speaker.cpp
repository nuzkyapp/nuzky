// nuzky-speaker: has one voice model of audio.cpp say texts, for crates/vision/src/speak/natural.rs. It is a program of
// its own, as its ggml is not the one whisper.cpp brings, and ending it gives the model's memory back at once.
//
//   nuzky-speaker <family> <model.gguf> <tts|clon>
//
// It answers {"ready":true} once the model is loaded, then reads one request after another from the standard input until
// that closes. A request is a line of JSON, {"text":…, "language":…, "options":{…}}, with "voice":{"rate":…,"frames":…}
// when a recording of a voice follows the line as 32-bit floats. The answer is a line, {"rate":…,"channels":…,"frames":…,
// "text":…}, followed by the sound as 32-bit floats, or {"error":…}. Neither the text nor a recording is ever written to a file.
#include "audiocpp.h"
#include "cJSON.h"

#include <cstdio>
#include <cstring>
#include <iostream>
#include <memory>
#include <string>
#include <vector>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#else
#include <chrono>
#include <thread>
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

}  // namespace

int main(int argc, char ** argv) {
    if (argc != 4) {
        std::fputs("usage: nuzky-speaker <family> <model.gguf> <tts|clon>\n", stderr);
        return 2;
    }
#ifdef _WIN32
    _setmode(_fileno(stdin), _O_BINARY);
    _setmode(_fileno(stdout), _O_BINARY);
#endif
    std::ios::sync_with_stdio(false);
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
    const audiocpp_backend_config backend{"best", 0, 4};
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
