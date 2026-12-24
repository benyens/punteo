// Las cuatro funciones de Vulkan que ggml llama por su nombre; el resto las pide con vkGetInstanceProcAddr.
// Se buscan recién al usarlas: en un computador sin Vulkan la app abre igual y ggml se queda con la CPU.
#include <vulkan/vulkan.h>

#ifdef _WIN32
#include <windows.h>
#else
#include <dlfcn.h>
#endif

static void *buscar(const char *nombre) {
#ifdef _WIN32
    static HMODULE biblioteca = LoadLibraryW(L"vulkan-1.dll");
    return biblioteca ? reinterpret_cast<void *>(GetProcAddress(biblioteca, nombre)) : nullptr;
#else
    static void *biblioteca = dlopen("libvulkan.so.1", RTLD_NOW);
    return biblioteca ? dlsym(biblioteca, nombre) : nullptr;
#endif
}

#define FUNCION(nombre) static auto funcion = reinterpret_cast<PFN_##nombre>(buscar(#nombre))

extern "C" {

VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetInstanceProcAddr(VkInstance instancia, const char *nombre) {
    FUNCION(vkGetInstanceProcAddr);
    return funcion ? funcion(instancia, nombre) : nullptr;
}

// A estas solo se llega con un dispositivo ya abierto, así que la biblioteca está.
VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetDeviceProcAddr(VkDevice dispositivo, const char *nombre) {
    FUNCION(vkGetDeviceProcAddr);
    return funcion(dispositivo, nombre);
}

VKAPI_ATTR void VKAPI_CALL vkGetPhysicalDeviceFeatures2(VkPhysicalDevice tarjeta, VkPhysicalDeviceFeatures2 *tiene) {
    FUNCION(vkGetPhysicalDeviceFeatures2);
    funcion(tarjeta, tiene);
}

VKAPI_ATTR void VKAPI_CALL vkCmdCopyBuffer(VkCommandBuffer comandos, VkBuffer origen, VkBuffer destino, uint32_t n,
                                           const VkBufferCopy *regiones) {
    FUNCION(vkCmdCopyBuffer);
    funcion(comandos, origen, destino, n, regiones);
}
}
