/* Test-only DPDK allocator control for kernel-socket loopback. Both codec
 * backends use the same transport. Never permits a PCI device or hugepages. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int rte_eal_init(int argc, char** argv) {
    int no_pci=0;
    for (int i=1;i<argc;++i) {
        if (!strcmp(argv[i],"--no-pci")) no_pci=1;
        if (!strcmp(argv[i],"-a") || !strcmp(argv[i],"--allow") || !strcmp(argv[i],"--vdev")) abort();
    }
    if (!no_pci || !getenv("RUNTIME_DIRECTORY")) abort();
    char** args=calloc((size_t)argc+8,sizeof(*args));
    if (!args) abort();
    int n=0;
    for (int i=0;i<argc;++i)
        if (strcmp(argv[i],"--in-memory") && strcmp(argv[i],"--match-allocations")
            && strcmp(argv[i],"--")) args[n++]=argv[i];
    args[n++]="--no-huge";args[n++]="--no-shconf";args[n++]="--no-telemetry";
    args[n++]="-m";args[n++]="256";
    args[n++]="--";
    int (*real_init)(int,char**)=dlsym(RTLD_NEXT,"rte_eal_init");
    if (!real_init) abort();
    fputs("MTL test EAL: kernel-only, no-huge, no-shconf, 256 MiB\n",stderr);
    int result=real_init(n,args);
    free(args);
    return result<0 ? result:argc; /* original caller's argv count */
}
