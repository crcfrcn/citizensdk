// 通过同一C接口验证C++句柄、用途拒绝及失败时输出保持。 / Through the same C interface to verify the C++ handle, the use is rejected and the output is maintained when it fails.

#include "citizensdk.h"
#include "../../cpp/input.hpp"
#include <algorithm>
#include <array>
#include <cassert>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <filesystem>
#include <fstream>
#include <functional>
#include <regex>
#include <sstream>
#include <type_traits>
#include <utility>
#include <vector>

#ifdef NDEBUG
#error "CitizenSDK assertions must remain enabled"
#endif

int main() {
  // C++直接消费同一C接口，覆盖真实句柄、用途拒绝和失败输出不写入。 / C++ directly consumes the same C interface, covering the real handle, use rejection and failure output without writing.
  static_assert(std::is_standard_layout_v<citizensdk_create_options_t>);
  static_assert(std::is_standard_layout_v<citizensdk_stores_v1_t>);
  static_assert(sizeof(citizensdk_account_id_t) == 32);
  static_assert(offsetof(citizensdk_create_options_t, abi_version) == 4);
  assert(citizensdk_abi_version() == CITIZENSDK_ABI_VERSION);
  const auto assets = std::filesystem::path(__FILE__).parent_path().parent_path().parent_path().parent_path() / "chains";
  std::ifstream spec_file(assets / "citizenchain-cn.json");
  assert(spec_file.is_open());
  std::ostringstream spec_stream;
  spec_stream << spec_file.rdbuf();
  const auto spec = spec_stream.str();
  std::smatch prefix_match;
  assert(std::regex_search(spec, prefix_match, std::regex(R"("cc58Format"\s*:\s*([0-9]+))")));
  const std::string country = "CN";
  const citizensdk_bytes_view_t country_view{reinterpret_cast<const uint8_t*>(country.data()),country.size()};
  const citizensdk_bytes_view_t network{reinterpret_cast<const uint8_t*>(spec.data()),spec.size()};
  uint16_t prefix = 0;
  assert(citizensdk_cc58_prefix(country_view,network,&prefix) == CITIZENSDK_OK);
  assert(prefix == std::stoul(prefix_match[1].str()));
  citizensdk_account_id_t source{};
  source.bytes[0] = 0x7a;
  for (const auto &[encode, decode] : {
           std::pair{std::function<citizensdk_error_code_t(const citizensdk_account_id_t*,uint8_t*,uint64_t,uint64_t*)>(&citizensdk_account_id_encode),
                     std::function<citizensdk_error_code_t(citizensdk_bytes_view_t,citizensdk_account_id_t*)>(&citizensdk_account_id_decode)},
           std::pair{std::function<citizensdk_error_code_t(const citizensdk_account_id_t*,uint8_t*,uint64_t,uint64_t*)>([&](auto a,auto b,auto c,auto d){return citizensdk_cc58_encode(country_view,network,a,b,c,d);}),
                     std::function<citizensdk_error_code_t(citizensdk_bytes_view_t,citizensdk_account_id_t*)>([&](auto a,auto b){return citizensdk_cc58_decode(country_view,network,a,b);})}}) {
    std::array<uint8_t, 66> bytes{};
    uint64_t count = 0;
    assert(encode(&source, bytes.data(), bytes.size(), &count) == CITIZENSDK_OK);
    const citizensdk_bytes_view_t account_input{bytes.data(), count};
    citizensdk_account_id_t decoded{};
    assert(decode(account_input, &decoded) == CITIZENSDK_OK);
    assert(std::equal(source.bytes, source.bytes + sizeof(source.bytes), decoded.bytes));
    bytes[0] = ' ';
    assert(decode(account_input, &decoded) == CITIZENSDK_ERROR_INVALID_ARGUMENT);
    assert(std::equal(source.bytes, source.bytes + sizeof(source.bytes), decoded.bytes));
  }
  citizensdk_create_options_t options{};
  options.struct_size = sizeof(options); options.abi_version = CITIZENSDK_ABI_VERSION;
  citizensdk_stores_v1_t stores{};
  stores.struct_size = sizeof(stores); stores.abi_version = CITIZENSDK_ABI_VERSION;
  citizensdk_handle_t sdk = 0;
  assert(citizensdk_create(&options, CITIZENSDK_MODULE_QR, &stores, &sdk) == CITIZENSDK_OK && sdk != 0);
  citizensdk_lifecycle_t lifecycle = 0;
  assert(citizensdk_get_lifecycle(sdk, &lifecycle) == CITIZENSDK_OK && lifecycle == CITIZENSDK_LIFECYCLE_CREATED);
  citizensdk_account_id_t account{};
  for (auto &byte : account.bytes) byte = 0x11;
  uint64_t needed = 0;
  assert(citizensdk_qr_encode_account_id(sdk, &account, nullptr, 0, &needed) == CITIZENSDK_OK);
  assert(needed > 0 && needed <= 2331);
  std::vector<uint8_t> text(static_cast<std::size_t>(needed));
  assert(citizensdk_qr_encode_account_id(sdk, &account, text.data(), text.size(), &needed) == CITIZENSDK_OK);
  const citizensdk_bytes_view_t input{text.data(), text.size()};
  uint64_t json_size = 0;
  assert(citizensdk_qr_parse(sdk, input, 1, nullptr, 0, &json_size) == CITIZENSDK_OK && json_size > 0);
  std::array<uint8_t, 8> unchanged{}; unchanged.fill(0xa5);
  for (const auto &[purpose, expected] : {std::pair{5U,CITIZENSDK_ERROR_INVALID_ARGUMENT},std::pair{6U,CITIZENSDK_ERROR_DECODE},std::pair{UINT32_MAX,CITIZENSDK_ERROR_DECODE}}) {
    uint64_t output_size = 777;
    assert(citizensdk_qr_parse(sdk, input, purpose, unchanged.data(), unchanged.size(), &output_size) == expected);
    assert(output_size == 777);
    for (const auto byte : unchanged) assert(byte == 0xa5);
  }
  assert(citizensdk_destroy(sdk) == CITIZENSDK_OK);
  assert(citizensdk_destroy(sdk) == CITIZENSDK_ERROR_INVALID_HANDLE);
  assert(citizensdk_get_lifecycle(sdk, &lifecycle) == CITIZENSDK_ERROR_INVALID_HANDLE);
  // 桌面相机适配器独立恢复真实UR；接收完成可复用，关闭幂等且不能继续收帧。 / The desktop-camera adapter independently reconstructs actual UR; reuse is allowed after receipt completes, while close is idempotent and prevents further frames.
  {
    citizen_sdk::QrReceiver receiver;
    const std::string raw = "ordinary-account-code";
    assert(receiver.receive(reinterpret_cast<const uint8_t *>(raw.data()), raw.size()) ==
           citizen_sdk::Bytes(raw.begin(), raw.end()));
    for (const auto &message : {std::string("public"), std::string(6000, 'x')}) {
      auto encoder = citizensdk_qr_transport_open(1,
          reinterpret_cast<const uint8_t *>(message.data()), message.size());
      assert(encoder != 0);
      citizen_sdk::Bytes restored;
      for (size_t part = 0; part < 100 && restored.empty(); ++part) {
        std::array<uint8_t, 2048> frame{};
        const auto count = citizensdk_qr_transport_step(encoder, nullptr, 0, frame.data(), frame.size());
        assert(count > 2 && static_cast<size_t>(count) <= frame.size());
        restored = receiver.receive(frame.data() + 2, static_cast<size_t>(count) - 2);
        if (restored.empty()) assert(receiver.receive(frame.data() + 2, static_cast<size_t>(count) - 2).empty());
      }
      assert(restored == citizen_sdk::Bytes(message.begin(), message.end()));
      citizensdk_qr_transport_close(encoder);
    }
    receiver.close(); receiver.close();
    bool rejected = false;
    try { receiver.receive(reinterpret_cast<const uint8_t *>(raw.data()), raw.size()); }
    catch (const citizen_sdk::HostError &error) { rejected = error.code() == CITIZENSDK_ERROR_CANCELLED; }
    assert(rejected);
  }
  std::puts("CitizenSDK C++ ABI passed");
}
