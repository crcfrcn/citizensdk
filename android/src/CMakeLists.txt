# 连接Android JNI桥、Rust Core和二维码图像库。 / Connect Android JNI bridge, Rust Core and QR code image library.

cmake_minimum_required(VERSION 3.31.6)
project(citizensdk_jni LANGUAGES CXX)

if(NOT ANDROID_ABI STREQUAL "arm64-v8a")
  message(FATAL_ERROR "CitizenSDK Android 2.0.0 supports only arm64-v8a")
endif()
if(NOT DEFINED CITIZENSDK_CORE_DIR)
  message(FATAL_ERROR "CITIZENSDK_CORE_DIR is required")
endif()
if(NOT IS_ABSOLUTE "${CITIZENSDK_ZXING_SOURCE_DIR}")
  message(FATAL_ERROR "CITIZENSDK_ZXING_SOURCE_DIR is required")
endif()
if(NOT IS_ABSOLUTE "${CITIZENSDK_INTERNAL_INCLUDE_DIR}" OR
   NOT EXISTS "${CITIZENSDK_INTERNAL_INCLUDE_DIR}/citizensdk_internal.h")
  message(FATAL_ERROR "SDK build-private declarations are required")
endif()
set(CITIZENSDK_CORE_LIBRARY "${CITIZENSDK_CORE_DIR}/libcitizensdk.so")
if(NOT EXISTS "${CITIZENSDK_CORE_LIBRARY}")
  message(FATAL_ERROR "The staged libcitizensdk.so is missing")
endif()

add_library(citizensdk_core SHARED IMPORTED GLOBAL)
set_target_properties(citizensdk_core PROPERTIES
  IMPORTED_LOCATION "${CITIZENSDK_CORE_LIBRARY}"
)

set(CITIZENSDK_QR_TESTS OFF CACHE BOOL "" FORCE)
set(CITIZENSDK_DART_INCLUDE_DIR "$ENV{CITIZENSDK_FLUTTER_ROOT}/bin/cache/dart-sdk/include")
add_subdirectory("${CMAKE_CURRENT_SOURCE_DIR}/../../core/cpp"
                 "${CMAKE_CURRENT_BINARY_DIR}/qr")

add_library(citizensdk_jni SHARED
  host.cc
  value.cc
  jni.cc
)
target_compile_features(citizensdk_jni PRIVATE cxx_std_17)
target_compile_options(citizensdk_jni PRIVATE
  -Wall -Wextra -Werror -fvisibility=hidden -fvisibility-inlines-hidden
)
target_include_directories(citizensdk_jni PRIVATE
  "${CITIZENSDK_INTERNAL_INCLUDE_DIR}"
  "${CMAKE_CURRENT_SOURCE_DIR}"
  "${CMAKE_CURRENT_SOURCE_DIR}/../../include"
)
target_link_libraries(citizensdk_jni PRIVATE citizensdk_core CitizenSDK::Qr "$<LINK_LIBRARY:WHOLE_ARCHIVE,citizensdk_dart>" android log)

set(CITIZENSDK_JNI_VERSION_SCRIPT
    "${CMAKE_CURRENT_BINARY_DIR}/citizensdk-jni.exports.map")
file(GENERATE OUTPUT "${CITIZENSDK_JNI_VERSION_SCRIPT}" CONTENT
"CITIZENSDK_JNI_2.0 {
  global:
    JNI_OnLoad;
    citizensdk_qr_image_*;
    citizensdk_dart_*;
  local:
    *;
};
")
target_link_options(citizensdk_jni PRIVATE
  "-Wl,--version-script=${CITIZENSDK_JNI_VERSION_SCRIPT}"
  "-Wl,--no-undefined"
)

# 版本脚本只导出JNI注册及6项图像/Dart辅助。不能用exclude-libs隐藏Dart要查找的静态包装符号；148项业务及4项元数据仍只归Core。 / The version script only exports JNI registration and 6 images/Dart assistance. You can't use exclude-libs to hide the static packaging symbols that Dart wants to find; 148 services and 4 metadata still only belong to Core.
set_target_properties(citizensdk_jni PROPERTIES
  CXX_VISIBILITY_PRESET hidden
  VISIBILITY_INLINES_HIDDEN YES
)
