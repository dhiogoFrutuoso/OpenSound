cmake_minimum_required(VERSION 3.20)
project(OpenSoundAPO LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

add_library(OpenSoundAPO SHARED
    opensound_apo.cpp
    opensound_apo.hpp
    apo_interfaces.hpp
    shared_mem.hpp
    OpenSoundAPO.def
)

target_compile_definitions(OpenSoundAPO PRIVATE
    UNICODE
    _UNICODE
    WIN32_LEAN_AND_MEAN
    NOMINMAX
)

set_target_properties(OpenSoundAPO PROPERTIES
    PREFIX ""
    OUTPUT_NAME "OpenSoundAPO"
    RUNTIME_OUTPUT_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}/../src-tauri/resources"
    RUNTIME_OUTPUT_DIRECTORY_RELEASE "${CMAKE_CURRENT_SOURCE_DIR}/../src-tauri/resources"
    RUNTIME_OUTPUT_DIRECTORY_DEBUG "${CMAKE_CURRENT_SOURCE_DIR}/../src-tauri/resources"
)

if(MSVC)
    target_compile_options(OpenSoundAPO PRIVATE /W4 /O2 /MT)
    target_link_libraries(OpenSoundAPO PRIVATE ole32 advapi32 uuid)
elseif(MINGW)
    target_compile_options(OpenSoundAPO PRIVATE -Wall -Wextra -O2)
    # Static runtime so audiodg.exe loads OpenSoundAPO.dll with zero external MinGW runtime DLLs
    target_link_options(OpenSoundAPO PRIVATE
        -static
        -static-libgcc
        -static-libstdc++
        -Wl,--kill-at
    )
    target_link_libraries(OpenSoundAPO PRIVATE ole32 advapi32 uuid)
endif()
