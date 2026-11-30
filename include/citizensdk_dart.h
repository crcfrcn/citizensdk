// 声明官方Dart端口的按值事件投递接口。 / Declare the value-by-value event delivery interface of the official Dart port.
#ifndef CITIZENSDK_DART_H
#define CITIZENSDK_DART_H
#include "citizensdk_types.h"
#if defined(__GNUC__) || defined(__clang__)
#define CITIZENSDK_DART_API __attribute__((visibility("default")))
#else
#define CITIZENSDK_DART_API
#endif
#ifdef __cplusplus
extern "C" {
#endif
CITIZENSDK_DART_API int32_t citizensdk_dart_api_major(void);
/* 只复制事件整数到官方Dart native port；无Dart对象或秘密的外借指针。 / Only copy event integers to the official Dart native port; no Dart object or secret loan pointer. */
CITIZENSDK_DART_API int8_t citizensdk_dart_emit(citizensdk_post_t post,int64_t port,uint32_t kind,uint64_t sequence,uint64_t request,uint64_t result,uint64_t revision);
#ifdef __cplusplus
}
#endif
#undef CITIZENSDK_DART_API
#endif
