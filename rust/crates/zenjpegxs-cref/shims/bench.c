/* Persistent sessions for frame-call timing. No codec arithmetic. */
#include <stdlib.h>
void *xs_bench_encoder_new(const uint32_t *v,uint32_t *capacity,int32_t *error) {
    svt_jpeg_xs_encoder_api_t *api=calloc(1,sizeof(*api));
    if(!api){*error=(int32_t)0x80001000;return NULL;}
    config(api,v);svt_jpeg_xs_image_config_t image;
    *error=svt_jpeg_xs_encoder_get_image_config(0,10,api,&image,capacity);
    if(!*error)*error=svt_jpeg_xs_encoder_init(0,10,api);
    if(*error){free(api);return NULL;}return api;
}
int32_t xs_bench_encode(void *ctx,const uint8_t *const planes[4],const uint32_t *lengths,const uint32_t *strides,uint8_t *out,uint32_t capacity,uint32_t *used) {
    svt_jpeg_xs_frame_t frame={0};
    for(int c=0;c<4;c++){frame.image.data_yuv[c]=(void*)planes[c];frame.image.alloc_size[c]=lengths[c];frame.image.stride[c]=strides[c];}
    frame.bitstream.buffer=out;frame.bitstream.allocation_size=capacity;
    int32_t e=svt_jpeg_xs_encoder_send_picture(ctx,&frame,1);*used=0;
    if(!e){do{e=svt_jpeg_xs_encoder_get_packet(ctx,&frame,1);if(e)break;*used+=frame.bitstream.used_size;}while(!frame.bitstream.last_packet_in_frame);}
    return e;
}
void xs_bench_encoder_free(void *ctx){svt_jpeg_xs_encoder_close(ctx);free(ctx);}
void *xs_bench_decoder_new(const uint8_t *stream,size_t len,uint32_t threads,int32_t *error){
    svt_jpeg_xs_decoder_api_t *api=calloc(1,sizeof(*api));
    if(!api){*error=(int32_t)0x80001000;return NULL;}
    api->threads_num=threads;api->use_cpu_flags=CPU_FLAGS_ALL;
    svt_jpeg_xs_image_config_t image;
    *error=svt_jpeg_xs_decoder_init(0,10,api,stream,len,&image);
    if(*error){free(api);return NULL;}return api;
}
int32_t xs_bench_decode(void *ctx,const uint8_t *stream,size_t len,uint8_t *const planes[4],const uint32_t *lengths,const uint32_t *strides){
    svt_jpeg_xs_frame_t frame={0};
    for(int c=0;c<4;c++){frame.image.data_yuv[c]=planes[c];frame.image.alloc_size[c]=lengths[c];frame.image.stride[c]=strides[c];}
    frame.bitstream.buffer=(uint8_t*)stream;frame.bitstream.used_size=(uint32_t)len;
    int32_t e=svt_jpeg_xs_decoder_send_frame(ctx,&frame,1);
    if(!e)e=svt_jpeg_xs_decoder_get_frame(ctx,&frame,1);return e;
}
void xs_bench_decoder_free(void *ctx){svt_jpeg_xs_decoder_close(ctx);free(ctx);}
