// 验证 Windows Host 只读取所选国家精确命名的普通 CitizenChain 资产文件。 / Verify that Windows Host only reads the selected country file.
#include <cassert>
#include <filesystem>
#include <fstream>
#include <string>

#include "host.hpp"
#include "../testing/support.hpp"

#ifdef NDEBUG
#error "CitizenSDK Windows contract assertions must remain enabled"
#endif

namespace {

void write(const std::filesystem::path &path, const std::string &value) {
  std::ofstream stream(path, std::ios::binary | std::ios::trunc);
  assert(stream.good());
  stream.write(value.data(), static_cast<std::streamsize>(value.size()));
  assert(stream.good());
}

}  // namespace

int main() {
  using citizen_sdk::windows::Assets;
  using citizen_sdk::HostError;

  citizen_sdk::windows::test::TempDirectory temporary("assets");
  const auto directory = temporary.path() / "chains";
  std::filesystem::create_directories(directory);
  write(directory / "citizenchain-cn.json", "network-cn");
  write(directory / "citizenchain-ad.json", "disabled-ad");
  write(directory / "untrusted-extra.json", "ignored");

  const auto assets = Assets::load(directory, "CN");
  assert(std::string(assets.network_config.begin(), assets.network_config.end()) == "network-cn");
  const auto other = Assets::load(directory, "AD");
  assert(std::string(other.network_config.begin(), other.network_config.end()) == "disabled-ad");

  std::filesystem::remove(directory / "citizenchain-cn.json");
  // 硬链接不要求提升权限，仍必须因多链接的同一文件身份而拒绝。 / Hard links do not require upgrade permissions, and must still be rejected because of the identity of the same file of multiple links.
  std::filesystem::create_hard_link(directory / "citizenchain-ad.json",
                                   directory / "citizenchain-cn.json");
  bool symlink_rejected = false;
  try {
    (void)Assets::load(directory, "CN");
  } catch (const HostError &error) {
    symlink_rejected = error.code() == CITIZENSDK_ERROR_INTEGRITY;
  }
  assert(symlink_rejected);

  bool relative_rejected = false;
  try {
    (void)Assets::load("relative-assets", "CN");
  } catch (const HostError &error) {
    relative_rejected = error.code() == CITIZENSDK_ERROR_INVALID_ARGUMENT;
  }
  assert(relative_rejected);
  return 0;
}
