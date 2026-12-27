//! Native frame decoding to zenpixels planes.
use super::{DecodedInfo, Decoder, PacketDecoder};
use crate::{
    Error, PlanesMut, Result,
    pixels::{pixel_error, required, validate_signal},
};
use alloc::borrow::Cow;
use core::ops::Range;
use whereat::ResultAtExt as _;
use zenpixels::{
    BitPacking, ChannelOrder, ChromaSiting, ColorSpace, PlanarBuf, PlanarViewMut, PlaneFormat,
    PlaneRole, PlaneViewMut, RowAlign, SampleType,
    stream::{FrameInfo, PlanarInfo},
};

impl Decoder {
    /// Precision declared in the codestream for one component in stream order.
    ///
    /// Packed output can represent multiple components in a single plane. The
    /// reference [`Self::decode_raw`] path follows the C decoder's uniform output
    /// scaling even when the header declares mixed component precision.
    pub fn component_bit_depth(&self, component: usize) -> Option<u8> {
        self.header.bit_depth[..self.pi.comps_num as usize]
            .get(component)
            .copied()
    }

    /// Typed output format for an individual plane in stream order.
    ///
    /// Unspecified 4:4:4 components have indexed generic roles. Returns `None`
    /// outside the active planes, for mixed-depth streams, or for packed V210.
    pub fn plane_format(&self, component: usize) -> Option<PlaneFormat> {
        let role = *self.layout.format.plane_roles().get(component)?;
        if self.header.bit_depth[..self.pi.comps_num as usize]
            .iter()
            .any(|&bits| bits != self.layout.bit_depth)
        {
            return None;
        }
        let depth = self.layout.bit_depth;
        let sample = if depth == 8 {
            SampleType::U8
        } else {
            SampleType::U16
        };
        let packing = if self.config.msb_aligned && (self.header.cpih == 0 || self.rct_precinct) {
            BitPacking::msb(depth)?
        } else {
            BitPacking::lsb(depth)?
        };
        PlaneFormat::new(role, sample)
            .try_with_subsampling(
                self.header.sx[component] as u8,
                self.header.sy[component] as u8,
            )?
            .try_with_packing(packing.canonicalize(sample))
            .ok()
    }

    /// Decode a frame into an owned zenpixels buffer using native sample codes.
    ///
    /// A raw codestream carries no colorimetry, signal range or chroma siting.
    /// Set those from container information when it is available.
    pub fn decode(&mut self, bitstream: &[u8]) -> Result<(PlanarBuf, DecodedInfo)> {
        self.decode_planar_output(bitstream, None)
    }

    /// Decode with a frame description supplied by the encoder, caller or container.
    ///
    /// The context describes the coded frame, including when a proxy is requested.
    /// Geometry, roles, sampling and precision must agree with the stream. Output
    /// packing comes from the decoder configuration. The supplied color, HDR
    /// metadata and provenance are attached separately from the sample codes.
    pub fn decode_with_context(
        &mut self,
        bitstream: &[u8],
        context: &FrameInfo<'_>,
    ) -> Result<(PlanarBuf, DecodedInfo)> {
        self.decode_planar_output(bitstream, Some(context))
    }

    fn output_formats(&self, formats: &mut [PlaneFormat]) -> Result<()> {
        for (i, format) in formats.iter_mut().enumerate() {
            *format = self.typed_plane_format(i)?;
        }
        Ok(())
    }

    fn apply_external_formats(
        &self,
        formats: &mut [PlaneFormat],
        context: &PlanarInfo<'_>,
    ) -> Result<()> {
        use crate::ColourFormat;
        use PlaneRole::*;
        validate_signal(context, self.layout.bit_depth)?;
        let roles = context.planes.iter().map(|p| p.role());
        let expected: &[PlaneRole] = match self.layout.format {
            ColourFormat::Yuv444 if roles.clone().eq([R, G, B]) => &[R, G, B],
            ColourFormat::Yuv444 if roles.clone().eq([Y, Cb, Cr]) => &[Y, Cb, Cr],
            ColourFormat::FourComponents if roles.clone().eq([R, G, B, Alpha]) => &[R, G, B, Alpha],
            ColourFormat::FourComponents if roles.eq([Y, Cb, Cr, Alpha]) => &[Y, Cb, Cr, Alpha],
            _ => self.layout.format.plane_roles(),
        };
        for ((dst, src), &role) in formats.iter_mut().zip(context.planes.iter()).zip(expected) {
            let (sx, sy) = dst.subsampling_divisors();
            if src.role() != role
                || src.subsampling_divisors() != (sx, sy)
                || src.sample() != dst.sample()
                || src
                    .sample_encoding()
                    .is_none_or(|e| e.code_bits() != self.layout.bit_depth)
                || !context.crop_origin.0.is_multiple_of(u32::from(sx))
                || !context.crop_origin.1.is_multiple_of(u32::from(sy))
            {
                return crate::error::located(Error::BadParameter);
            }
            *dst = PlaneFormat::new(role, dst.sample())
                .with_subsampling(sx, sy)
                .try_with_packing(dst.packing())
                .map_err(|_| whereat::at!(Error::BadParameter))?;
        }
        Ok(())
    }

    fn context_formats(&self, context: &FrameInfo<'_>, formats: &mut [PlaneFormat]) -> Result<()> {
        if (context.width, context.height) != (self.header.width as u32, self.header.height as u32)
            || !context.orientation.is_identity()
        {
            return crate::error::located(Error::BadParameter);
        }
        let mut packed_formats = [PlaneFormat::new(PlaneRole::Y, SampleType::U8); 4];
        let packed;
        let info = if let Some(spec) = context.packed_format() {
            use crate::ColourFormat;
            let layout = spec.layout();
            let roles = match layout.order() {
                ChannelOrder::Rgb => ColourFormat::Rgb,
                ChannelOrder::Rgba => ColourFormat::Rgba,
                ChannelOrder::Generic(3) => ColourFormat::Yuv444,
                ChannelOrder::Generic(4) => ColourFormat::FourComponents,
                _ => return crate::error::located(Error::BadParameter),
            }
            .plane_roles();
            for (dst, &role) in packed_formats.iter_mut().zip(roles) {
                *dst = PlaneFormat::new(role, layout.sample())
                    .try_with_packing(layout.packing())
                    .map_err(|_| whereat::at!(Error::BadParameter))?;
            }
            packed = PlanarInfo::new(Cow::Borrowed(&packed_formats[..roles.len()]))
                .with_color(Some(Cow::Borrowed(spec.color())));
            &packed
        } else {
            required(context.planar_info())?
        };
        if info.planes.len() != formats.len() {
            return crate::error::located(Error::BadParameter);
        }
        self.apply_external_formats(formats, info)
    }

    fn decode_planar_output(
        &mut self,
        bitstream: &[u8],
        context: Option<&FrameInfo<'_>>,
    ) -> Result<(PlanarBuf, DecodedInfo)> {
        let layout = self.layout;
        let mut formats = [PlaneFormat::new(PlaneRole::Y, SampleType::U8); 4];
        let formats = &mut formats[..layout.plane_count as usize];
        self.output_formats(formats)?;
        if let Some(context) = context {
            self.context_formats(context, formats)?;
        }
        let mut output =
            PlanarBuf::new_zeroed(layout.width, layout.height, formats, RowAlign::Tight)
                .map_err(pixel_error)?;
        let info = self.decode_planar_formats(
            bitstream,
            &mut output.try_as_view_mut().map_err(pixel_error)?,
            formats,
        )?;
        if let Some(context) = context {
            output = output.with_hdr(context.hdr.clone());
            if let Some(planar) = context.planar_info() {
                output = output.with_chroma_siting(planar.chroma_siting);
                if let Some(matrix) = planar.matrix_coefficients {
                    output = output.with_matrix_coefficients(matrix);
                }
                if let Some(range) = planar.range_override {
                    output = output.with_range_override(range);
                }
                if let Some(alpha) = planar.alpha_override {
                    output = output.with_alpha_override(alpha);
                }
            }
            if let Some(color) = context_color(context) {
                output = output.with_color(color.clone());
            }
            if let Some(origin) = context.origin.as_deref() {
                output = output.with_origin(origin.clone());
            }
        }
        Ok((output, info))
    }

    /// Decode a frame into caller-owned, single-slab zenpixels planes.
    ///
    /// Planes must match [`Self::plane_format`] and [`Self::layout`]. They can
    /// be supplied in any order. Stride padding and caller-supplied color facts
    /// remain intact. Output starts at the view's first pixel on the chroma grid.
    pub fn decode_into(
        &mut self,
        bitstream: &[u8],
        output: &mut PlanarViewMut<'_>,
    ) -> Result<DecodedInfo> {
        let mut formats = [PlaneFormat::new(PlaneRole::Y, SampleType::U8); 4];
        let formats = &mut formats[..self.layout.plane_count as usize];
        self.output_formats(formats)?;
        self.decode_planar_formats(bitstream, output, formats)
    }

    /// Decode into an existing view using the same context as `decode_with_context`.
    ///
    /// Retains the caller's metadata and row padding. Any color, range, alpha,
    /// matrix or chroma siting present on both descriptions must agree.
    pub fn decode_into_with_context(
        &mut self,
        bitstream: &[u8],
        context: &FrameInfo<'_>,
        output: &mut PlanarViewMut<'_>,
    ) -> Result<DecodedInfo> {
        let mut formats = [PlaneFormat::new(PlaneRole::Y, SampleType::U8); 4];
        let formats = &mut formats[..self.layout.plane_count as usize];
        self.output_formats(formats)?;
        self.context_formats(context, formats)?;
        let color = context_color(context);
        let planar = context.planar_info();
        let range = planar
            .and_then(|p| p.range_override)
            .or_else(|| color.and_then(ColorSpace::range));
        let alpha = planar
            .and_then(|p| p.alpha_override)
            .or_else(|| color.map(ColorSpace::alpha));
        let matrix = planar.and_then(|p| p.matrix_coefficients);
        let siting = planar.map_or(ChromaSiting::Unknown, |p| p.chroma_siting);
        if contradicts(color, output.color())
            || contradicts(range, output.effective_range())
            || contradicts(alpha, output.effective_alpha())
            || contradicts(matrix, output.matrix_coefficients())
            || (siting != ChromaSiting::Unknown
                && output.chroma_siting() != ChromaSiting::Unknown
                && siting != output.chroma_siting())
        {
            return crate::error::located(Error::BadParameter);
        }
        self.decode_planar_formats(bitstream, output, formats)
    }

    fn decode_planar_formats(
        &mut self,
        bitstream: &[u8],
        output: &mut PlanarViewMut<'_>,
        formats: &[PlaneFormat],
    ) -> Result<DecodedInfo> {
        let layout = self.layout;
        if output.size() != (layout.width, layout.height)
            || output.planes().len() != layout.plane_count as usize
            || !output.orientation().is_identity()
        {
            return crate::error::located(Error::BadParameter);
        }
        let origin = output.crop_origin();
        let rows = self.layout.planes.map(|plane| 0..plane.height);
        let output = self.borrow_output(output.planes_mut(), formats, &rows, origin)?;
        self.decode_raw(bitstream, output).at()
    }

    fn borrow_output<'a>(
        &self,
        output: &'a mut [PlaneViewMut<'_>],
        formats: &[PlaneFormat],
        rows: &[Range<u32>; 4],
        (x, y): (u32, u32),
    ) -> Result<PlanesMut<'a>> {
        let layout = self.layout;
        let mut bytes = core::array::from_fn(|_| (&mut [][..], 0));
        let mut words = core::array::from_fn(|_| (&mut [][..], 0));
        if output.len()
            != rows[..formats.len()]
                .iter()
                .filter(|row| !row.is_empty())
                .count()
        {
            return crate::error::located(Error::BadParameter);
        }
        let mut seen = [false; 4];
        for plane in output {
            let format = plane.format();
            let component = required(formats.iter().position(|p| p.role() == format.role()))?;
            let expected = formats[component];
            let (sx, sy) = expected.subsampling_divisors();
            if seen[component]
                || format.sample() != expected.sample()
                || format.packing().canonicalize(format.sample()) != expected.packing()
                || format.subsampling_divisors() != (sx, sy)
                || plane.size()
                    != (
                        layout.planes[component].width,
                        rows[component].end - rows[component].start,
                    )
                || !x.is_multiple_of(u32::from(sx))
                || !y.is_multiple_of(u32::from(sy))
            {
                return crate::error::located(Error::BadParameter);
            }
            seen[component] = true;
            let (data, stride) = required(plane.as_strided_mut())?;
            if layout.bit_depth == 8 {
                bytes[component] = (data, stride);
            } else {
                // PlaneViewMut validates U16 sample alignment for the data and stride.
                let data = bytemuck::try_cast_slice_mut(data)
                    .map_err(|_| whereat::at!(Error::BadParameter))?;
                words[component] = (data, stride / 2);
            }
        }
        Ok(if layout.bit_depth == 8 {
            PlanesMut::U8(bytes)
        } else {
            PlanesMut::U16(words)
        })
    }

    fn typed_plane_format(&self, component: usize) -> Result<PlaneFormat> {
        self.plane_format(component).ok_or_else(|| {
            whereat::at!(Error::UnsupportedConfiguration(
                "typed planar output requires uniform precision and planar decoder configuration",
            ))
        })
    }
}

fn context_color<'a>(context: &'a FrameInfo<'_>) -> Option<&'a ColorSpace> {
    context
        .planar_info()
        .and_then(|p| p.color.as_deref())
        .or_else(|| context.packed_format().map(|p| p.color()))
}

fn contradicts<T: PartialEq>(a: Option<T>, b: Option<T>) -> bool {
    a.zip(b).is_some_and(|(a, b)| a != b)
}

impl PacketDecoder {
    /// Format of a decoded component. Use `rows()` for the next strip's row range.
    pub fn plane_format(&self, component: usize) -> Option<PlaneFormat> {
        self.decoder.plane_format(component)
    }

    /// Decode one slice into typed component strips, omitting empty row ranges.
    pub fn decode_packet(
        &mut self,
        packet: &[u8],
        output: &mut [PlaneViewMut<'_>],
    ) -> Result<bool> {
        self.decode_packets(core::slice::from_ref(&packet), output)
            .at()
    }

    /// Decode a batch into the exact rows reported by `rows_for_packets`.
    /// The buffers may be in any order. Each role may appear once.
    pub fn decode_packets(
        &mut self,
        packets: &[&[u8]],
        output: &mut [PlaneViewMut<'_>],
    ) -> Result<bool> {
        let rows = self.rows_for_packets(packets.len())?;
        let mut formats = [PlaneFormat::new(PlaneRole::Y, SampleType::U8); 4];
        let formats = &mut formats[..self.decoder.layout.plane_count as usize];
        let result = self
            .decoder
            .output_formats(formats)
            .and_then(|()| self.decoder.borrow_output(output, formats, &rows, (0, 0)));
        match result {
            Ok(output) => self.decode_packets_raw(packets, output).at(),
            Err(error) => {
                self.failed = true;
                Err(error)
            }
        }
    }
}
