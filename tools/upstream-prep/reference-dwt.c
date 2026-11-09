/* Independent driver for the public ISO/IEC 21122-5 edition-3 software.
 * Compile this file with libjxs/src/dwt.c and that archive's include paths.
 * This driver contains no copied reference implementation. */
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include "dwt.h"

int main(void) {
    const int shapes[][4] = {{2,2,1,1},{3,3,1,1},{4,5,2,2},{5,4,2,2},
        {8,9,3,2},{9,8,3,2},{32,4,5,2},{33,5,5,2},{32,2,5,0},{33,3,5,0}};
    for (unsigned s=0; s<sizeof(shapes)/sizeof(shapes[0]); ++s) {
        int w=shapes[s][0], h=shapes[s][1];
        for (int depth=8;depth<=16;++depth) for(int fq=0;fq<=8;fq+=8) {
            int32_t *a=calloc((size_t)w*h,sizeof(*a));
            if (!a) return 2;
            for(int i=0;i<w*h;++i) {
                uint32_t sample=(uint32_t)(i*73+i*i*19+17)&((1u<<depth)-1);
                a[i]=((int32_t)sample-(1<<(depth-1))) * (1<<fq);
            }
            ids_t ids={0}; xs_image_t im={0};
            ids.ncomps=1; ids.comp_w[0]=w; ids.comp_h[0]=h;
            ids.nlxyp[0].x=shapes[s][2]; ids.nlxyp[0].y=shapes[s][3];
            im.comps_array[0]=a;
            dwt_forward_transform(&ids,&im);
            uint64_t hash=UINT64_C(14695981039346656037);
            for(int i=0;i<w*h;++i) for(int j=0;j<4;++j) {
                hash ^= ((uint32_t)a[i] >> (8*j)) & 255;
                hash *= UINT64_C(1099511628211);
            }
            printf("%d %d %d %d %d %d %016" PRIx64 "\n",w,h,shapes[s][2],shapes[s][3],depth,fq,hash);
            dwt_inverse_transform(&ids,&im);
            for(int i=0;i<w*h;++i) {
                uint32_t sample=(uint32_t)(i*73+i*i*19+17)&((1u<<depth)-1);
                if(a[i]!=((int32_t)sample-(1<<(depth-1)))*(1<<fq)) return 3;
            }
            free(a);
        }
    }
    return 0;
}
