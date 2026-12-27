use super::{Error, Result};
use jpeg_xs::raw::{PlanesMut, PlanesRef};
use jpeg_xs::{ColourFormat, ImageLayout, PacketFramer, PacketKind};
use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    ops::Range,
    path::Path,
};

pub(super) fn input(path: &Path) -> Result<File> {
    File::open(path).map_err(|e| Error::io(format!("cannot open input {}: {e}", path.display())))
}
pub(super) fn output(path: Option<&Path>, source: &File) -> Result<Option<File>> {
    path.map(|path| {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|e| Error::io(format!("cannot open output {}: {e}", path.display())))?;
        let a = same_file::Handle::from_file(source.try_clone().map_err(Error::from_io)?)
            .map_err(Error::from_io)?;
        let b = same_file::Handle::from_file(file.try_clone().map_err(Error::from_io)?)
            .map_err(Error::from_io)?;
        if a == b {
            return Err(Error::usage(format!(
                "output {} is the input file (possibly through a link); choose a different output",
                path.display()
            )));
        }
        file.set_len(0)
            .map_err(|e| Error::io(format!("cannot truncate output {}: {e}", path.display())))?;
        Ok(file)
    })
    .transpose()
}
pub(super) fn zeros<T: Clone + Default>(n: usize) -> Result<Vec<T>> {
    let mut data = Vec::new();
    data.try_reserve_exact(n).map_err(|_| {
        Error::codec("cannot allocate pixel/frame storage; reduce the dimensions or worker budget")
    })?;
    data.resize(n, T::default());
    Ok(data)
}
pub(super) fn append(data: &mut Vec<u8>, bytes: &[u8]) -> Result<()> {
    data.try_reserve(bytes.len())
        .map_err(|_| Error::codec("cannot allocate codestream storage"))?;
    data.extend_from_slice(bytes);
    Ok(())
}
pub(super) struct Pixels {
    pub layout: ImageLayout,
    pub stride: [usize; 4],
    bytes: [Vec<u8>; 4],
    words: [Vec<u16>; 4],
    scratch: Vec<u8>,
}
impl Pixels {
    pub fn new(layout: ImageLayout, packed: bool) -> Result<Self> {
        let stride = core::array::from_fn(|c| {
            layout.planes[c].width as usize * if packed && c == 0 { 3 } else { 1 }
        });
        let mut bytes = core::array::from_fn(|_| Vec::new());
        let mut words = core::array::from_fn(|_| Vec::new());
        for c in 0..layout.plane_count as usize {
            let n = stride[c]
                .checked_mul(layout.planes[c].height as usize)
                .ok_or_else(|| Error::codec("pixel dimensions overflow the address space"))?;
            if layout.bit_depth <= 8 {
                bytes[c] = zeros(n)?;
            } else {
                words[c] = zeros(n)?;
            }
        }
        Ok(Self {
            layout,
            stride,
            bytes,
            words,
            scratch: Vec::new(),
        })
    }
    pub fn frame_bytes(&self) -> Result<u64> {
        (0..self.layout.plane_count as usize).try_fold(0u64, |n, c| {
            n.checked_add(
                self.stride[c] as u64
                    * self.layout.planes[c].height as u64
                    * if self.layout.bit_depth <= 8 { 1 } else { 2 },
            )
            .ok_or_else(|| Error::codec("raw frame byte count overflows"))
        })
    }
    pub fn read(&mut self, input: &mut impl Read) -> Result<()> {
        if self.layout.bit_depth <= 8 {
            for c in 0..self.layout.plane_count as usize {
                input
                    .read_exact(&mut self.bytes[c])
                    .map_err(Error::from_io)?;
            }
        } else {
            let mut buf = [0u8; 16384];
            for c in 0..self.layout.plane_count as usize {
                for chunk in self.words[c].chunks_mut(8192) {
                    input
                        .read_exact(&mut buf[..chunk.len() * 2])
                        .map_err(Error::from_io)?;
                    for (v, b) in chunk.iter_mut().zip(buf.as_chunks::<2>().0) {
                        *v = u16::from_le_bytes(*b);
                    }
                }
            }
        }
        Ok(())
    }
    pub fn input(&self) -> PlanesRef<'_> {
        if self.layout.bit_depth <= 8 {
            PlanesRef::U8(core::array::from_fn(|c| {
                (self.bytes[c].as_slice(), self.stride[c])
            }))
        } else {
            PlanesRef::U16(core::array::from_fn(|c| {
                (self.words[c].as_slice(), self.stride[c])
            }))
        }
    }
    pub fn all_rows(&self) -> [Range<u32>; 4] {
        core::array::from_fn(|c| {
            0..if c < self.layout.plane_count as usize {
                self.layout.planes[c].height
            } else {
                0
            }
        })
    }
    pub fn output(&mut self, rows: &[Range<u32>; 4]) -> PlanesMut<'_> {
        if self.layout.bit_depth <= 8 {
            let mut it = self.bytes.iter_mut().enumerate();
            PlanesMut::U8(core::array::from_fn(|_| {
                let (c, data) = it.next().unwrap();
                (
                    &mut data[rows[c].start as usize * self.stride[c]
                        ..rows[c].end as usize * self.stride[c]],
                    self.stride[c],
                )
            }))
        } else {
            let mut it = self.words.iter_mut().enumerate();
            PlanesMut::U16(core::array::from_fn(|_| {
                let (c, data) = it.next().unwrap();
                (
                    &mut data[rows[c].start as usize * self.stride[c]
                        ..rows[c].end as usize * self.stride[c]],
                    self.stride[c],
                )
            }))
        }
    }
    pub fn write_rows(
        &mut self,
        output: &mut Option<File>,
        frame_start: u64,
        rows: &[Range<u32>; 4],
    ) -> Result<()> {
        let Some(output) = output else {
            return Ok(());
        };
        let size = if self.layout.bit_depth <= 8 { 1u64 } else { 2 };
        let mut plane_start = frame_start;
        for (c, row) in rows
            .iter()
            .enumerate()
            .take(self.layout.plane_count as usize)
        {
            let start = row.start as usize * self.stride[c];
            let end = row.end as usize * self.stride[c];
            if start != end {
                output
                    .seek(SeekFrom::Start(plane_start + start as u64 * size))
                    .map_err(Error::from_io)?;
                if size == 1 {
                    output
                        .write_all(&self.bytes[c][start..end])
                        .map_err(Error::from_io)?;
                } else {
                    self.scratch.clear();
                    self.scratch
                        .try_reserve((end - start) * 2)
                        .map_err(|_| Error::codec("cannot allocate little-endian output strip"))?;
                    for value in &self.words[c][start..end] {
                        self.scratch.extend_from_slice(&value.to_le_bytes());
                    }
                    output.write_all(&self.scratch).map_err(Error::from_io)?;
                }
            }
            plane_start += self.stride[c] as u64 * self.layout.planes[c].height as u64 * size;
        }
        Ok(())
    }
}

// PacketFramer owns one bounded header/slice. BufReader's lookahead is not consumed
// until framing asks for it; a caller can process each strip immediately.
pub(super) struct Packets {
    pub reader: BufReader<File>,
    framer: PacketFramer,
    done: bool,
}
impl Packets {
    pub fn new(file: File) -> Self {
        Self {
            reader: BufReader::new(file),
            framer: PacketFramer::new(u32::MAX as usize),
            done: false,
        }
    }
    pub fn position(&mut self) -> Result<u64> {
        self.reader.stream_position().map_err(Error::from_io)
    }
    pub fn reset(&mut self, offset: u64) -> Result<()> {
        self.reader
            .seek(SeekFrom::Start(offset))
            .map_err(Error::from_io)?;
        self.framer = PacketFramer::new(u32::MAX as usize);
        self.done = false;
        Ok(())
    }
    pub fn next(&mut self) -> Result<Option<(PacketKind, &[u8])>> {
        // The previous unit was borrowed only until this call.
        if self.framer.packet().is_some() {
            self.framer.advance().map_err(Error::from_codec)?;
        }
        loop {
            if self.framer.packet().is_some() {
                return Ok(self.framer.packet());
            }
            if self.done {
                return Ok(None);
            }
            let available = self.reader.fill_buf().map_err(Error::from_io)?;
            if available.is_empty() {
                self.done = true;
                self.framer.finish().map_err(Error::from_codec)?;
                return Ok(None);
            }
            let used = self.framer.feed(available).map_err(Error::from_codec)?;
            if used == 0 && self.framer.packet().is_none() {
                return Err(Error::codec("packet framing made no progress"));
            }
            self.reader.consume(used);
        }
    }
    pub fn frame(&mut self, data: &mut Vec<u8>) -> Result<bool> {
        data.clear();
        while let Some((kind, bytes)) = self.next()? {
            append(data, bytes)?;
            if matches!(kind, PacketKind::Slice { last: true }) {
                return Ok(true);
            }
        }
        if data.is_empty() {
            Ok(false)
        } else {
            Err(Error::codec("input ends inside a JPEG XS frame"))
        }
    }
    pub fn find_header(&mut self) -> Result<u64> {
        let mut window = [0u8; 4];
        let mut used = 0u64;
        for b in self.reader.by_ref().bytes() {
            window.rotate_left(1);
            window[3] = b.map_err(Error::from_io)?;
            used += 1;
            if used >= 4 && window == [0xff, 0x10, 0xff, 0x50] {
                self.reset(used - 4)?;
                return Ok(used - 4);
            }
        }
        Err(Error::codec(
            "--find-bitstream-header: no JPEG XS SOC+CAP header found",
        ))
    }
}
pub(super) fn packed(layout: ImageLayout) -> bool {
    layout.format == ColourFormat::PackedYuv444OrRgb
}
