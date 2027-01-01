// The three functions ggml's Vulkan backend links from the Vulkan loader, looked up when first called, so nuzky-speaker
// starts on a computer without a graphics driver too. prepare_vulkan in speaker.cpp keeps the backend off there.
#define VK_NO_PROTOTYPES
#include <vulkan/vulkan.h>

#ifdef _WIN32
#define NOMINMAX
#include <windows.h>
#else
#include <dlfcn.h>
#endif

namespace {

template <typename Function>
Function loader(const char * name) {
#ifdef _WIN32
    static const HMODULE library = LoadLibraryW(L"vulkan-1.dll");
    return library == nullptr ? nullptr : reinterpret_cast<Function>(GetProcAddress(library, name));
#else
    static void * const library = dlopen("libvulkan.so.1", RTLD_NOW);
    return library == nullptr ? nullptr : reinterpret_cast<Function>(dlsym(library, name));
#endif
}

}  // namespace

extern "C" {

VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetInstanceProcAddr(VkInstance instance, const char * name) {
    static const auto function = loader<PFN_vkGetInstanceProcAddr>("vkGetInstanceProcAddr");
    return function == nullptr ? nullptr : function(instance, name);
}

VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceFeatures2(VkPhysicalDevice device, VkPhysicalDeviceFeatures2 * features) {
    static const auto function = loader<PFN_vkGetPhysicalDeviceFeatures2>("vkGetPhysicalDeviceFeatures2");
    if (function != nullptr) function(device, features);
}

VKAPI_ATTR void VKAPI_CALL vkCmdCopyBuffer(VkCommandBuffer commands, VkBuffer from, VkBuffer to, uint32_t count, const VkBufferCopy * regions) {
    static const auto function = loader<PFN_vkCmdCopyBuffer>("vkCmdCopyBuffer");
    if (function != nullptr) function(commands, from, to, count, regions);
}

}
