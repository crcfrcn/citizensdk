// 声明原生宿主内部的存储操作，使用已导入的 Core ABI 类型。
#pragma once

#ifdef __cplusplus
extern "C" {
#endif
int32_t citizensdk_store_generation(const citizensdk_store_v1_t*,uint32_t,const citizensdk_host_wallet_key_ref_v1_t*,const citizensdk_host_id128_t*,uint8_t*);
int32_t citizensdk_store_generations(const citizensdk_store_v1_t*,const citizensdk_host_wallet_key_ref_v1_t*,uint64_t,uint64_t*);
int32_t citizensdk_store_object(const citizensdk_store_v1_t*,uint32_t,const citizensdk_host_wallet_key_ref_v1_t*,const citizensdk_host_id128_t*,const citizensdk_bytes_view_t*,const citizensdk_mutable_bytes_view_t*,uint64_t*,uint8_t*);
#ifdef __cplusplus
}
#endif
