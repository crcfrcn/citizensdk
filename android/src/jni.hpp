// 声明JNI实现共用的宿主桥接及参数转换辅助接口。 / It is declared that JNI implements the shared host bridging and parameter conversion auxiliary interface.

#ifndef JNI_HPP
#define JNI_HPP

#include <jni.h>

#include <cstdint>
#include <string>
#include <vector>

#include "../../include/citizensdk.h"

namespace citizen::sdk::jni {

void throw_sdk(JNIEnv *env, citizensdk_error_code_t code,
               const char *fallback_message);
bool take_bytes(JNIEnv *env, jbyteArray source, std::vector<uint8_t> *out);
bool take_ints(JNIEnv *env, jintArray source, std::vector<uint32_t> *out);
jbyteArray to_byte_array(JNIEnv *env, const std::vector<uint8_t> &bytes);

class Host;
jobject read_result(JNIEnv *, Host *, uint64_t);
jobject read_capabilities(JNIEnv *, uint64_t);

} // namespace citizen::sdk::jni

#endif // JNI_HPP
