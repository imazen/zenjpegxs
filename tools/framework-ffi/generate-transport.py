#!/usr/bin/env python3
"""Reuse private frame transport without including kernel-only C types."""
from pathlib import Path
import re
import sys

source, output = map(Path, sys.argv[1:])
names = '''encoder_new encoder_encode encoder_data encoder_free decoder_new_mode
 decoder_decode decoder_check_output decoder_push decoder_finish_packet decoder_free
 alignment_defaults format rgb_format probe frame_calls packet_slices'''.split()
header = (source/'rust-kernels.h').read_text()
declarations = []
for name in names:
    found = re.findall(r'^.*\bxs_rust_'+re.escape(name)+r'\([^\n]*;', header, re.M)
    if len(found) != 1:
        raise ValueError(f'Expected one declaration for xs_rust_{name}')
    declarations.append(found[0])
(output/'codec-abi.h').write_text('#pragma once\n#include <stddef.h>\n#include <stdint.h>\nextern "C" {\n'+'\n'.join(declarations)+'\n}\n')
transport = (source/'blocking-api.h').read_text()
needle = '#include "rust-kernels.h"'
if transport.count(needle) != 1:
    raise ValueError('Review updated fixture transport includes')
(output/'blocking-api-frame.h').write_text(transport.replace(needle, '#include "codec-abi.h"'))
