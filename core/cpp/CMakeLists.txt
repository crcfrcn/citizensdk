# 构建二维码图像库及真实编码解码测试目标。 / Build a QR code image library and real encoding and decoding test targets.

cmake_minimum_required(VERSION 3.24)
project(CitizenSDKQr LANGUAGES C CXX)

set(CITIZENSDK_ZXING_SOURCE_DIR "" CACHE PATH "Official complete ZXing-C++ source directory")
option(CITIZENSDK_QR_TESTS "Build CitizenSDK QR image round-trip test" OFF)

if(NOT IS_ABSOLUTE "${CITIZENSDK_ZXING_SOURCE_DIR}" OR
   NOT EXISTS "${CITIZENSDK_ZXING_SOURCE_DIR}/core/src/ZXingC.h")
  message(FATAL_ERROR "CITIZENSDK_ZXING_SOURCE_DIR must be the complete official ZXing-C++ 3.1.1 source")
endif()

# 来源由本产品工作流按官方版本获取，CMake只检查实际编译接口。 / The source is obtained from the official version of the product workflow, and CMake only checks the actual compilation interface.
file(READ "${CITIZENSDK_ZXING_SOURCE_DIR}/core/CMakeLists.txt" _citizensdk_zxing_core)
if(NOT _citizensdk_zxing_core MATCHES "project \\(ZXing VERSION \"3\\.1\\.1\"\\)")
  message(FATAL_ERROR "CitizenSDK requires ZXing-C++ exactly 3.1.1")
endif()

set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
set(ZXING_READERS ON CACHE BOOL "" FORCE)
set(ZXING_WRITERS NEW CACHE STRING "" FORCE)
set(ZXING_C_API ON CACHE BOOL "" FORCE)
set(ZXING_USE_BUNDLED_ZINT ON CACHE BOOL "" FORCE)
set(ZXING_EXAMPLES OFF CACHE BOOL "" FORCE)
set(ZXING_BLACKBOX_TESTS OFF CACHE BOOL "" FORCE)
set(ZXING_UNIT_TESTS OFF CACHE BOOL "" FORCE)
foreach(_citizensdk_option EXAMPLES_QT TEST_DOTNET TEST_GO TEST_INSTALL PYTHON_MODULE CLANG_TIDY EXPERIMENTAL_API)
  set(ZXING_${_citizensdk_option} OFF CACHE BOOL "" FORCE)
endforeach()
set(ZXING_ENABLE_QRCODE ON CACHE BOOL "" FORCE)
# 本产品只接受 QR Code；只关闭上游公开构建选项，不修改上游源码。 / This product only accepts QR Code; only the upstream public construction option is closed, and the upstream source code is not modified.
foreach(_citizensdk_format 1D AZTEC DATAMATRIX MAXICODE PDF417)
  set(ZXING_ENABLE_${_citizensdk_format} OFF CACHE BOOL "" FORCE)
endforeach()
set(ZXING_DEPENDENCIES LOCAL CACHE STRING "" FORCE)

# 上游根工程会随 C API 无条件构建 C 示例并拉入 stb。直接使用其独立 core / The upstream root project will unconditionally build a C example with C API and pull it into stb. Directly use its independent core
# 工程即可保留同一 C API/编解码实现，不引入示例、图片文件库或在线下载。 / The project can retain the same C API/coding and decoding implementation without introducing examples, picture files or online downloads.
add_subdirectory("${CITIZENSDK_ZXING_SOURCE_DIR}/core" zxing/core EXCLUDE_FROM_ALL)

# 完整SDK只使用同一静态图像目标。 / The complete SDK only uses the same static image target.
add_library(citizensdk_qr STATIC qr.cc)
add_library(CitizenSDK::Qr ALIAS citizensdk_qr)
target_compile_features(citizensdk_qr PUBLIC cxx_std_17)
# Dart投递为独立组件；完整SDK明确提供同版官方头，图像独立测试无需Dart。 / Dart delivery is an independent component; the complete SDK clearly provides the same version of the official header, and the independent image test does not require Dart.
if(CITIZENSDK_DART_INCLUDE_DIR)
  if(NOT IS_ABSOLUTE "${CITIZENSDK_DART_INCLUDE_DIR}" OR NOT EXISTS "${CITIZENSDK_DART_INCLUDE_DIR}/dart_native_api.h")
    message(FATAL_ERROR "Official Dart SDK native headers are required")
  endif()
  add_library(citizensdk_dart STATIC dart.cc)
  add_library(CitizenSDK::Dart ALIAS citizensdk_dart)
  target_compile_features(citizensdk_dart PUBLIC cxx_std_17)
  target_include_directories(citizensdk_dart PUBLIC "${CMAKE_CURRENT_LIST_DIR}/../../include")
  target_include_directories(citizensdk_dart PRIVATE "${CITIZENSDK_DART_INCLUDE_DIR}")
  set_target_properties(citizensdk_dart PROPERTIES POSITION_INDEPENDENT_CODE ON CXX_VISIBILITY_PRESET hidden)
  if(MSVC)
    target_compile_options(citizensdk_dart PRIVATE /W4 /WX /permissive- /utf-8 /EHsc)
  else()
    target_compile_options(citizensdk_dart PRIVATE -Wall -Wextra -Wpedantic -Wconversion -Wsign-conversion -Werror)
  endif()
endif()
target_include_directories(citizensdk_qr PUBLIC "${CMAKE_CURRENT_LIST_DIR}/../../include")
# ZXing-C++ 是按官方版本准备、只读使用的上游。把它的公开头标为系统头，避免 / ZXing-C++ is a read-only upstream prepared according to the official version. Mark its public header as the system header to avoid
# CitizenSDK 的 -Werror 把上游 3.1.1 自身告警误判成包装层错误；本目标源码的 / CitizenSDK's -Werror misjudges the upstream 3.1.1 self-alarm as a packaging layer error; this target source code's
# -Wall/-Wextra/-Wconversion 仍全部生效。 / -Wall/-Wextra/-Wconversion is still valid.
target_include_directories(citizensdk_qr SYSTEM PRIVATE
  "${CITIZENSDK_ZXING_SOURCE_DIR}/core/src")
target_link_libraries(citizensdk_qr PRIVATE ZXing::ZXing)
set_target_properties(citizensdk_qr PROPERTIES
  CXX_VISIBILITY_PRESET hidden
  C_VISIBILITY_PRESET hidden
  VISIBILITY_INLINES_HIDDEN YES
  POSITION_INDEPENDENT_CODE ON)
if(MSVC)
  target_compile_options(citizensdk_qr PRIVATE /W4 /WX /permissive- /utf-8 /EHsc)
else()
  target_compile_options(citizensdk_qr PRIVATE
    -Wall -Wextra -Wpedantic -Wconversion -Wsign-conversion -Werror)
endif()

if(CITIZENSDK_QR_TESTS)
  enable_testing()
  # 编码和解码归同一真实测试目标，不重复登记。 / Coding and decoding belong to the same real test target without repeated registration.
  add_executable(citizensdk_qr_test ../tests/cpp/encode.cc ../tests/cpp/decode.cc)
  target_compile_features(citizensdk_qr_test PRIVATE cxx_std_17)
  # 同版Dart辅助声明引用SDK公共类型；测试消费同一真实头，不复制声明。 / The same version of Dart auxiliary declaration refers to the SDK public type; the test consumes the same real header and does not copy the statement.
  target_include_directories(citizensdk_qr_test PRIVATE "${CMAKE_CURRENT_LIST_DIR}/../../include")
  target_link_libraries(citizensdk_qr_test PRIVATE citizensdk_qr)
  add_test(NAME citizensdk_qr_test COMMAND citizensdk_qr_test)
endif()
