# ggml busca Vulkan con find_package. Aquí recibe solo los encabezados: la biblioteca se carga al abrir la app
# (vulkan_al_vuelo.cpp), así que no hace falta instalar el SDK ni que el computador tenga Vulkan.
if(NOT TARGET Vulkan::Vulkan)
    add_library(Vulkan::Vulkan INTERFACE IMPORTED GLOBAL)
    target_include_directories(Vulkan::Vulkan INTERFACE ${CMAKE_CURRENT_LIST_DIR}/../Vulkan-Headers/include)
endif()
set(Vulkan_FOUND TRUE)
