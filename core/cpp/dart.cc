// 将Core按值事件复制到官方Dart端口，保持原参数和整数顺序。 / Copy the Core value event to the official Dart port to maintain the original parameters and integer order.

#include "citizensdk_dart.h"
#include <stddef.h>
#include <dart_native_api.h>
#include <dart_version.h>
extern "C" int32_t citizensdk_dart_api_major(void){return DART_API_DL_MAJOR_VERSION;}
extern "C" int8_t citizensdk_dart_emit(citizensdk_post_t post,int64_t port,uint32_t kind,uint64_t sequence,uint64_t request,uint64_t result,uint64_t revision){
 if(!post||port<=0)return 0;
 Dart_CObject fields[5]{};Dart_CObject *pointers[5]{};const uint64_t values[5]={kind,sequence,request,result,revision};
 for(size_t i=0;i<5;++i){fields[i].type=Dart_CObject_kInt64;fields[i].value.as_int64=static_cast<int64_t>(values[i]);pointers[i]=&fields[i];}
 Dart_CObject message{};message.type=Dart_CObject_kArray;message.value.as_array.length=5;message.value.as_array.values=pointers;
 return post(port,&message)?1:0;
}
