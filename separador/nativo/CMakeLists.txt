# BSRoformer.cpp y ggml en bibliotecas estáticas, más el puente en C que llama Rust.
cmake_minimum_required(VERSION 3.17)
project(separador_nativo LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
# todas las .a en una carpeta, para que build.rs las encuentre
set(CMAKE_ARCHIVE_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/lib)

set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
set(GGML_OPENMP OFF CACHE BOOL "" FORCE)
set(GGML_BUILD_TESTS OFF CACHE BOOL "" FORCE)
set(GGML_BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
# en un Mac, ggml usa Metal por su cuenta; en el resto, Vulkan sirve para cualquier tarjeta de video
option(SEPARADOR_VULKAN "Usar la GPU por Vulkan" OFF)
if(SEPARADOR_VULKAN)
    set(GGML_VULKAN ON CACHE BOOL "" FORCE)
    list(APPEND CMAKE_MODULE_PATH ${CMAKE_CURRENT_SOURCE_DIR}/cmake)
endif()
add_subdirectory(ggml EXCLUDE_FROM_ALL)

add_library(separador_nativo STATIC
    puente.cpp
    BSRoformer.cpp/src/model.cpp
    BSRoformer.cpp/src/utils.cpp
    BSRoformer.cpp/src/inference.cpp)
target_include_directories(separador_nativo PRIVATE BSRoformer.cpp/include BSRoformer.cpp/src)
target_link_libraries(separador_nativo PUBLIC ggml)
if(SEPARADOR_VULKAN)
    target_sources(separador_nativo PRIVATE vulkan_al_vuelo.cpp)
    target_link_libraries(separador_nativo PRIVATE Vulkan::Vulkan)
endif()
