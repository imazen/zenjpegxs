/* Private interoperability driver, using the actual MTL ST2110-22 pipeline
 * and SDK plugin. No NIC provisioning or host memory-policy changes. */
#include <mtl_api.h>
#include <st_pipeline_api.h>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <stdexcept>
#include <string>

static void require(bool ok,const char* what) {if (!ok) throw std::runtime_error(what);}
struct Sessions {
    mtl_handle mt=nullptr;
    st22p_tx_handle tx=nullptr;
    st22p_rx_handle rx=nullptr;
    ~Sessions() {
        if (mt) mtl_stop(mt);
        if (tx) st22p_tx_free(tx);
        if (rx) st22p_rx_free(rx);
        if (mt) mtl_uninit(mt);
    }
};
int main(int argc,char** argv) {
    try {
        require(argc==10,"input.raw output.raw plugin frames format width height interlaced(0|1) codestream(0|1)");
        std::ifstream input(argv[1],std::ios::binary);
        std::ofstream output(argv[2],std::ios::binary);
        require(input.good() && output.good(),"open files");
        const unsigned count=std::stoul(argv[4]),width=std::stoul(argv[6]),height=std::stoul(argv[7]);
        const bool interlaced=std::stoul(argv[8])!=0;
        const bool codestream=std::stoul(argv[9])!=0;
        const auto fmt=st_frame_name_to_fmt(argv[5]);
        require(fmt!=ST_FRAME_FMT_MAX,"unknown pixel format");
        Sessions sessions;
        mtl_init_params p{};
        p.num_ports=1;p.pmd[0]=MTL_PMD_KERNEL_SOCKET;
        std::snprintf(p.port[0],sizeof(p.port[0]),"kernel:lo");
        p.tx_queues_cnt[0]=1;p.rx_queues_cnt[0]=1;
        p.log_level=MTL_LOG_LEVEL_INFO;
        p.flags=MTL_FLAG_NOT_BIND_NUMA|MTL_FLAG_NOT_BIND_PROCESS_NUMA|MTL_FLAG_TASKLET_THREAD;
        p.iova_mode=MTL_IOVA_MODE_VA;
        char cores[]="2,3,4,5";p.lcores=cores;p.main_lcore=1;
        sessions.mt=mtl_init(&p);require(sessions.mt,"mtl_init");
        require(st_plugin_register(sessions.mt,argv[3])>=0,"register JPEG XS plugin");
        st22p_rx_ops rx{};
        rx.name="jpegxs-test-rx";rx.port.num_port=1;
        std::snprintf(rx.port.port[0],sizeof(rx.port.port[0]),"kernel:lo");
        const uint8_t loopback[]={127,0,0,1};
        std::memcpy(rx.port.ip_addr[0],loopback,4);
        rx.port.udp_port[0]=3120;rx.port.payload_type=112;
        rx.width=width;rx.height=height;rx.fps=ST_FPS_P25;rx.interlaced=interlaced;
        rx.output_fmt=codestream ? ST_FRAME_FMT_JPEGXS_CODESTREAM:fmt;
        rx.max_codestream_size=width*size_t(height)*4/8/(interlaced ? 2:1);
        rx.pack_type=ST22_PACK_CODESTREAM;rx.codec=ST22_CODEC_JPEGXS;
        rx.device=ST_PLUGIN_DEVICE_AUTO;rx.framebuff_cnt=3;rx.codec_thread_cnt=2;
        rx.flags=ST22P_RX_FLAG_BLOCK_GET;
        sessions.rx=st22p_rx_create(sessions.mt,&rx);require(sessions.rx,"create receiver");
        st22p_tx_ops tx{};
        tx.name="jpegxs-test-tx";tx.port.num_port=1;
        std::snprintf(tx.port.port[0],sizeof(tx.port.port[0]),"kernel:lo");
        std::memcpy(tx.port.dip_addr[0],loopback,4);
        tx.port.udp_port[0]=3120;tx.port.payload_type=112;
        tx.width=width;tx.height=height;tx.fps=ST_FPS_P25;tx.interlaced=interlaced;
        tx.input_fmt=fmt;tx.pack_type=ST22_PACK_CODESTREAM;tx.codec=ST22_CODEC_JPEGXS;
        tx.device=ST_PLUGIN_DEVICE_AUTO;tx.quality=ST22_QUALITY_MODE_QUALITY;
        tx.codestream_size=width*size_t(height)*4/8/(interlaced ? 2:1);
        tx.framebuff_cnt=3;tx.codec_thread_cnt=2;tx.flags=ST22P_TX_FLAG_BLOCK_GET;
        sessions.tx=st22p_tx_create(sessions.mt,&tx);require(sessions.tx,"create sender");
        require(mtl_start(sessions.mt)>=0,"start transport");
        st22p_tx_set_block_timeout(sessions.tx,2000000000);
        st22p_rx_set_block_timeout(sessions.rx,2000000000);
        const unsigned fields=interlaced ? 2:1;
        for (unsigned i=0;i<count*fields;++i) {
            auto* frame=st22p_tx_get_frame(sessions.tx);require(frame,"get transmit frame");
            for (unsigned plane=0;plane<st_frame_fmt_planes(fmt);++plane) {
                const auto n=st_frame_plane_size(frame,plane);
                input.read(static_cast<char*>(frame->addr[plane]),n);
                require(size_t(input.gcount())==n,"input plane length");
            }
            require(st22p_tx_put_frame(sessions.tx,frame)>=0,"submit frame");
            auto* got=st22p_rx_get_frame(sessions.rx);require(got,"receive complete frame");
            if (codestream) {
                output.write(static_cast<const char*>(got->addr[0]),got->data_size);
            } else {
                for (unsigned plane=0;plane<st_frame_fmt_planes(fmt);++plane)
                    output.write(static_cast<const char*>(got->addr[plane]),st_frame_plane_size(got,plane));
            }
            require(output.good(),"write decoded planes");
            require(st22p_rx_put_frame(sessions.rx,got)>=0,"release frame");
        }
        require(input.peek()==std::char_traits<char>::eof(),"extra source bytes");
        std::printf("{\"frames\":%u,\"fields_per_frame\":%u,\"transport\":\"MTL-kernel-loopback\"}\n",count,fields);
        return 0;
    } catch (const std::exception& error) {
        std::fprintf(stderr,"MTL gate: %s\n",error.what());return 1;
    }
}
