/* Test-only bridge to real SVT-JPEG-XS API. Does not implement codec arithmetic. */
#include "SvtJpegxsEnc.h"
#include "SvtJpegxsDec.h"
#include <string.h>
#include <stddef.h>

static void config(svt_jpeg_xs_encoder_api_t *api,const uint32_t *v) {
    svt_jpeg_xs_encoder_load_default_parameters(0,10,api);
    api->source_width=v[0];api->source_height=v[1];api->input_bit_depth=v[2];api->colour_format=(ColourFormat_t)v[3];
    api->bpp_numerator=v[4];api->bpp_denominator=v[5];api->ndecomp_v=v[6];api->ndecomp_h=v[7];api->slice_height=v[8];
    api->quantization=v[9];api->rate_control_mode=v[10];api->coding_signs_handling=v[11];api->coding_significance=v[12];
    api->coding_vertical_prediction_mode=v[13];api->coding_raw_disable=v[14];api->cap_compat=v[15];api->lossless_enable=v[16];
    api->input_bit_depth_msb_aligned=v[17];api->enable_color_transform=v[18];api->cpu_profile=v[19];api->threads_num=v[20];
    api->slice_packetization_mode=v[21];api->profile_ppih_override=v[22];api->level_plev_override=v[23];
    api->use_cpu_flags=v[24] ? CPU_FLAGS_ALL : CPU_FLAGS_C;api->verbose=0;
}
int32_t xs_encode(const uint32_t *v,const uint8_t *const planes[4],const uint32_t *lengths,const uint32_t *strides,
                  uint8_t *out,uint32_t capacity,uint32_t *used) {
    svt_jpeg_xs_encoder_api_t api;config(&api,v);
    svt_jpeg_xs_image_config_t image_config;uint32_t bytes=0;
    int32_t e=svt_jpeg_xs_encoder_get_image_config(0,10,&api,&image_config,&bytes);if(e)return e;
    if(bytes>capacity)return (int32_t)0x80001000;
    e=svt_jpeg_xs_encoder_init(0,10,&api);if(e)return e;
    svt_jpeg_xs_frame_t frame={0};
    for(int c=0;c<4;c++){frame.image.data_yuv[c]=(void*)planes[c];frame.image.alloc_size[c]=lengths[c];frame.image.stride[c]=strides[c];}
    frame.bitstream.buffer=out;frame.bitstream.allocation_size=capacity;
    e=svt_jpeg_xs_encoder_send_picture(&api,&frame,1);
    if(!e){
        uint32_t total=0;
        do {
            e=svt_jpeg_xs_encoder_get_packet(&api,&frame,1);if(e)break;
            total+=frame.bitstream.used_size;
        } while(!frame.bitstream.last_packet_in_frame);
        *used=total;
    }
    svt_jpeg_xs_encoder_close(&api);return e;
}
int32_t xs_probe(const uint8_t *stream,size_t len,uint32_t proxy,uint32_t *layout) {
    svt_jpeg_xs_image_config_t config={0};uint32_t size=0;
    int32_t e=svt_jpeg_xs_decoder_get_single_frame_size_with_proxy(stream,len,&config,&size,1,(proxy_mode_t)proxy);
    if(e)return e;
    /* The fast scan reports full-size Sd components, while decoder_init returns
       the actual sampled Pi dimensions used by reconstruction. Allocate from init. */
    svt_jpeg_xs_decoder_api_t api={0};api.threads_num=1;api.use_cpu_flags=CPU_FLAGS_C;
    api.proxy_mode=(proxy_mode_t)proxy;
    e=svt_jpeg_xs_decoder_init(0,10,&api,stream,len,&config);if(e)return e;
    svt_jpeg_xs_decoder_close(&api);
    layout[0]=config.width;layout[1]=config.height;layout[2]=config.bit_depth;layout[3]=config.format;layout[4]=config.components_num;layout[5]=size;
    for(int c=0;c<4;c++){layout[6+c*3]=config.components[c].width;layout[7+c*3]=config.components[c].height;layout[8+c*3]=config.components[c].byte_size;}
    return 0;
}
int32_t xs_decode(const uint8_t *stream,size_t len,uint32_t threads,uint32_t all_cpu,uint32_t proxy,uint32_t msb,
                  uint8_t *const planes[4],const uint32_t *lengths,const uint32_t *strides) {
    svt_jpeg_xs_decoder_api_t api={0};api.threads_num=threads;api.use_cpu_flags=all_cpu ? CPU_FLAGS_ALL : CPU_FLAGS_C;
    api.proxy_mode=(proxy_mode_t)proxy;api.output_bit_depth_msb_aligned=msb;
    svt_jpeg_xs_image_config_t config={0};int32_t e=svt_jpeg_xs_decoder_init(0,10,&api,stream,len,&config);
    if(e)return e;
    svt_jpeg_xs_frame_t frame={0};
    for(int c=0;c<4;c++){frame.image.data_yuv[c]=planes[c];frame.image.alloc_size[c]=lengths[c];frame.image.stride[c]=strides[c];}
    frame.bitstream.buffer=(uint8_t*)stream;frame.bitstream.used_size=(uint32_t)len;
    e=svt_jpeg_xs_decoder_send_frame(&api,&frame,1);if(!e)e=svt_jpeg_xs_decoder_get_frame(&api,&frame,1);
    svt_jpeg_xs_decoder_close(&api);return e;
}

#include "bench.c"
