// 以C++17编译并核对SDK公开头文件及ABI声明。 / Compile and check the SDK public header file and ABI declaration with C++17.

#include <cstddef>
#include <type_traits>

#include "citizensdk.h"
#include "citizensdk_host.h"

static_assert(std::is_standard_layout<citizensdk_create_options_t>::value,
              "create must be standard layout");
static_assert(
    std::is_standard_layout<citizensdk_wallet_diagnostic_info_v1_t>::value,
    "wallet diagnostic must be standard layout");
static_assert(std::is_standard_layout<
                  citizensdk_transaction_history_record_info_t>::value,
              "history record must be standard layout");

/* 编译相同的公共函数、结构、偏移量和常量断言 表格为C++17。 共享翻译单元为其选择C++类型特征 功能签名；这个拼写适配器覆盖了直接常数 断言，因此任何消费者合同都不能悄然飘荡。 / Compile the same public function, structure, offset and constant assertion
 * table as C++17. The shared translation unit selects C++ type traits for its
 * function signatures; this one spelling adapter covers the direct constant
 * assertions, so neither consumer contract can silently drift. */
#define _Static_assert static_assert
#include "c.c"

static_assert(sizeof(citizensdk_host_config_v1_t) == 88, "Host ABI3 config");
static_assert(offsetof(citizensdk_host_config_v1_t, country_code) == 24, "Host country");
static_assert(offsetof(citizensdk_host_config_v1_t, network_config) == 40, "Host network");
static_assert(offsetof(citizensdk_host_config_v1_t, isolated_storage) == 56, "Host storage mode");
static_assert(offsetof(citizensdk_host_config_v1_t, application_id_utf8) == 64, "Host application");
static_assert(offsetof(citizensdk_host_config_v1_t, parent) == 80, "Host parent");
ABI_FUNCTION(citizensdk_host_create, citizensdk_error_code_t,
             const citizensdk_host_config_v1_t *, uint32_t,
             citizensdk_host_handle_t *);
