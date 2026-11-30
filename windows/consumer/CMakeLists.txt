# 装配Windows宿主、Flutter和系统资源测试及安装消费者。 / Assemble Windows hosts, Flutter and system resources to test and install consumers.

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
set(CITIZENSDK_TEST_SOURCE_citizensdk_cng_test "${CMAKE_CURRENT_LIST_DIR}/../security/cng.cc")
set(CITIZENSDK_TEST_SOURCE_citizensdk_directory_test "${CMAKE_CURRENT_LIST_DIR}/../host/directory.cc")
set(CITIZENSDK_TEST_SOURCE_citizensdk_auth_test "${CMAKE_CURRENT_LIST_DIR}/../security/auth.cc")

# 独立安装消费者提前返回：不得落入下方重新编译 Host 的合同测试分支。 / Independent installation consumer returns in advance: do not fall into the contract test branch of the recompiled Host below.
if(CMAKE_SOURCE_DIR STREQUAL CMAKE_CURRENT_SOURCE_DIR)
  project(CitizenSDKConsumer LANGUAGES C CXX)
  include(consumer.cmake)
  return()
endif()

# 只编译正式 Host 源码，不复制测试专用的存储、钱包或 CNG 实现。 / Only compile the official Host source code, and do not copy the test-specific storage, wallet or CNG implementation.
file(REAL_PATH "${CMAKE_CURRENT_LIST_DIR}/.." CITIZENSDK_WINDOWS_TEST_SOURCE_DIR)
set(CITIZENSDK_TEST_WORK_DIR "" CACHE PATH "Task-exclusive central Windows test state root")
if(CITIZENSDK_TEST_WORK_DIR STREQUAL "" OR
   NOT IS_ABSOLUTE "${CITIZENSDK_TEST_WORK_DIR}" OR
   CITIZENSDK_TEST_WORK_DIR MATCHES "^[A-Za-z]:[/\\\\]?$" OR
   (EXISTS "${CITIZENSDK_TEST_WORK_DIR}" AND NOT IS_DIRECTORY "${CITIZENSDK_TEST_WORK_DIR}"))
  message(FATAL_ERROR "CITIZENSDK_TEST_WORK_DIR must name a task-exclusive absolute directory")
endif()
# Flutter测试编译正式资源适配层，运行态连接安装的Host/Core； / Flutter tests and compiles the formal resource adaptation layer, and the host/Core installed in the running state;
# 原生Host测试仍走下方分支，钱包输入直接调用Core。 / The native Host test still goes to the lower branch, and the wallet input directly calls Core.
if(TARGET citizen_sdk_plugin)
  set(CITIZENSDK_WINDOWS_FLUTTER_CONTRACT_TESTS
    citizensdk_codec_test
    citizensdk_environment_test
    citizensdk_sessions_test
    citizensdk_flutter_boundary_test)
  add_library(citizensdk_flutter_tests STATIC
    ${CITIZENSDK_FLUTTER_ADAPTER_SOURCES})
  citizensdk_configure_flutter_target(citizensdk_flutter_tests)
  # 仅测试夹具读取 SID/DACL；生产插件不增加这项测试专用依赖。 / Only test fixtures read SID/DACL; production plug-ins do not add this test-specific dependency.
  target_link_libraries(citizensdk_flutter_tests PUBLIC advapi32)
  foreach(test_name IN LISTS CITIZENSDK_WINDOWS_FLUTTER_CONTRACT_TESTS)
    add_executable(${test_name} "${CITIZENSDK_TEST_SOURCE_${test_name}}")
    citizensdk_configure_flutter_target(${test_name})
    target_link_libraries(${test_name} PRIVATE citizensdk_flutter_tests)
    target_compile_definitions(${test_name} PRIVATE
      CITIZENSDK_WINDOWS_TEST_SOURCE_DIR="${CITIZENSDK_WINDOWS_TEST_SOURCE_DIR}")
    # 合同断言不能被 Release 的 NDEBUG 删除。 / Contract assertions cannot be deleted by NDEBUG of Release.
    target_compile_options(${test_name} PRIVATE /UNDEBUG)
    foreach(_library CitizenSDK::Core CitizenSDK::Host)
      add_custom_command(TARGET ${test_name} POST_BUILD
        COMMAND ${CMAKE_COMMAND} -E copy_if_different
        "$<TARGET_FILE:${_library}>" "$<TARGET_FILE_DIR:${test_name}>")
    endforeach()
    # 官方 flutter 是 INTERFACE target，DLL 路径来自 Flutter 的固定导出变量。 / The official flutter is the INTERFACE target, and the DLL path comes from the fixed export variable of Flutter.
    add_custom_command(TARGET ${test_name} POST_BUILD
      COMMAND ${CMAKE_COMMAND} -E copy_if_different
      "${FLUTTER_LIBRARY}" "$<TARGET_FILE_DIR:${test_name}>")
    add_test(NAME ${test_name} COMMAND ${test_name})
    set_tests_properties(${test_name} PROPERTIES TIMEOUT 60
      LABELS "CitizenSDK;WindowsFlutter;Contract"
      ENVIRONMENT "CITIZENSDK_TEST_WORK_DIR=${CITIZENSDK_TEST_WORK_DIR}")
  endforeach()
  # 只汇总正式插件和原测试目标，保留官方Flutter依赖，不构建消费App主程序。 / Only summarize the official plug-in and the original test target, retain the official Flutter dependence, and do not build the main program of the consumer App.
  add_custom_target(citizensdk_flutter_test
    DEPENDS citizen_sdk_plugin ${CITIZENSDK_WINDOWS_FLUTTER_CONTRACT_TESTS})
  return()
endif()

# 最终目录由测试使用的生产 Directory 创建并验证 SID/DACL，不使用 CMake mkdir。 / The final directory is created and verified by the production Directory used by the test, and SID/DACL is not used with the use of CMake mkdir.
set(_host_sources)
foreach(_source IN LISTS CITIZENSDK_HOST_SOURCES)
  get_filename_component(_source "${_source}" ABSOLUTE BASE_DIR "${CMAKE_CURRENT_LIST_DIR}/..")
  list(APPEND _host_sources "${_source}")
endforeach()
add_library(citizensdk_tests STATIC ${_host_sources})
target_include_directories(citizensdk_tests PUBLIC "${CMAKE_CURRENT_LIST_DIR}/../../core/cpp")
target_compile_features(citizensdk_tests PUBLIC cxx_std_17)
target_compile_definitions(citizensdk_tests PUBLIC
  WIN32_LEAN_AND_MEAN NOMINMAX UNICODE _UNICODE _WIN32_WINNT=0x0A00 CITIZENSDK_HOST_BUILDING=1)
target_compile_definitions(citizensdk_tests PRIVATE
  CITIZENSDK_HOST_VERSION="${PROJECT_VERSION}" CITIZENSDK_SQLITE_TEST_DIAGNOSTICS=1
  CITIZENSDK_HOST_TEST_DIAGNOSTICS=1)
target_include_directories(citizensdk_tests PUBLIC
  "${CMAKE_CURRENT_LIST_DIR}/.."  
  "${PROJECT_BINARY_DIR}/public" "${CITIZENSDK_CORE_INCLUDE_DIR}" "${CITIZENSDK_SQLITE_INCLUDE_DIR}"
  "${CITIZENSDK_INTERNAL_INCLUDE_DIR}")
target_compile_options(citizensdk_tests PRIVATE /W4 /permissive- /utf-8 /EHsc
  $<$<BOOL:${CITIZENSDK_WARNINGS_AS_ERRORS}>:/WX>)
target_link_libraries(citizensdk_tests PUBLIC CitizenSDK::Core CitizenSDK::Qr
  "${CITIZENSDK_SQLITE_ARCHIVE}" winbio ncrypt bcrypt tbs advapi32 user32 gdi32 comctl32 ntdll wtsapi32 mf mfplat mfreadwrite mfuuid ole32 windowscodecs)

set(CITIZENSDK_WINDOWS_CONTRACT_TESTS
  citizensdk_assets_test
  citizensdk_directory_test
  citizensdk_sqlite_test
  citizensdk_vault_test
  citizensdk_boundary_test
  citizensdk_cng_test
  citizensdk_auth_test
  citizensdk_wallet_test)
foreach(test_name IN LISTS CITIZENSDK_WINDOWS_CONTRACT_TESTS)
  add_executable(${test_name} "${CITIZENSDK_TEST_SOURCE_${test_name}}")
  target_link_libraries(${test_name} PRIVATE citizensdk_tests)
  target_compile_definitions(${test_name} PRIVATE
    CITIZENSDK_WINDOWS_TEST_SOURCE_DIR="${CITIZENSDK_WINDOWS_TEST_SOURCE_DIR}"
    CITIZENSDK_WINDOWS_TEST_PUBLIC_HEADER_DIR="${CITIZENSDK_CORE_INCLUDE_DIR}")
  # Release 默认的 NDEBUG 必须撤销，否则 assert 会被静默删除。 / The default NDEBUG of Release must be canceled, otherwise assert will be silently deleted.
  target_compile_options(${test_name} PRIVATE /UNDEBUG /W4 /permissive- /utf-8 /EHsc
    $<$<BOOL:${CITIZENSDK_WARNINGS_AS_ERRORS}>:/WX>)
  add_custom_command(TARGET ${test_name} POST_BUILD COMMAND ${CMAKE_COMMAND} -E copy_if_different
    "${CITIZENSDK_CORE_LIBRARY}" "$<TARGET_FILE_DIR:${test_name}>")
  add_test(NAME ${test_name} COMMAND ${test_name})
  set_tests_properties(${test_name} PROPERTIES TIMEOUT 120
    LABELS "CitizenSDK;WindowsHost;Contract"
    ENVIRONMENT "CITIZENSDK_TEST_WORK_DIR=${CITIZENSDK_TEST_WORK_DIR}")
endforeach()

# 两平台运行同一份共同C++行为测试。 / The two platforms run the same common C++ behavior test.
add_executable(citizensdk_cpp_test "${CMAKE_CURRENT_LIST_DIR}/../../lib/test/cpp.cc")
target_compile_features(citizensdk_cpp_test PRIVATE cxx_std_17)
target_link_libraries(citizensdk_cpp_test PRIVATE citizensdk_tests)
target_compile_options(citizensdk_cpp_test PRIVATE /UNDEBUG /W4 /WX)
add_test(NAME citizensdk_cpp_test COMMAND citizensdk_cpp_test)

target_include_directories(citizensdk_cpp_test PRIVATE "${CITIZENSDK_SQLITE_INCLUDE_DIR}" )
set_tests_properties(citizensdk_cpp_test PROPERTIES TIMEOUT 120 LABELS "CitizenSDK;WindowsHost;Contract" ENVIRONMENT "CITIZENSDK_TEST_WORK_DIR=${CITIZENSDK_TEST_WORK_DIR}")

add_custom_command(TARGET citizensdk_cpp_test POST_BUILD COMMAND ${CMAKE_COMMAND} -E copy_if_different "${CITIZENSDK_CORE_LIBRARY}" "$<TARGET_FILE_DIR:citizensdk_cpp_test>")

# 硬件授权必须显式隔离选择；未执行由CTest记为Skipped，不能作为通过。 / Hardware authorization must be explicitly isolated and selected; if it is not executed, it will be recorded as Skipped by CTest and cannot be passed.
add_test(NAME citizensdk_cng_hardware_test COMMAND citizensdk_cng_test --hardware)
set_tests_properties(citizensdk_cng_hardware_test PROPERTIES TIMEOUT 120 SKIP_RETURN_CODE 77
  LABELS "CitizenSDK;Hardware"
  ENVIRONMENT "CITIZENSDK_TEST_WORK_DIR=${CITIZENSDK_TEST_WORK_DIR}")

# C++只直接消费唯一Core C ABI；两实际宿主运行同一合同正文。 / C++ only consumes the only Core C ABI directly; the two actual hosts run the same contract text.
add_executable(citizensdk_core_test "${CMAKE_CURRENT_LIST_DIR}/../../core/tests/cpp/contracts.cc")
target_compile_features(citizensdk_core_test PRIVATE cxx_std_17)
target_link_libraries(citizensdk_core_test PRIVATE CitizenSDK::Host)
target_compile_options(citizensdk_core_test PRIVATE /UNDEBUG /W4 /WX)
add_test(NAME citizensdk_core_test COMMAND citizensdk_core_test)
