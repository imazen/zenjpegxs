cmake_minimum_required(VERSION 3.19)
project(zenjpegxs_upstream_tests LANGUAGES C CXX)
if(NOT IS_DIRECTORY "${XS_REFERENCE}" OR NOT EXISTS "${XS_RUST_LIBRARY}")
    message(FATAL_ERROR "Supply XS_REFERENCE (pristine source) and XS_RUST_LIBRARY (test staticlib)")
endif()
set(BUILD_TESTING ON CACHE BOOL "" FORCE)
set(BUILD_APPS OFF CACHE BOOL "" FORCE)
set(NATIVE OFF CACHE BOOL "" FORCE)
set(JPEGXS_LTO OFF CACHE BOOL "" FORCE)
set(CMAKE_INTERPROCEDURAL_OPTIMIZATION OFF)
set(CMAKE_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin" CACHE PATH "Adapter test output" FORCE)
add_subdirectory("${XS_REFERENCE}" reference)

# Include original fixture bodies verbatim in an overlay translation unit. Only
# candidate function pointers change; C expected values/reference calls stay C.
get_target_property(xs_sources SvtJpegxsUnitTests SOURCES)
foreach(family Quant Dequant DwtLine DwtVerticalLine IdwtLine Nlt UnPack FormatConvert)
    list(REMOVE_ITEM xs_sources "${XS_REFERENCE}/tests/UnitTests/Test${family}.cc")
    list(APPEND xs_sources "${CMAKE_CURRENT_SOURCE_DIR}/${family}.cc")
endforeach()
set_property(TARGET SvtJpegxsUnitTests PROPERTY SOURCES "${xs_sources}")
find_package(Python3 REQUIRED COMPONENTS Interpreter)
execute_process(COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/generate.py"
    "${XS_REFERENCE}" "${CMAKE_CURRENT_BINARY_DIR}"
    COMMAND_ERROR_IS_FATAL ANY)
execute_process(COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/generate_colour.py"
    "${XS_REFERENCE}" "${CMAKE_CURRENT_BINARY_DIR}"
    COMMAND_ERROR_IS_FATAL ANY)
execute_process(COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/generate_counts.py"
    "${XS_REFERENCE}" "${CMAKE_CURRENT_BINARY_DIR}"
    COMMAND_ERROR_IS_FATAL ANY)
execute_process(COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/generate_topology.py"
    "${XS_REFERENCE}" "${CMAKE_CURRENT_BINARY_DIR}"
    COMMAND_ERROR_IS_FATAL ANY)
execute_process(COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/generate_entropy.py"
    "${XS_REFERENCE}" "${CMAKE_CURRENT_BINARY_DIR}"
    COMMAND_ERROR_IS_FATAL ANY)
execute_process(COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/generate_integration.py"
    "${XS_REFERENCE}" "${CMAKE_CURRENT_BINARY_DIR}"
    COMMAND_ERROR_IS_FATAL ANY)
execute_process(COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/generate_vlc.py"
    "${XS_REFERENCE}" "${CMAKE_CURRENT_BINARY_DIR}"
    COMMAND_ERROR_IS_FATAL ANY)
execute_process(COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/generate_unpack.py"
    "${XS_REFERENCE}" "${CMAKE_CURRENT_BINARY_DIR}"
    COMMAND_ERROR_IS_FATAL ANY)
execute_process(COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/generate_validation.py"
    "${XS_REFERENCE}" "${CMAKE_CURRENT_BINARY_DIR}"
    COMMAND_ERROR_IS_FATAL ANY)
get_target_property(xs_sources SvtJpegxsUnitTests SOURCES)
foreach(pair Decoder ReateControl BitstreamReadWrite DwtFrame InvDwtFrame DwtIdwt IDWT53 MctEnc GcStageProcess Pi Pack Lossless ProfileLevel FourComponentAlpha MsbAligned ColorTransform VariableLengthCoding SliceSync ApiValidation)
    list(REMOVE_ITEM xs_sources "${XS_REFERENCE}/tests/UnitTests/Test${pair}.cc")
endforeach()
list(APPEND xs_sources "${CMAKE_CURRENT_BINARY_DIR}/RustDecoder.cc"
    "${CMAKE_CURRENT_SOURCE_DIR}/main.cc"
    "${CMAKE_CURRENT_BINARY_DIR}/RustSearch.cc" "${CMAKE_CURRENT_BINARY_DIR}/RustBitstream.cc"
    "${CMAKE_CURRENT_BINARY_DIR}/RustDwtFrame.cc" "${CMAKE_CURRENT_BINARY_DIR}/RustInvDwtFrame.cc"
    "${CMAKE_CURRENT_BINARY_DIR}/RustDwtIdwt.cc" "${CMAKE_CURRENT_BINARY_DIR}/RustIdwt53.cc"
    "${CMAKE_CURRENT_BINARY_DIR}/RustMctEnc.cc" "${CMAKE_CURRENT_BINARY_DIR}/RustCounts.cc"
    "${CMAKE_CURRENT_BINARY_DIR}/RustTopology.cc" "${CMAKE_CURRENT_BINARY_DIR}/RustPack.cc"
    "${CMAKE_CURRENT_BINARY_DIR}/RustLossless.cc" "${CMAKE_CURRENT_BINARY_DIR}/RustProfile.cc"
    "${CMAKE_CURRENT_BINARY_DIR}/RustAlpha.cc" "${CMAKE_CURRENT_BINARY_DIR}/RustMsb.cc"
    "${CMAKE_CURRENT_BINARY_DIR}/RustColour.cc" "${CMAKE_CURRENT_BINARY_DIR}/RustVlc.cc"
    "${CMAKE_CURRENT_BINARY_DIR}/RustSliceSync.cc" "${CMAKE_CURRENT_BINARY_DIR}/RustValidation.cc")
set_property(TARGET SvtJpegxsUnitTests PROPERTY SOURCES "${xs_sources}")
target_include_directories(SvtJpegxsUnitTests PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}" "${CMAKE_CURRENT_BINARY_DIR}")
target_link_libraries(SvtJpegxsUnitTests PRIVATE "${XS_RUST_LIBRARY}" ${CMAKE_DL_LIBS} pthread m)
