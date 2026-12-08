//! DDS replacements supplied by the user. Nookery uses the data directory's texture_pack
//! folder (pc/src/acgc_texture_replacements.cpp); the lookup follows Dolphin's tex1 names.

use ddsfile::{Caps2, D3D10ResourceDimension, Dds, DxgiFormat, MiscFlag};
use gc_runtime::gx::DolphinTextureKey;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_ENTRIES: usize = 100_000;
const MAX_DEPTH: usize = 12;
const MAX_DDS_BYTES: u64 = 64 << 20;
const MAX_DIMENSION: u32 = 8192;
const CPU_BUDGET: usize = 128 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Palette {
    None,
    Hash(u64),
    Any,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Name {
    width: u32,
    height: u32,
    format: u32,
    mipmapped: bool,
    texels: Option<u64>,
    palette: Palette,
}

impl Name {
    fn parse(path: &Path) -> Option<Self> {
        if !path.extension()?.to_str()?.eq_ignore_ascii_case("dds") {
            return None;
        }
        let mut parts = path.file_stem()?.to_str()?.split('_').peekable();
        if parts.next()? != "tex1" {
            return None;
        }
        let (width, height) = parts.next()?.split_once('x')?;
        let (width, height) = (width.parse().ok()?, height.parse().ok()?);
        if !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
            return None;
        }
        let mipmapped = parts.next_if_eq(&"m").is_some();
        let texels = match parts.next()? {
            "$" => None,
            hash => Some(hex_hash(hash)?),
        };
        let next = parts.next()?;
        let (palette, format) = if matches!(next.len(), 16) || next == "$" {
            let palette = if next == "$" {
                Palette::Any
            } else {
                Palette::Hash(hex_hash(next)?)
            };
            (palette, parts.next()?)
        } else {
            (Palette::None, next)
        };
        let format = format.parse().ok()?;
        if !matches!(format, 0..=6 | 8..=10 | 14)
            || matches!(palette, Palette::None) == matches!(format, 8..=10)
            || (texels.is_none() && palette == Palette::Any)
            || !matches!(parts.next(), None | Some("arb"))
            || parts.next().is_some()
        {
            return None;
        }
        Some(Self {
            width,
            height,
            format,
            mipmapped,
            texels,
            palette,
        })
    }
}

fn hex_hash(value: &str) -> Option<u64> {
    if value.len() != 16 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(value, 16).ok()
}

#[derive(Default)]
pub struct TexturePack {
    index: HashMap<Name, usize>,
    paths: Vec<PathBuf>,
}

impl TexturePack {
    pub fn load(root: &Path) -> io::Result<Self> {
        let mut candidates = Vec::new();
        let mut dirs = vec![(root.to_path_buf(), 0)];
        let mut visited = 0;
        while let Some((dir, depth)) = dirs.pop() {
            for entry in fs::read_dir(dir)? {
                visited += 1;
                if visited > MAX_ENTRIES {
                    return Err(io::Error::other("too many entries in the texture pack"));
                }
                let entry = entry?;
                let kind = entry.file_type()?;
                if kind.is_dir() && depth < MAX_DEPTH {
                    dirs.push((entry.path(), depth + 1));
                } else if kind.is_file() {
                    let path = entry.path();
                    if let Some(name) = Name::parse(&path) {
                        candidates.push((path, name));
                    }
                }
            }
        }
        // Use a stable first path when two names resolve to the same identity.
        candidates.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
        let mut pack = Self::default();
        for (path, name) in candidates {
            if let std::collections::hash_map::Entry::Vacant(entry) = pack.index.entry(name) {
                entry.insert(pack.paths.len());
                pack.paths.push(path);
            }
        }
        Ok(pack)
    }

    pub fn discover() -> Option<Self> {
        let override_path = std::env::var_os("AC_TEXTURE_PACK");
        let root = override_path
            .as_ref()
            .map_or_else(default_root, PathBuf::from);
        let root = ["GAFE01", "GAF"]
            .into_iter()
            .map(|game| root.join(game))
            .find(|path| fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir()))
            .unwrap_or(root);
        match Self::load(&root) {
            Ok(pack) if pack.paths.is_empty() => {
                eprintln!(
                    "[ac] HD textures: no Dolphin DDS replacements in {}",
                    root.display()
                );
                None
            }
            Ok(pack) => {
                eprintln!(
                    "[ac] HD textures: indexed {} replacements in {}",
                    pack.paths.len(),
                    root.display()
                );
                Some(pack)
            }
            Err(error) => {
                if override_path.is_some() || error.kind() != io::ErrorKind::NotFound {
                    eprintln!(
                        "[ac] HD textures: could not index {}: {error}",
                        root.display()
                    );
                }
                None
            }
        }
    }

    /// Exact hash pair first, then the palette wildcard, then the texture wildcard (Dolphin order).
    fn candidates(&self, source: DolphinTextureKey) -> impl Iterator<Item = usize> + '_ {
        let exact = Name {
            width: source.width,
            height: source.height,
            format: source.format,
            mipmapped: source.mipmapped,
            texels: Some(source.texture_hash),
            palette: source.palette_hash.map_or(Palette::None, Palette::Hash),
        };
        let palette_wildcard = source.palette_hash.map(|_| Name {
            palette: Palette::Any,
            ..exact
        });
        [
            Some(exact),
            palette_wildcard,
            Some(Name {
                texels: None,
                ..exact
            }),
        ]
        .into_iter()
        .flatten()
        .filter_map(|name| self.index.get(&name).copied())
    }
}

fn default_root() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    base.map(|dir| dir.join("AnimalCrossingRustPort"))
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(Path::to_path_buf))
        })
        .unwrap_or_else(|| PathBuf::from("."))
        .join("texture_pack")
}

pub struct DecodedTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy)]
enum Codec {
    Bc1,
    Bc3,
    Bc7,
}

impl Codec {
    fn block_bytes(self) -> usize {
        match self {
            Self::Bc1 => 8,
            Self::Bc3 | Self::Bc7 => 16,
        }
    }

    fn decode(self, bytes: &[u8], rgba: &mut [u8]) {
        match self {
            Self::Bc1 => bcdec_rs::bc1(bytes, rgba, 16),
            Self::Bc3 => bcdec_rs::bc3(bytes, rgba, 16),
            Self::Bc7 => bcdec_rs::bc7(bytes, rgba, 16),
        }
    }
}

struct DdsImage {
    dds: Dds,
    codec: Codec,
    width: u32,
    height: u32,
}

impl DdsImage {
    fn open(path: &Path, native: (u32, u32)) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_file() || metadata.len() > MAX_DDS_BYTES {
            return Err(io::Error::other(
                "expected a regular DDS file of at most 64 MiB",
            ));
        }
        let file = File::open(path)?;
        let mut bounded = file.take(MAX_DDS_BYTES + 1);
        let image = Self::read(&mut bounded, native)?;
        if bounded.limit() == 0 {
            return Err(io::Error::other("DDS exceeds 64 MiB"));
        }
        Ok(image)
    }

    fn read(reader: impl Read, (native_width, native_height): (u32, u32)) -> io::Result<Self> {
        let dds = Dds::read(reader).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let codec = match dds.get_dxgi_format() {
            Some(DxgiFormat::BC1_UNorm | DxgiFormat::BC1_UNorm_sRGB) => Codec::Bc1,
            Some(DxgiFormat::BC3_UNorm | DxgiFormat::BC3_UNorm_sRGB) => Codec::Bc3,
            Some(DxgiFormat::BC7_UNorm | DxgiFormat::BC7_UNorm_sRGB) => Codec::Bc7,
            _ => {
                return Err(io::Error::other(
                    "DDS format must be BC1/DXT1, BC3/DXT5 or BC7",
                ));
            }
        };
        if dds.get_depth() != 1
            || dds
                .header
                .caps2
                .intersects(Caps2::CUBEMAP | Caps2::CUBEMAP_ALLFACES | Caps2::VOLUME)
            || dds.header10.as_ref().is_some_and(|header| {
                header.array_size != 1
                    || header.resource_dimension != D3D10ResourceDimension::Texture2D
                    || header.misc_flag.contains(MiscFlag::TEXTURECUBE)
            })
        {
            return Err(io::Error::other("DDS must contain a single 2D texture"));
        }
        let (width, height) = (dds.get_width(), dds.get_height());
        if !(1..=MAX_DIMENSION).contains(&width)
            || !(1..=MAX_DIMENSION).contains(&height)
            || (width as usize) * (height as usize) * 4 > CPU_BUDGET
        {
            return Err(io::Error::other(
                "DDS dimensions exceed the replacement limit",
            ));
        }
        if !width.is_multiple_of(native_width)
            || !height.is_multiple_of(native_height)
            || width / native_width != height / native_height
        {
            return Err(io::Error::other(
                "DDS must be an integer upscale with the original aspect ratio",
            ));
        }
        let mip_count = dds.get_num_mipmap_levels();
        if !(1..=width.max(height).ilog2() + 1).contains(&mip_count) {
            return Err(io::Error::other("invalid DDS mip count"));
        }
        let payload: usize = (0..mip_count)
            .map(|level| {
                block_count((width >> level).max(1), (height >> level).max(1)) * codec.block_bytes()
            })
            .sum();
        if dds.data.len() != payload {
            return Err(io::Error::other("DDS block payload has the wrong length"));
        }
        Ok(Self {
            dds,
            codec,
            width,
            height,
        })
    }

    fn decode(self) -> DecodedTexture {
        let (width, height) = (self.width as usize, self.height as usize);
        let mut rgba = vec![0_u8; width * height * 4];
        let blocks_per_row = width.div_ceil(4);
        let mut block = [0_u8; 64];
        for (i, bytes) in self
            .dds
            .data
            .chunks_exact(self.codec.block_bytes())
            .take(block_count(self.width, self.height))
            .enumerate()
        {
            self.codec.decode(bytes, &mut block);
            let (x, y) = ((i % blocks_per_row) * 4, (i / blocks_per_row) * 4);
            let row_bytes = (width - x).min(4) * 4;
            for row in 0..(height - y).min(4) {
                let out = ((y + row) * width + x) * 4;
                rgba[out..out + row_bytes].copy_from_slice(&block[row * 16..row * 16 + row_bytes]);
            }
        }
        DecodedTexture {
            width: self.width,
            height: self.height,
            rgba,
        }
    }
}

fn block_count(width: u32, height: u32) -> usize {
    (width.div_ceil(4) * height.div_ceil(4)) as usize
}

/// The renderer owns the caches. Guest RAM and game threads never see replacement image data.
pub struct PackCache {
    index: Arc<TexturePack>,
    ready: HashMap<usize, (Arc<DecodedTexture>, u64)>,
    failed: HashSet<usize>,
    bytes: usize,
}

pub enum Replacement {
    Missing,
    Deferred,
    Ready(Arc<DecodedTexture>),
}

impl PackCache {
    pub fn new(index: Arc<TexturePack>) -> Self {
        Self {
            index,
            ready: HashMap::new(),
            failed: HashSet::new(),
            bytes: 0,
        }
    }

    pub fn replacement(
        &mut self,
        source: DolphinTextureKey,
        tick: u64,
        max_dimension: u32,
        mut admit: impl FnMut(usize) -> bool,
    ) -> Replacement {
        let index = Arc::clone(&self.index);
        for id in index.candidates(source) {
            if self.failed.contains(&id) {
                continue;
            }
            if let Some((texture, used)) = self.ready.get_mut(&id) {
                if !admit(texture.rgba.len()) {
                    return Replacement::Deferred;
                }
                *used = tick;
                return Replacement::Ready(Arc::clone(texture));
            }
            let path = &index.paths[id];
            let image = match DdsImage::open(path, (source.width, source.height)) {
                Ok(image) if image.width <= max_dimension && image.height <= max_dimension => image,
                Ok(_) => {
                    eprintln!(
                        "[ac] HD textures: {} exceeds the GPU texture size limit",
                        path.display()
                    );
                    self.failed.insert(id);
                    continue;
                }
                Err(error) => {
                    eprintln!("[ac] HD textures: ignoring {}: {error}", path.display());
                    self.failed.insert(id);
                    continue;
                }
            };
            let bytes = (image.width as usize) * (image.height as usize) * 4;
            if !admit(bytes) {
                return Replacement::Deferred;
            }
            while self.bytes + bytes > CPU_BUDGET {
                let Some(old) = self
                    .ready
                    .iter()
                    .min_by_key(|(id, (_, used))| (*used, **id))
                    .map(|(&id, _)| id)
                else {
                    break;
                };
                if let Some((texture, _)) = self.ready.remove(&old) {
                    self.bytes -= texture.rgba.len();
                }
            }
            let texture = Arc::new(image.decode());
            self.bytes += bytes;
            self.ready.insert(id, (Arc::clone(&texture), tick));
            return Replacement::Ready(texture);
        }
        Replacement::Missing
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempPack(PathBuf);

    impl TempPack {
        fn new() -> Self {
            let time = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path =
                std::env::temp_dir().join(format!("ac-textures-{}-{time}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempPack {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture_dds(format: DxgiFormat, width: u32, height: u32) -> Dds {
        Dds::new_dxgi(ddsfile::NewDxgiParams {
            height,
            width,
            depth: None,
            format,
            mipmap_levels: Some(1),
            array_layers: None,
            caps2: None,
            is_cubemap: false,
            resource_dimension: D3D10ResourceDimension::Texture2D,
            alpha_mode: ddsfile::AlphaMode::Unknown,
        })
        .unwrap()
    }

    fn fixture_key() -> DolphinTextureKey {
        let mut raw = vec![0x37; 32];
        raw.extend([0xff; 32]); // Mip 1 must not participate in the name hash.
        let palette: Vec<u8> = (0..32).collect();
        DolphinTextureKey::from_native(8, 8, 8, false, &raw, &palette).unwrap()
    }

    #[test]
    fn native_mip_and_used_palette_match_dolphin_xxh64_vectors() {
        let source = fixture_key();
        assert_eq!(source.texture_hash, 0x3a99_bec4_fc44_770b);
        assert_eq!(source.palette_hash, Some(0x5970_b94d_709e_7117));
        assert!(DolphinTextureKey::from_native(8, 8, 8, false, &[0x37; 32], &[0; 15]).is_none());
        let raw_c14 = [0xc1, 0x00].repeat(16);
        let mut palette_c14 = vec![0; 514];
        palette_c14[512..514].copy_from_slice(&[1, 2]);
        let source =
            DolphinTextureKey::from_native(4, 4, 10, false, &raw_c14, &palette_c14).unwrap();
        assert_eq!(source.palette_hash, Some(0x7a81_3dfd_3986_be46));
    }

    #[test]
    fn exact_then_wildcard_lookup_caches_valid_dds_and_remembers_corruption() {
        let temp = TempPack::new();
        let exact = temp
            .0
            .join("tex1_8x8_3a99bec4fc44770b_5970b94d709e7117_8.dds");
        let wildcard = temp.0.join("tex1_8x8_3a99bec4fc44770b_$_8.dds");
        fs::write(&exact, b"DDS ").unwrap();
        let dds = fixture_dds(DxgiFormat::BC7_UNorm, 16, 16);
        dds.write(&mut File::create(wildcard).unwrap()).unwrap();
        let index = TexturePack::load(&temp.0).unwrap();
        let source = fixture_key();
        assert_eq!(index.candidates(source).count(), 2);
        assert_eq!(
            index
                .candidates(DolphinTextureKey {
                    mipmapped: true,
                    ..source
                })
                .count(),
            0
        );
        assert_eq!(
            index
                .candidates(DolphinTextureKey {
                    format: 9,
                    ..source
                })
                .count(),
            0
        );
        let mut cache = PackCache::new(Arc::new(index));
        assert!(matches!(
            cache.replacement(source, 1, 8192, |_| false),
            Replacement::Deferred
        ));
        assert!(cache.ready.is_empty());
        let Replacement::Ready(first) = cache.replacement(source, 2, 8192, |_| true) else {
            panic!("a corrupt exact match should fall back to the valid palette wildcard");
        };
        assert_eq!(
            (first.width, first.height, first.rgba.len()),
            (16, 16, 1024)
        );
        let Replacement::Ready(second) = cache.replacement(source, 3, 8192, |_| true) else {
            panic!("the replacement should remain available");
        };
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(cache.failed.len(), 1);
        assert_eq!(cache.bytes, 1024);
    }

    #[test]
    fn rejects_truncated_payload_and_incompatible_shape() {
        let mut dds = fixture_dds(DxgiFormat::BC3_UNorm, 8, 8);
        let mut bytes = Vec::new();
        dds.write(&mut bytes).unwrap();
        assert!(DdsImage::read(bytes.as_slice(), (4, 8)).is_err());
        dds.data.pop();
        bytes.clear();
        dds.write(&mut bytes).unwrap();
        assert!(DdsImage::read(bytes.as_slice(), (4, 4)).is_err());
    }

    pub(crate) fn decoded_bc1_fixture() -> DecodedTexture {
        let mut dds = fixture_dds(DxgiFormat::BC1_UNorm, 6, 2);
        // Top-left palette entry in RGB565 is red. Exercise partial BC blocks on both axes.
        for block in dds.data.chunks_exact_mut(8) {
            block[..2].copy_from_slice(&[0x00, 0xf8]);
        }
        let mut bytes = Vec::new();
        dds.write(&mut bytes).unwrap();
        DdsImage::read(bytes.as_slice(), (3, 1)).unwrap().decode()
    }

    #[test]
    #[ignore = "requires the user's ACHD V25 directory and extracted vanilla assets"]
    fn achd_v25_matches_vanilla_mip_and_palette() {
        let root = PathBuf::from(std::env::var_os("AC_TEST_TEXTURE_PACK").expect("ACHD V25 root"));
        let assets = PathBuf::from(
            std::env::var_os("AC_TEST_GAFE01_ASSETS").expect("extracted GAFE01 assets"),
        );
        let index = Arc::new(TexturePack::load(&root).unwrap());
        eprintln!("ACHD V25 unique replacement names: {}", index.paths.len());
        // V25 contains duplicate names in different categories. Count indexed identities.
        assert!(index.paths.len() > 18_000);
        let mut cache = PackCache::new(index);
        let ant = fs::read(assets.join("act_ant_tex.bin")).unwrap();
        let fish = fs::read(assets.join("act_f01_funa_tex.bin")).unwrap();
        let fish_palette = fs::read(assets.join("act_f01_funa_pal.bin")).unwrap();
        for (raw, palette, format, hash, tlut) in [
            (ant.as_slice(), &[][..], 0, 0xd27c_4e79_fa7e_1ef7, None),
            (
                fish.as_slice(),
                fish_palette.as_slice(),
                8,
                0x6d4b_c677_9162_b9e0,
                Some(0xcb4b_ee95_5418_098f),
            ),
        ] {
            let source =
                DolphinTextureKey::from_native(32, 32, format, false, raw, palette).unwrap();
            assert_eq!((source.texture_hash, source.palette_hash), (hash, tlut));
            let Replacement::Ready(hd) = cache.replacement(source, 1, 8192, |_| true) else {
                panic!("no usable replacement for vanilla key {source:?}");
            };
            assert!(hd.width > 32 && hd.height > 32);
            eprintln!("ACHD V25 matched {source:?} at {}x{}", hd.width, hd.height);
        }
    }
}
