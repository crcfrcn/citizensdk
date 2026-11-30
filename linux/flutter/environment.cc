// 验证Linux Flutter原生环境的身份、资源路径及模块装配预检。 / Verify the identity, resource path and module assembly pre-inspection of the native environment of Linux Flutter.

#include <cassert>
#include <filesystem>
#include <fstream>
#include <string>

#include "environment.hpp"
#include "../testing/flutter.hpp"

namespace {

void write_asset(const std::filesystem::path &path) {
  std::ofstream stream(path, std::ios::binary);
  stream << "fixture";
  assert(stream.good());
}

}  // namespace

int main() {
  using citizen_sdk::flutter::Environment;
  using citizen_sdk::flutter::Inputs;
  using citizen_sdk::flutter::test::TempDirectory;
  using citizen_sdk::flutter::test::expect_failure;
  TempDirectory temporary("flutter-environment");
  const auto executable = temporary.path() / "bundle" / "citizen_fixture";
  const auto assets = executable.parent_path() / "data" / "flutter_assets" /
                      "packages" / "citizen_sdk" / "chains";
  std::filesystem::create_directories(assets);
  const auto country_source = std::filesystem::path(__FILE__).parent_path().parent_path().parent_path() / "chains";
  for (const auto &entry : std::filesystem::directory_iterator(country_source))
    write_asset(assets / entry.path().filename());

  const Inputs inputs{
      executable, temporary.path() / "xdg-data", "org.example.fixture"};
  const auto config = Environment::resolve(inputs);
  assert(config.application_id == "org.example.fixture");
  assert(config.storage_root == temporary.path() / "xdg-data");
  assert(config.asset_root == assets);
  assert(config.parent == nullptr);
  assert(config.modules == CITIZENSDK_MODULE_FULL);

  auto invalid = inputs;
  invalid.application_id = "shared-default";
  expect_failure([&] { (void)Environment::resolve(invalid); },
                 CITIZENSDK_ERROR_INVALID_ARGUMENT);
  invalid = inputs;
  invalid.user_data = "relative";
  expect_failure([&] { (void)Environment::resolve(invalid); },
                 CITIZENSDK_ERROR_INVALID_ARGUMENT);

  std::filesystem::remove(assets / "citizenchain-cn.json");
  assert(Environment::resolve(inputs, CITIZENSDK_MODULE_WALLET).modules == CITIZENSDK_MODULE_WALLET);
  assert(Environment::resolve(inputs, CITIZENSDK_MODULE_SIGNING).modules == CITIZENSDK_MODULE_SIGNING);
  expect_failure([&] { (void)Environment::resolve(inputs); },
                 CITIZENSDK_ERROR_INTEGRITY);
  write_asset(assets / "citizenchain-cn.json");
  std::filesystem::remove(assets / "citizenchain-ad.json");
  std::filesystem::create_symlink(assets / "citizenchain-cn.json",
                                  assets / "citizenchain-ad.json");
  expect_failure([&] { (void)Environment::resolve(inputs); },
                 CITIZENSDK_ERROR_INTEGRITY);

  // 无头注册商没有发明的主动/默认GTK父级。 它可能 解析链配置，而实际的钱包流仍然是主机的 明确的原生-UI决定。
  // A headless registrar has no invented active/default GTK parent. It may
  // resolve chain configuration, while an actual wallet flow remains Host's
  // explicit native-UI decision.
  Environment headless(nullptr);
  headless.detach();

  return 0;
}
