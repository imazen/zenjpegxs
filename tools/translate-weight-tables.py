#!/usr/bin/env python3
"""Copy exact initializer literals from the pinned test reference; no inferred tables."""
import pathlib, re
root = pathlib.Path(__file__).resolve().parents[1]
src = (root/'reference/SVT-JPEG-XS/Source/Lib/Encoder/Codec/WeightTable.c').read_text()
out = ['// Exact initializers from SVT-JPEG-XS WeightTable.c; regenerate with tools/translate-weight-tables.py.']
for name, size, values in re.findall(r'^static const uint8_t weight_table_(\w+)\[(\d+)\]\s*=\s*\{([^}]+)\}', src, re.M):
    out.append(f'const T_{name.upper()}: [u8; {size}] = [{values.replace("NE", "255")}];')
out.append('fn sample(format: u32, v: u32, h: u32) -> Option<(&\'static [u8], &\'static [u8])> {\n    match (format,v,h) {')
for name in re.findall(r'^static const uint8_t weight_table_(\d+_\d+_\d+)_gain', src, re.M):
    fmt, v, h = name.split('_')
    out.append(f'        ({fmt},{v},{h}) => Some((&T_{name}_GAIN, &T_{name}_PRIORITY)),')
out.append('        _ => None,\n    }\n}')
(root/'rust/crates/zenjpegxs/src/weight_tables.rs').write_text('\n'.join(out)+'\n')
