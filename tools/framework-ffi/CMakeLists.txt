cmake_minimum_required(VERSION 3.16)
project(zenjpegxs_framework_ffi LANGUAGES CXX)
if(NOT XS_REFERENCE OR NOT XS_RUST_LIBRARY OR NOT XS_C_LIBRARY)
    message(FATAL_ERROR "Set XS_REFERENCE, XS_RUST_LIBRARY and XS_C_LIBRARY to the pinned source and libraries")
endif()
find_package(Python3 REQUIRED COMPONENTS Interpreter)
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/../upstream-tests/blocking-api.h"
    "${CMAKE_CURRENT_SOURCE_DIR}/../upstream-tests/rust-kernels.h")
execute_process(COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/generate-transport.py"
    "${CMAKE_CURRENT_SOURCE_DIR}/../upstream-tests" "${CMAKE_CURRENT_BINARY_DIR}"
    COMMAND_ERROR_IS_FATAL ANY)
add_library(zenjpegxs-framework SHARED bridge.cc)
set_target_properties(zenjpegxs-framework PROPERTIES CXX_STANDARD 17 CXX_STANDARD_REQUIRED ON)
target_include_directories(zenjpegxs-framework PRIVATE "${XS_REFERENCE}/Source/API" "${CMAKE_CURRENT_BINARY_DIR}")
target_compile_options(zenjpegxs-framework PRIVATE -Wall -Wextra -Werror)
target_link_libraries(zenjpegxs-framework PRIVATE "${XS_RUST_LIBRARY}" "${XS_C_LIBRARY}" pthread dl m)
