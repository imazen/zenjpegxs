//! Native frame decoding to zenpixels planes.
use super::{DecodedInfo, Decoder};
use crate::{
    Error, PlanesMut, Result,
    pixels::{pixel_error, required},
};
use whereat::ResultAtExt as _;
use zenpixels::{
    BitPacking, PlanarBuf, PlanarViewMut, PlaneFormat, PlaneRole, RowAlign, SampleType,
};

impl Decoder {
    /// Precision declared in the codestream for one component in stream order.
    ///
    /// Packed output can represent multiple components in a single plane. The
    /// legacy [`Self::decode`] path follows the C decoder's uniform output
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
    pub fn decode_planar(&mut self, bitstream: &[u8]) -> Result<(PlanarBuf, DecodedInfo)> {
        let layout = self.layout;
        let mut formats = [PlaneFormat::new(PlaneRole::Y, SampleType::U8); 4];
        let formats = &mut formats[..layout.plane_count as usize];
        for (i, format) in formats.iter_mut().enumerate() {
            *format = self.typed_plane_format(i)?;
        }
        let mut output =
            PlanarBuf::new_zeroed(layout.width, layout.height, formats, RowAlign::Tight)
                .map_err(pixel_error)?;
        let info = self.decode_into_planar(
            bitstream,
            &mut output.try_as_view_mut().map_err(pixel_error)?,
        )?;
        Ok((output, info))
    }

    /// Decode a frame into caller-owned, single-slab zenpixels planes.
    ///
    /// Planes must match [`Self::plane_format`] and [`Self::layout`]. They can
    /// be supplied in any order. Stride padding and caller-supplied color facts
    /// remain intact. Output starts at the view's first pixel on the chroma grid.
    pub fn decode_into_planar(
        &mut self,
        bitstream: &[u8],
        output: &mut PlanarViewMut<'_>,
    ) -> Result<DecodedInfo> {
        let layout = self.layout;
        if output.size() != (layout.width, layout.height)
            || output.planes().len() != layout.plane_count as usize
            || !output.orientation().is_identity()
        {
            return crate::error::located(Error::BadParameter);
        }
        let (x, y) = output.crop_origin();
        let roles = layout.format.plane_roles();
        self.typed_plane_format(0)?;
        let mut bytes = core::array::from_fn(|_| (&mut [][..], 0));
        let mut words = core::array::from_fn(|_| (&mut [][..], 0));
        for plane in output.planes_mut() {
            let format = plane.format();
            let component = required(roles.iter().position(|&role| role == format.role()))?;
            let expected = self.typed_plane_format(component)?;
            let (sx, sy) = expected.subsampling_divisors();
            if format.sample() != expected.sample()
                || format.packing().canonicalize(format.sample()) != expected.packing()
                || format.subsampling_divisors() != (sx, sy)
                || plane.size()
                    != (
                        layout.planes[component].width,
                        layout.planes[component].height,
                    )
                || !x.is_multiple_of(u32::from(sx))
                || !y.is_multiple_of(u32::from(sy))
            {
                return crate::error::located(Error::BadParameter);
            }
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
        let output = if layout.bit_depth == 8 {
            PlanesMut::U8(bytes)
        } else {
            PlanesMut::U16(words)
        };
        self.decode(bitstream, output).at()
    }

    fn typed_plane_format(&self, component: usize) -> Result<PlaneFormat> {
        self.plane_format(component).ok_or_else(|| {
            whereat::at!(Error::UnsupportedConfiguration(
                "typed planar output requires uniform precision and planar decoder configuration",
            ))
        })
    }
}
