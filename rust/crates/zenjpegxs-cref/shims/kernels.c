/* Test-only direct calls to real exported scalar kernels. */
#include <stdint.h>
#include <stddef.h>
#include "BitstreamReader.h"
extern SvtJxsErrorType_t unpack_data_c(bitstream_reader_t*, uint16_t*, uint32_t,
                                       uint8_t*, uint32_t, uint8_t, uint8_t,
                                       uint8_t*, int32_t*);
extern void dwt_horizontal_line_c(int32_t*,int32_t*,const int32_t*,uint32_t);
extern void idwt_horizontal_line_lf16_hf16_c(const int16_t*,const int16_t*,int32_t*,uint32_t,uint8_t);
extern void idwt_horizontal_line_lf32_hf16_c(const int32_t*,const int16_t*,int32_t*,uint32_t,uint8_t);
extern void image_shift_c(uint16_t*,int32_t*,uint32_t,int32_t,int32_t);
extern void inv_sign_c(uint16_t*,uint32_t);
extern void forward_rct_line(int32_t*,int32_t*,int32_t*,uint32_t);
extern void inverse_rct_c(int32_t**,int32_t,int32_t);
extern void quantization_c(uint16_t*,uint32_t,uint8_t*,uint32_t,uint8_t,int);
extern void dequant_c(uint16_t*,uint32_t,uint8_t*,uint32_t,uint8_t,int);
extern void idwt_vertical_line_c(const int32_t*,const int32_t*,const int32_t*,int32_t**,uint32_t,int32_t,int32_t,int32_t);
extern void transform_vertical_loop_hf_line_0_c(uint32_t,int32_t*,const int32_t*,const int32_t*);
extern void transform_vertical_loop_lf_line_0_c(uint32_t,int32_t*,const int32_t*,const int32_t*);
extern void transform_vertical_loop_lf_hf_line_0_c(uint32_t,int32_t*,int32_t*,const int32_t*,const int32_t*,const int32_t*);
extern void transform_vertical_loop_lf_hf_hf_line_x_c(uint32_t,int32_t*,int32_t*,const int32_t*,const int32_t*,const int32_t*,const int32_t*);
void xs_vertical(int32_t *out,const int32_t *lf,const int32_t *hf0,const int32_t *hf1,uint32_t n,int32_t first,int32_t last,int32_t height) {
    int32_t *rows[4]={out,out+n,out+2*n,out+3*n};idwt_vertical_line_c(lf,hf0,hf1,rows,n,first,last,height);
}

int32_t xs_unpack_groups(const uint8_t *input, size_t input_len, uint16_t *out, uint32_t width,
                         const uint8_t *gcli, uint8_t gtli, uint8_t signs, uint32_t start,
                         int32_t *left, uint32_t *used, uint8_t *leftover) {
    bitstream_reader_t reader;
    bitstream_reader_init(&reader, input, input_len);
    reader.bits_used = start;
    *leftover = 0;
    int32_t error = (int32_t)unpack_data_c(&reader, out, width, (uint8_t *)gcli, 4,
                                         gtli, signs, leftover, left);
    *used = reader.offset * 8 + reader.bits_used;
    return error;
}
