# 装配Linux宿主、Flutter和平台资源测试及安装消费者验收。 / Assemble Linux host, Flutter and platform resource testing and installation consumer acceptance.

cmake_minimum_required(VERSION 3.24)

set(CITIZENSDK_TEST_SOURCE_citizensdk_assets_test "${CMAKE_CURRENT_LIST_DIR}/../host/assets.cc")
set(CITIZENSDK_TEST_SOURCE_citizensdk_environment_test "${CMAKE_CURRENT_LIST_DIR}/../flutter/environment.cc")
set(CITIZENSDK_TEST_SOURCE_citizensdk_codec_test "${CMAKE_CURRENT_LIST_DIR}/../flutter/codec.cc")
set(CITIZENSDK_TEST_SOURCE_citizensdk_flutter_boundary_test "${CMAKE_CURRENT_LIST_DIR}/../flutter/boundary.cc")
set(CITIZENSDK_TEST_SOURCE_citizensdk_sessions_test "${CMAKE_CURRENT_LIST_DIR}/../flutter/sessions.cc")
set(CITIZENSDK_TEST_SOURCE_citizensdk_boundary_test "${CMAKE_CURRENT_LIST_DIR}/../security/boundary.cc")
set(CITIZENSDK_TEST_SOURCE_citizensdk_vault_test "${CMAKE_CURRENT_LIST_DIR}/../security/vault.cc")
set(CITIZENSDK_TEST_SOURCE_citizensdk_wallet_test "${CMAKE_CURRENT_LIST_DIR}/../security/wallet.cc")
set(CITIZENSDK_TEST_SOURCE_citizensdk_sqlite_test "${CMAKE_CURRENT_LIST_DIR}/../database/tests.cc")
set(CITIZENSDK_TEST_SOURCE_citizensdk_tpm_test "${CMAKE_CURRENT_LIST_DIR}/../security/tpm.cc")

# 独立消费者只从本轮安装前缀取得公开头与双库；提前返回，绝不落入 / Independent consumers can only get the public header and double library from this round of installation prefix; return in advance and never fall into
# 下方 Host 内部合同测试的生产源码编译分支。 / Below is the production source code compilation branch of the Host internal contract test.
if(CMAKE_SOURCE_DIR STREQUAL CMAKE_CURRENT_SOURCE_DIR)
  project(CitizenSDKConsumer LANGUAGES C CXX)
  include(consumer.cmake)
  return()
endif()

# Linux 合同测试直接编译与正式 Host 相同的生产源码；不维护测试专用实现。 / Linux contract test directly compiles the same production source code as the official Host; no maintenance of test-specific implementation.
find_package(Threads REQUIRED)

# 测试状态必须由调用方放进本次任务独占的源码外构建目录。 / The test status must be put into the out-of-source construction directory exclusive to this task by the caller.
# 此处只消费一个已存在、绝对且非根的目录；测试 helper 会在运行时再次 / Only one existing, absolute and non-root directory is consumed here; the test helper will run again
# 逐级 no-follow 校验所有权和 0700 权限，并且绝不回退到 /tmp。 / No-follow check ownership and 0700 permissions step by step, and never go back to /tmp.
set(CITIZENSDK_TEST_WORK_DIR "" CACHE PATH
  "Required task-exclusive CitizenSDK test root outside the source tree")
if(CITIZENSDK_TEST_WORK_DIR STREQUAL "" OR
   NOT IS_ABSOLUTE "${CITIZENSDK_TEST_WORK_DIR}" OR
   CITIZENSDK_TEST_WORK_DIR STREQUAL "/" OR
   NOT IS_DIRECTORY "${CITIZENSDK_TEST_WORK_DIR}")
  message(FATAL_ERROR
    "CITIZENSDK_TEST_WORK_DIR must be an existing task-exclusive absolute directory")
endif()

# Flutter路径复用同一无UI适配层；钱包输入回归直接调用唯一Core。 / Flutter path reuses the same no-UI adaptation layer; wallet input regression testing directly calls the only Core.
# 运行态只链接同版Host/Core，不编译退役窗口校验器或下载测试框架。 / The running state only links the same version of Host/Core, and does not compile the retired window checker or download the test framework.
if(TARGET citizen_sdk_plugin)
  set(CITIZENSDK_LINUX_FLUTTER_CONTRACT_TESTS
    citizensdk_codec_test
    citizensdk_sessions_test
    citizensdk_environment_test
    citizensdk_flutter_boundary_test
  )
  add_library(citizensdk_flutter_tests STATIC
    ${CITIZENSDK_FLUTTER_ADAPTER_SOURCES})
  target_compile_features(citizensdk_flutter_tests PUBLIC cxx_std_17)
  target_compile_definitions(citizensdk_flutter_tests PRIVATE FLUTTER_PLUGIN_IMPL)
  # 测试支持库复编正式插件源码，直接继承同一生成头目录，不复制插件头或另建路径。 / The test support library reproduces the official plug-in source code, directly inherits the same generation header directory, and does not copy the plug-in header or build a separate path.
  target_include_directories(citizensdk_flutter_tests PUBLIC
    "$<TARGET_PROPERTY:citizen_sdk_plugin,INTERFACE_INCLUDE_DIRECTORIES>"
    "${CMAKE_CURRENT_LIST_DIR}/.." "${CMAKE_CURRENT_LIST_DIR}/../../core/cpp")
  target_link_libraries(citizensdk_flutter_tests PUBLIC
    flutter CitizenSDK::Host Threads::Threads)
  target_compile_options(citizensdk_flutter_tests PRIVATE
    -Wall -Wextra -Wpedantic -Wconversion -Wsign-conversion
    $<$<BOOL:${CITIZENSDK_WARNINGS_AS_ERRORS}>:-Werror>)
  foreach(test_name IN LISTS CITIZENSDK_LINUX_FLUTTER_CONTRACT_TESTS)
    add_executable(${test_name} "${CITIZENSDK_TEST_SOURCE_${test_name}}")
    target_link_libraries(${test_name} PRIVATE citizensdk_flutter_tests)
    target_compile_definitions(${test_name} PRIVATE
      CITIZENSDK_LINUX_TEST_SOURCE_DIR="${CMAKE_CURRENT_LIST_DIR}/..")
    target_compile_options(${test_name} PRIVATE
      -UNDEBUG -Wall -Wextra -Wpedantic -Wconversion -Wsign-conversion
      $<$<BOOL:${CITIZENSDK_WARNINGS_AS_ERRORS}>:-Werror>)
    add_test(NAME ${test_name} COMMAND ${test_name})
    set_tests_properties(${test_name} PROPERTIES
      TIMEOUT 30 LABELS "CitizenSDK;LinuxFlutter;Contract"
      ENVIRONMENT "CITIZENSDK_TEST_WORK_DIR=${CITIZENSDK_TEST_WORK_DIR}")
  endforeach()
  # 只汇总正式插件和原测试目标，保留官方Flutter依赖，不构建消费App主程序。 / Only summarize the official plug-in and the original test target, retain the official Flutter dependence, and do not build the main program of the consumer App.
  add_custom_target(citizensdk_flutter_test
    DEPENDS citizen_sdk_plugin ${CITIZENSDK_LINUX_FLUTTER_CONTRACT_TESTS})
  return()
endif()

set(CITIZENSDK_LINUX_HOST_TEST_SOURCES
  ../host/host.cc
  "${CMAKE_CURRENT_LIST_DIR}/../../core/cpp/host.cc"
  "${CMAKE_CURRENT_LIST_DIR}/../../core/cpp/resource.cc"
  ../security/security.cc
  ../database/sqlite.cc
  ../camera/camera.cc
)

add_library(citizensdk_tests STATIC
  ${CITIZENSDK_LINUX_HOST_TEST_SOURCES}
)
target_include_directories(citizensdk_tests PUBLIC "${CMAKE_CURRENT_LIST_DIR}/../../core/cpp")
target_compile_features(citizensdk_tests PUBLIC cxx_std_17)
# SQLite扩展错误码只在此测试支持库中输出，正式Host目标不启用。 / The SQLite extension error code is only output in this test support library, and the official Host target is not enabled.
target_compile_definitions(citizensdk_tests PRIVATE
  _GNU_SOURCE=1
  CITIZENSDK_HOST_BUILDING=1
  CITIZENSDK_SQLITE_TEST_DIAGNOSTICS=1
  CITIZENSDK_ENABLE_QR_CAPTURE=$<BOOL:${CITIZENSDK_ENABLE_QR_CAPTURE}>
  CITIZENSDK_HOST_VERSION="${PROJECT_VERSION}"
)
target_include_directories(citizensdk_tests
  PUBLIC
    "${CMAKE_CURRENT_LIST_DIR}/.."
     
    "${PROJECT_BINARY_DIR}/public"
    "${CITIZENSDK_CORE_INCLUDE_DIR}"
    "${CITIZENSDK_INTERNAL_INCLUDE_DIR}"
  PRIVATE
    "${CITIZENSDK_SQLITE_INCLUDE_DIR}"
    "${CITIZENSDK_OPENSSL_INCLUDE_DIR}"
    "${CITIZENSDK_TSS2_INCLUDE_DIR}"
)
target_link_libraries(citizensdk_tests PUBLIC
  CitizenSDK::Core
  CitizenSDK::Qr
  "$<LINK_GROUP:RESCAN,${CITIZENSDK_SQLITE_ARCHIVE},${CITIZENSDK_CRYPTO_ARCHIVE},${CITIZENSDK_TSS2_ESYS_ARCHIVE},${CITIZENSDK_TSS2_MU_ARCHIVE},${CITIZENSDK_TSS2_SYS_ARCHIVE},${CITIZENSDK_TSS2_RC_ARCHIVE},${CITIZENSDK_TSS2_TCTI_DEVICE_ARCHIVE}>"
  PkgConfig::GLIB
  Threads::Threads
  ${CMAKE_DL_LIBS}
)
if(CITIZENSDK_ENABLE_QR_CAPTURE)
  target_link_libraries(citizensdk_tests PUBLIC PkgConfig::GTK3 PkgConfig::GSTREAMER)
endif()
target_compile_options(citizensdk_tests PRIVATE
  -Wall -Wextra -Wpedantic -Wconversion -Wsign-conversion
  $<$<BOOL:${CITIZENSDK_WARNINGS_AS_ERRORS}>:-Werror>
)

set(CITIZENSDK_LINUX_CONTRACT_TESTS
  citizensdk_assets_test
  citizensdk_sqlite_test
  citizensdk_vault_test
  citizensdk_boundary_test
  citizensdk_tpm_test
  citizensdk_wallet_test
)

foreach(test_name IN LISTS CITIZENSDK_LINUX_CONTRACT_TESTS)
  add_executable(${test_name} "${CITIZENSDK_TEST_SOURCE_${test_name}}")
  target_link_libraries(${test_name} PRIVATE citizensdk_tests)
  target_compile_features(${test_name} PRIVATE cxx_std_17)
  # 用例会直接包含 Host 内部合同头；第三方 include 仍只对测试目标可见， / The use case will directly include the host internal contract header; third-party include is still only visible to the test target,
  # 不会扩大已安装的 C/C++ 公开表面。 / The installed C/C++ public surface will not be expanded.
  target_include_directories(${test_name} PRIVATE
    "${CITIZENSDK_SQLITE_INCLUDE_DIR}"
    "${CITIZENSDK_OPENSSL_INCLUDE_DIR}"
    "${CITIZENSDK_TSS2_INCLUDE_DIR}"
  )
  target_compile_definitions(${test_name} PRIVATE
    CITIZENSDK_LINUX_TEST_SOURCE_DIR="${CMAKE_CURRENT_LIST_DIR}/.."
    CITIZENSDK_LINUX_PUBLIC_INCLUDE_DIR="${CITIZENSDK_CORE_INCLUDE_DIR}"
    CITIZENSDK_ENABLE_QR_CAPTURE=$<BOOL:${CITIZENSDK_ENABLE_QR_CAPTURE}>
  )
  target_compile_options(${test_name} PRIVATE
    # 主流程以 Release 构建 Host；合同测试必须显式撤销 CMake Release 的 / The main process builds Host with Release; the contract test must explicitly revoke CMake Release's
    # `-DNDEBUG`，否则标准 assert 会被静默编译为空操作。 / `-DNDEBUG`, otherwise the standard assert will be silently compiled into an empty operation.
    -UNDEBUG
    -Wall -Wextra -Wpedantic -Wconversion -Wsign-conversion
    $<$<BOOL:${CITIZENSDK_WARNINGS_AS_ERRORS}>:-Werror>
  )
  add_test(NAME ${test_name} COMMAND ${test_name})
  set_tests_properties(${test_name} PROPERTIES
    TIMEOUT 30
    LABELS "CitizenSDK;LinuxHost;Contract"
    ENVIRONMENT "CITIZENSDK_TEST_WORK_DIR=${CITIZENSDK_TEST_WORK_DIR}"
  )
endforeach()

set_tests_properties(
  citizensdk_sqlite_test
  PROPERTIES TIMEOUT 90
)

# 两平台运行同一份共同C++行为测试。 / The two platforms run the same common C++ behavior test.
add_executable(citizensdk_cpp_test "${CMAKE_CURRENT_LIST_DIR}/../../lib/test/cpp.cc")
target_compile_features(citizensdk_cpp_test PRIVATE cxx_std_17)
target_link_libraries(citizensdk_cpp_test PRIVATE citizensdk_tests)
target_compile_options(citizensdk_cpp_test PRIVATE -UNDEBUG -Wall -Wextra -Werror)
add_test(NAME citizensdk_cpp_test COMMAND citizensdk_cpp_test)

target_include_directories(citizensdk_cpp_test PRIVATE "${CITIZENSDK_SQLITE_INCLUDE_DIR}" "${CITIZENSDK_OPENSSL_INCLUDE_DIR}")
set_tests_properties(citizensdk_cpp_test PROPERTIES TIMEOUT 120 LABELS "CitizenSDK;LinuxHost;Contract" ENVIRONMENT "CITIZENSDK_TEST_WORK_DIR=${CITIZENSDK_TEST_WORK_DIR}")

# C++只直接消费唯一Core C ABI；两实际宿主运行同一合同正文。 / C++ only consumes the only Core C ABI directly; the two actual hosts run the same contract text.
add_executable(citizensdk_core_test "${CMAKE_CURRENT_LIST_DIR}/../../core/tests/cpp/contracts.cc")
target_compile_features(citizensdk_core_test PRIVATE cxx_std_17)
target_link_libraries(citizensdk_core_test PRIVATE CitizenSDK::Host)
target_compile_options(citizensdk_core_test PRIVATE -UNDEBUG -Wall -Wextra -Werror)
add_test(NAME citizensdk_core_test COMMAND citizensdk_core_test)

# 硬件组仅使用明确授权的隔离TPM；未执行保持Skipped。 / The hardware group only uses explicitly authorized isolated TPM; it is not executed to keep Skipped.
add_test(NAME citizensdk_tpm_hardware_test COMMAND citizensdk_vault_test --hardware)
set_tests_properties(citizensdk_tpm_hardware_test PROPERTIES TIMEOUT 120 SKIP_RETURN_CODE 77 LABELS "CitizenSDK;Hardware")
