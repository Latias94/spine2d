use std::collections::HashMap;
use std::num::NonZeroU64;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{Error, LoadBudget, LoadLimits};

static NEXT_ATLAS_ID: AtomicU64 = AtomicU64::new(1);

/// Unique runtime identity for a loaded [`Atlas`], allowing renderers to bind textures by
/// `(AtlasId, page_index)` instead of ambiguous page filenames.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct AtlasId(NonZeroU64);

impl AtlasId {
    pub(crate) fn next() -> Self {
        let raw = NEXT_ATLAS_ID.fetch_add(1, Ordering::Relaxed);
        Self(NonZeroU64::new(raw).expect("AtlasId counter overflowed"))
    }

    /// Returns the nonzero process-local identifier.
    pub fn raw(self) -> u64 {
        self.0.get()
    }
}

/// Parsed Spine texture atlas containing page metadata and indexed regions.
#[derive(Clone, Debug)]
pub struct Atlas {
    id: AtlasId,
    pages: Vec<AtlasPage>,
    page_path_arcs: Vec<Arc<str>>,
    page_regions: Vec<Vec<usize>>,
    regions: Vec<AtlasRegion>,
    /// First-match-wins region lookup table preserving upstream `Atlas::findRegion` order.
    region_index: HashMap<String, usize>,
    v_flipped: bool,
}

impl Atlas {
    /// Parses a Spine `.atlas` document using default [`LoadLimits`].
    pub fn parse(input: &str) -> Result<Self, Error> {
        Self::parse_with_limits(input, &LoadLimits::default())
    }

    /// Parses a Spine `.atlas` document enforcing `limits`.
    pub fn parse_with_limits(input: &str, limits: &LoadLimits) -> Result<Self, Error> {
        limits.check_input_bytes(input.len(), "atlas")?;
        parse_atlas(input, limits)
    }

    /// Returns the atlas identity used to key texture page bindings.
    pub fn id(&self) -> AtlasId {
        self.id
    }

    /// Returns page metadata in atlas file order.
    pub fn pages(&self) -> &[AtlasPage] {
        &self.pages
    }

    pub(crate) fn page_path_arc(&self, page_index: usize) -> Option<&Arc<str>> {
        self.page_path_arcs.get(page_index)
    }

    /// Returns the regions from all pages in atlas file order.
    pub fn regions(&self) -> &[AtlasRegion] {
        &self.regions
    }

    /// Reports whether the region V coordinates are flipped relative to the atlas file.
    pub fn is_v_flipped(&self) -> bool {
        self.v_flipped
    }

    /// Looks up the first region matching `name` in O(1) time.
    pub fn find_region(&self, name: &str) -> Option<&AtlasRegion> {
        self.region_index
            .get(name)
            .and_then(|&index| self.regions.get(index))
    }

    /// Flips all region V coordinates (`v = 1 - v`, `v2 = 1 - v2`).
    pub fn flip_v(&mut self) {
        self.v_flipped = !self.v_flipped;
        for region in &mut self.regions {
            region.v = 1.0 - region.v;
            region.v2 = 1.0 - region.v2;
        }
    }

    /// Updates a page's pixel dimensions (e.g., when an `.atlas` file omits `size:` and the
    /// actual image dimensions become known during texture loading) and recomputes UVs for
    /// all regions belonging to that page.
    pub fn set_page_size(
        &mut self,
        page_index: usize,
        width: u32,
        height: u32,
    ) -> Result<(), Error> {
        let Some(page) = self.pages.get_mut(page_index) else {
            return Err(Error::InvalidValue {
                message: format!(
                    "atlas page index {page_index} out of bounds (pages: {})",
                    self.pages.len()
                ),
            });
        };
        if page.width == width && page.height == height {
            return Ok(());
        }
        page.width = width;
        page.height = height;

        let page_width = width.max(1) as f32;
        let page_height = height.max(1) as f32;
        if let Some(indices) = self.page_regions.get(page_index) {
            for &region_idx in indices {
                if let Some(region) = self.regions.get_mut(region_idx) {
                    region.recompute_uvs(page_width, page_height, self.v_flipped);
                }
            }
        }
        Ok(())
    }
}

impl FromStr for Atlas {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// Texture and sampler metadata for one page of an [`Atlas`].
#[derive(Clone, Debug)]
pub struct AtlasPage {
    /// Page name as written in the atlas file.
    pub name: String,
    /// Texture path as written in the page header, typically relative to the atlas file.
    pub texture_path: String,
    /// Zero-based index into [`Atlas::pages`].
    pub index: usize,
    /// Pixel format declared by the atlas exporter.
    pub format: AtlasFormat,
    /// Texture width in pixels, or zero if unspecified.
    pub width: u32,
    /// Texture height in pixels, or zero if unspecified.
    pub height: u32,
    /// Whether the page texture uses premultiplied alpha.
    pub pma: bool,
    /// Sampler filter used when the texture is minified.
    pub min_filter: AtlasFilter,
    /// Sampler filter used when the texture is magnified.
    pub mag_filter: AtlasFilter,
    /// Address mode along the U axis.
    pub wrap_u: AtlasWrap,
    /// Address mode along the V axis.
    pub wrap_v: AtlasWrap,
    /// Custom key-value metadata preserved verbatim from the atlas header.
    pub custom_fields: Vec<(String, String)>,
}

/// Texture sampling mode declared for an atlas page.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum AtlasFilter {
    /// Filter name unrecognized by the atlas parser.
    Unknown,
    /// Nearest-texel sampling.
    #[default]
    Nearest,
    /// Linear interpolation between texels.
    Linear,
    /// Linear texel and mip-level interpolation.
    MipMap,
    /// Nearest texel from the nearest mip level.
    MipMapNearestNearest,
    /// Nearest texels interpolated between adjacent mip levels.
    MipMapNearestLinear,
    /// Linear texel sampling from the nearest mip level.
    MipMapLinearNearest,
    /// Linear texel samples interpolated between adjacent mip levels.
    MipMapLinearLinear,
}

impl AtlasFilter {
    /// Returns whether the texel sampling component uses linear interpolation (as opposed to
    /// nearest-neighbor).
    ///
    /// Follows OpenGL / Spine naming (`MipMap<Texel><Mip>`): `MipMapLinearNearest` uses linear
    /// texel filtering, while `MipMapNearestLinear` uses nearest texel filtering.
    pub const fn is_texel_linear(self) -> bool {
        matches!(
            self,
            Self::Linear | Self::MipMap | Self::MipMapLinearNearest | Self::MipMapLinearLinear
        )
    }

    /// Returns whether magnification should use linear filtering (derived from the texel filter
    /// component so all backends agree on mixed mipmap enums).
    pub const fn mag_is_linear(self) -> bool {
        self.is_texel_linear()
    }

    /// Returns whether minification should use linear texel filtering.
    pub const fn min_is_linear(self) -> bool {
        self.is_texel_linear()
    }

    /// Returns whether mip-level blending uses linear interpolation.
    pub const fn mipmap_is_linear(self) -> bool {
        matches!(
            self,
            Self::MipMap | Self::MipMapNearestLinear | Self::MipMapLinearLinear
        )
    }

    /// Returns whether this filter mode selects from a mipmap chain.
    pub const fn uses_mipmaps(self) -> bool {
        !matches!(self, Self::Unknown | Self::Nearest | Self::Linear)
    }
}

/// Pixel format metadata declared for an atlas page.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum AtlasFormat {
    /// Alpha-only texture.
    Alpha,
    /// Single-channel intensity texture.
    Intensity,
    /// Luminance and alpha channels.
    LuminanceAlpha,
    /// Packed RGB with 5, 6, and 5 bits per channel.
    RGB565,
    /// Packed RGBA with 4 bits per channel.
    RGBA4444,
    /// RGB with 8 bits per channel.
    RGB888,
    /// RGBA with 8 bits per channel.
    #[default]
    RGBA8888,
}

/// Texture address mode outside the normalized UV range.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Default)]
pub enum AtlasWrap {
    /// Uses the nearest edge texel outside the texture.
    #[default]
    ClampToEdge,
    /// Tiles the texture with alternating orientation.
    MirroredRepeat,
    /// Tiles the texture with the same orientation.
    Repeat,
}

/// Packed subimage on an atlas page, including its trim, rotation, and UV metadata.
#[derive(Clone, Debug)]
pub struct AtlasRegion {
    name: String,
    page: usize,
    index: i32,
    rotate: bool,
    degrees: i32,
    x: u32,
    y: u32,
    packed_width: u32,
    packed_height: u32,
    offset_x: f32,
    offset_y: f32,
    original_width: u32,
    original_height: u32,
    custom_names: Vec<String>,
    custom_values: Vec<f32>,
    u: f32,
    v: f32,
    u2: f32,
    v2: f32,
    region_width: u32,
    region_height: u32,
}

impl AtlasRegion {
    fn recompute_uvs(&mut self, page_width: f32, page_height: f32, v_flipped: bool) {
        let x2 = u64::from(self.x) + u64::from(self.packed_width);
        let y2 = u64::from(self.y) + u64::from(self.packed_height);
        self.u = self.x as f32 / page_width;
        self.v = self.y as f32 / page_height;
        self.u2 = x2 as f32 / page_width;
        self.v2 = y2 as f32 / page_height;
        self.region_width = self.packed_width;
        self.region_height = self.packed_height;
        if v_flipped {
            self.v = 1.0 - self.v;
            self.v2 = 1.0 - self.v2;
        }
    }

    /// Returns the index of the containing page in [`Atlas::pages`].
    pub fn page(&self) -> usize {
        self.page
    }

    /// Returns the region name used for attachment path lookup.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the optional numeric region index from the atlas, or `-1` if unspecified.
    pub fn index(&self) -> i32 {
        self.index
    }

    /// Returns the pixel offset from the left edge of the atlas page.
    pub fn x(&self) -> u32 {
        self.x
    }

    /// Returns the pixel offset from the top edge of the atlas page.
    pub fn y(&self) -> u32 {
        self.y
    }

    /// Returns the left and bottom trim offsets in pixels relative to the original image.
    pub fn offset(&self) -> [f32; 2] {
        [self.offset_x, self.offset_y]
    }

    /// Returns the left trim offset in pixels.
    pub fn offset_x(&self) -> f32 {
        self.offset_x
    }

    /// Returns the bottom trim offset in pixels.
    pub fn offset_y(&self) -> f32 {
        self.offset_y
    }

    /// Returns the packed rectangle size in page pixels, accounting for packing rotation.
    pub fn packed_size(&self) -> [u32; 2] {
        [self.packed_width, self.packed_height]
    }

    /// Returns the packed rectangle width in page pixels.
    pub fn packed_width(&self) -> u32 {
        self.packed_width
    }

    /// Returns the packed rectangle height in page pixels.
    pub fn packed_height(&self) -> u32 {
        self.packed_height
    }

    /// Returns the original image width and height in pixels before trimming.
    pub fn original_size(&self) -> [u32; 2] {
        [self.original_width, self.original_height]
    }

    /// Returns the original image width in pixels before trimming.
    pub fn original_width(&self) -> u32 {
        self.original_width
    }

    /// Returns the original image height in pixels before trimming.
    pub fn original_height(&self) -> u32 {
        self.original_height
    }

    /// Returns `true` for a 90-degree packing rotation.
    pub fn rotate(&self) -> bool {
        self.rotate
    }

    /// Returns the packing rotation in degrees as stored in the atlas.
    pub fn degrees(&self) -> i32 {
        self.degrees
    }

    /// Returns the names of custom fields in atlas file order.
    pub fn custom_names(&self) -> &[String] {
        &self.custom_names
    }

    /// Returns numeric values from the custom fields flattened in file order.
    pub fn custom_values(&self) -> &[f32] {
        &self.custom_values
    }

    /// Returns the normalized U coordinate at the left edge of the packed rectangle.
    pub fn u(&self) -> f32 {
        self.u
    }

    /// Returns the normalized V coordinate at the first Y edge, respecting atlas V flipping.
    pub fn v(&self) -> f32 {
        self.v
    }

    /// Returns the normalized U coordinate at the right edge of the packed rectangle.
    pub fn u2(&self) -> f32 {
        self.u2
    }

    /// Returns the normalized V coordinate at the opposite Y edge from [`Self::v`].
    pub fn v2(&self) -> f32 {
        self.v2
    }

    /// Returns the packed region width in pixels, equal to [`Self::packed_width`].
    pub fn region_width(&self) -> u32 {
        self.region_width
    }

    /// Returns the packed region height in pixels, equal to [`Self::packed_height`].
    pub fn region_height(&self) -> u32 {
        self.region_height
    }
}

fn parse_atlas(input: &str, limits: &LoadLimits) -> Result<Atlas, Error> {
    let mut budget = LoadBudget::new(*limits);
    let mut pages = Vec::new();
    let mut page_path_arcs = Vec::new();
    let mut page_regions: Vec<Vec<usize>> = Vec::new();
    let mut regions = Vec::new();
    let mut region_index = HashMap::new();

    fn finalize_region(mut region: AtlasRegion, page: &AtlasPage) -> Result<AtlasRegion, Error> {
        if region.original_width == 0 && region.original_height == 0 {
            region.original_width = region.packed_width;
            region.original_height = region.packed_height;
        }
        if region.degrees == 90 {
            std::mem::swap(&mut region.packed_width, &mut region.packed_height);
        }
        if region.x.checked_add(region.packed_width).is_none()
            || region.y.checked_add(region.packed_height).is_none()
        {
            return Err(Error::AtlasParse {
                message: format!(
                    "atlas region '{}' bounds overflow u32 (x={}, y={}, packed={}x{})",
                    region.name, region.x, region.y, region.packed_width, region.packed_height
                ),
            });
        }
        let page_width = page.width.max(1) as f32;
        let page_height = page.height.max(1) as f32;
        region.recompute_uvs(page_width, page_height, false);
        Ok(region)
    }

    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut lines = input.lines().map(str::trim).peekable();

    while matches!(lines.peek(), Some(l) if l.is_empty()) {
        lines.next();
    }

    // Skip optional file-level key: value headers before the first page.
    while matches!(lines.peek(), Some(l) if parse_entry(l).is_some()) {
        lines.next();
    }

    let mut current_page: Option<usize> = None;

    while let Some(line) = lines.next() {
        if line.is_empty() {
            current_page = None;
            continue;
        }

        if let Some(page_index) = current_page {
            budget.check_count(
                "max_atlas_regions",
                regions.len() + 1,
                limits.max_atlas_regions,
                "atlas regions",
            )?;
            budget.charge_bytes(
                std::mem::size_of::<AtlasRegion>() + line.len(),
                "atlas region",
            )?;

            let mut region = AtlasRegion {
                name: line.to_string(),
                page: page_index,
                index: -1,
                rotate: false,
                degrees: 0,
                x: 0,
                y: 0,
                packed_width: 0,
                packed_height: 0,
                offset_x: 0.0,
                offset_y: 0.0,
                original_width: 0,
                original_height: 0,
                custom_names: Vec::new(),
                custom_values: Vec::new(),
                u: 0.0,
                v: 0.0,
                u2: 0.0,
                v2: 0.0,
                region_width: 0,
                region_height: 0,
            };

            while let Some(&entry_line) = lines.peek() {
                let Some((key, value)) = parse_entry(entry_line) else {
                    break;
                };
                lines.next();

                match key {
                    "rotate" => {
                        let degrees = parse_degrees(value);
                        region.rotate = degrees == 90;
                        region.degrees = degrees;
                    }
                    "bounds" => {
                        let (x, y, w, h) =
                            parse_quad_u32(value).ok_or_else(|| Error::AtlasParse {
                                message: format!("invalid region bounds: {value}"),
                            })?;
                        region.x = x;
                        region.y = y;
                        region.packed_width = w;
                        region.packed_height = h;
                    }
                    "xy" => {
                        let (x, y) = parse_pair_u32(value).ok_or_else(|| Error::AtlasParse {
                            message: format!("invalid region xy: {value}"),
                        })?;
                        region.x = x;
                        region.y = y;
                    }
                    "size" => {
                        let (w, h) = parse_pair_u32(value).ok_or_else(|| Error::AtlasParse {
                            message: format!("invalid region size: {value}"),
                        })?;
                        region.packed_width = w;
                        region.packed_height = h;
                    }
                    "orig" => {
                        let (w, h) = parse_pair_u32(value).ok_or_else(|| Error::AtlasParse {
                            message: format!("invalid region orig: {value}"),
                        })?;
                        region.original_width = w;
                        region.original_height = h;
                    }
                    "offset" => {
                        let (x, y) = parse_pair_i32(value).ok_or_else(|| Error::AtlasParse {
                            message: format!("invalid region offset: {value}"),
                        })?;
                        region.offset_x = x as f32;
                        region.offset_y = y as f32;
                    }
                    "offsets" => {
                        let (x, y, w, h) =
                            parse_quad_i32_u32(value).ok_or_else(|| Error::AtlasParse {
                                message: format!("invalid region offsets: {value}"),
                            })?;
                        region.offset_x = x as f32;
                        region.offset_y = y as f32;
                        region.original_width = w;
                        region.original_height = h;
                    }
                    "index" => {
                        region.index = value.parse().unwrap_or(-1);
                    }
                    _ => {
                        let parsed_values = parse_region_values(value);
                        budget.charge_bytes(
                            std::mem::size_of::<String>()
                                + key.len()
                                + parsed_values.len() * std::mem::size_of::<f32>(),
                            "atlas region custom field",
                        )?;
                        region.custom_names.push(key.to_string());
                        region.custom_values.extend(parsed_values);
                    }
                }
            }

            let idx = regions.len();
            region_index.entry(region.name.clone()).or_insert(idx);
            let page = &pages[page_index];
            regions.push(finalize_region(region, page)?);
            page_regions[page_index].push(idx);
        } else {
            budget.check_count(
                "max_atlas_pages",
                pages.len() + 1,
                limits.max_atlas_pages,
                "atlas pages",
            )?;
            budget.charge_bytes(
                std::mem::size_of::<AtlasPage>() + line.len() * 2,
                "atlas page",
            )?;

            let page_index = pages.len();
            page_path_arcs.push(Arc::<str>::from(line));
            page_regions.push(Vec::new());
            pages.push(AtlasPage {
                name: line.to_string(),
                texture_path: line.to_string(),
                index: page_index,
                format: AtlasFormat::default(),
                width: 0,
                height: 0,
                pma: false,
                min_filter: AtlasFilter::default(),
                mag_filter: AtlasFilter::default(),
                wrap_u: AtlasWrap::default(),
                wrap_v: AtlasWrap::default(),
                custom_fields: Vec::new(),
            });
            current_page = Some(page_index);

            while let Some(&entry_line) = lines.peek() {
                let Some((key, value)) = parse_entry(entry_line) else {
                    break;
                };
                lines.next();

                match key {
                    "format" => {
                        pages[page_index].format = parse_format(value);
                    }
                    "size" => {
                        let (w, h) = parse_pair_u32(value).ok_or_else(|| Error::AtlasParse {
                            message: format!("invalid page size: {value}"),
                        })?;
                        pages[page_index].width = w;
                        pages[page_index].height = h;
                    }
                    "filter" => {
                        let (min, mag) = if value.contains(',') {
                            let (a, b) =
                                parse_pair_str(value).ok_or_else(|| Error::AtlasParse {
                                    message: format!("invalid page filter: {value}"),
                                })?;
                            (parse_filter(a), parse_filter(b))
                        } else {
                            let f = parse_filter(value);
                            (f, f)
                        };
                        pages[page_index].min_filter = min;
                        pages[page_index].mag_filter = mag;
                    }
                    "repeat" => {
                        let (wrap_u, wrap_v) = parse_repeat(value);
                        pages[page_index].wrap_u = wrap_u;
                        pages[page_index].wrap_v = wrap_v;
                    }
                    "pma" => {
                        pages[page_index].pma = matches!(value, "true");
                    }
                    _ => {
                        budget.charge_bytes(
                            std::mem::size_of::<(String, String)>() + key.len() + value.len(),
                            "atlas page custom field",
                        )?;
                        pages[page_index]
                            .custom_fields
                            .push((key.to_string(), value.to_string()));
                    }
                }
            }
        }
    }

    if pages.is_empty() {
        return Err(Error::AtlasParse {
            message: "empty atlas".to_string(),
        });
    }

    Ok(Atlas {
        id: AtlasId::next(),
        pages,
        page_path_arcs,
        page_regions,
        regions,
        region_index,
        v_flipped: false,
    })
}

fn parse_entry(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let (key, value) = line.split_once(':')?;
    Some((key.trim(), value.trim()))
}

fn parse_pair_u32(value: &str) -> Option<(u32, u32)> {
    let mut it = value.split(',').map(str::trim);
    let a = it.next()?.parse().ok()?;
    let b = it.next()?.parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some((a, b))
}

fn parse_pair_str(value: &str) -> Option<(&str, &str)> {
    let mut it = value.split(',').map(str::trim);
    let a = it.next()?;
    let b = it.next()?;
    if it.next().is_some() {
        return None;
    }
    Some((a, b))
}

fn parse_region_values(value: &str) -> Vec<f32> {
    value
        .split(',')
        .take(4)
        .map(|part| part.trim().parse::<i32>().unwrap_or(0) as f32)
        .collect()
}

fn parse_format(value: &str) -> AtlasFormat {
    match value {
        "Alpha" => AtlasFormat::Alpha,
        "Intensity" => AtlasFormat::Intensity,
        "LuminanceAlpha" => AtlasFormat::LuminanceAlpha,
        "RGB565" => AtlasFormat::RGB565,
        "RGBA4444" => AtlasFormat::RGBA4444,
        "RGB888" => AtlasFormat::RGB888,
        "RGBA8888" => AtlasFormat::RGBA8888,
        _ => AtlasFormat::RGBA8888,
    }
}

fn parse_quad_u32(value: &str) -> Option<(u32, u32, u32, u32)> {
    let mut it = value.split(',').map(|s| s.trim().parse::<u32>().ok());
    let quad = (
        it.next().flatten()?,
        it.next().flatten()?,
        it.next().flatten()?,
        it.next().flatten()?,
    );
    if it.next().is_some() {
        return None;
    }
    Some(quad)
}

fn parse_pair_i32(value: &str) -> Option<(i32, i32)> {
    let mut it = value.split(',').map(str::trim);
    let a = it.next()?.parse().ok()?;
    let b = it.next()?.parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some((a, b))
}

fn parse_quad_i32_u32(value: &str) -> Option<(i32, i32, u32, u32)> {
    let mut it = value.split(',').map(str::trim);
    let quad = (
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    );
    if it.next().is_some() {
        return None;
    }
    Some(quad)
}

fn parse_degrees(value: &str) -> i32 {
    match value {
        "true" => 90,
        "false" => 0,
        _ => value.parse::<i32>().unwrap_or(0),
    }
}

fn parse_filter(value: &str) -> AtlasFilter {
    match value {
        "Nearest" => AtlasFilter::Nearest,
        "Linear" => AtlasFilter::Linear,
        "MipMap" => AtlasFilter::MipMap,
        "MipMapNearestNearest" => AtlasFilter::MipMapNearestNearest,
        "MipMapNearestLinear" => AtlasFilter::MipMapNearestLinear,
        "MipMapLinearNearest" => AtlasFilter::MipMapLinearNearest,
        "MipMapLinearLinear" => AtlasFilter::MipMapLinearLinear,
        _ => AtlasFilter::Unknown,
    }
}

fn parse_repeat(value: &str) -> (AtlasWrap, AtlasWrap) {
    let wrap_u = if value.contains('x') {
        AtlasWrap::Repeat
    } else {
        AtlasWrap::ClampToEdge
    };
    let wrap_v = if value.contains('y') {
        AtlasWrap::Repeat
    } else {
        AtlasWrap::ClampToEdge
    };
    (wrap_u, wrap_v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_minimal_atlas_and_first_match_wins() {
        let atlas = r#"
page.png
size: 64,64
scale: 0.5
pma: true
filter: Linear, Linear
head
  rotate: false
  xy: 0, 0
  size: 16, 8
head
  xy: 32, 32
  size: 4, 4
"#
        .parse::<Atlas>()
        .unwrap();

        assert_eq!(atlas.pages().len(), 1);
        assert_eq!(atlas.pages()[0].name, "page.png");
        assert_eq!(
            atlas.pages()[0].custom_fields,
            vec![("scale".into(), "0.5".into())]
        );
        let region = atlas.find_region("head").unwrap();
        assert_eq!(region.x(), 0);
        assert_eq!(region.packed_size(), [16, 8]);
    }

    #[test]
    fn parse_atlas_without_size_allows_deferred_set_page_size() {
        let mut atlas = r#"
page.png
head
  rotate: true
  xy: 16, 32
  size: 16, 8
"#
        .parse::<Atlas>()
        .unwrap();

        assert_eq!(atlas.pages()[0].width, 0);
        assert_eq!(atlas.pages()[0].height, 0);

        atlas.set_page_size(0, 64, 64).unwrap();
        let region = atlas.find_region("head").unwrap();
        assert_eq!(region.packed_size(), [8, 16]);
        assert!((region.u() - 16.0 / 64.0).abs() <= 1.0e-6);
        assert!((region.v() - 32.0 / 64.0).abs() <= 1.0e-6);
        assert!((region.u2() - 24.0 / 64.0).abs() <= 1.0e-6);
        assert!((region.v2() - 48.0 / 64.0).abs() <= 1.0e-6);

        atlas.flip_v();
        let region = atlas.find_region("head").unwrap();
        assert!((region.v() - (1.0 - 32.0 / 64.0)).abs() <= 1.0e-6);
        assert!((region.v2() - (1.0 - 48.0 / 64.0)).abs() <= 1.0e-6);
    }

    #[test]
    fn parse_atlas_respects_load_limits() {
        let limits = LoadLimits {
            max_atlas_regions: 1,
            ..LoadLimits::default()
        };
        let err = Atlas::parse_with_limits(
            "page.png\nsize: 32,32\nr0\n  bounds: 0,0,1,1\nr1\n  bounds: 1,1,1,1\n",
            &limits,
        )
        .unwrap_err();
        assert!(matches!(
            err,
            Error::LimitExceeded {
                limit: "max_atlas_regions",
                ..
            }
        ));
    }
}
