//! What the front end reads through the engine's registries: the reader archives
//! (`CRdrArchive::FindRdr`: each registered archive in turn, the file by its base name) and the
//! textures of the loaded libraries (`CAssetList::GetTexHandle`: each library's list in order, a
//! texture's name in any case).

use crate::font::FontTex;
use gamez::files::Files;
use gamez::rdr::{self, Value};
use gamez::tex::{self, Texture};
use gamez::zar::Zar;

/// `CRdrArchive::m_list`: archives by path, in registration order.
#[derive(Default)]
pub struct RdrArchives {
    pub archives: Vec<(String, Option<Zar>)>,
}

impl RdrArchives {
    /// `AddArchive(name, path)`: registered once by its joined path; opened as `ReOpen(1, 1)`.
    pub fn add(&mut self, files: &mut Files, name: &str, path: &str) {
        let full = format!("{path}/{name}");
        if self.archives.iter().any(|(p, _)| p.eq_ignore_ascii_case(&full)) {
            return;
        }
        let z = files.open(&full).and_then(|b| Zar::open(&b, 1, 1));
        self.archives.push((full, z));
    }

    /// CMission::Init's and CMenuState::Init's archives: run/ui and run's readerc.zar.
    pub fn front_end(files: &mut Files) -> RdrArchives {
        let mut a = RdrArchives::default();
        a.add(files, "readerc.zar", "run/ui");
        a.add(files, "readerc.zar", "run");
        a
    }

    /// `zrdr_read(name, 0, flags)` through `FindRdr`: the first archive holding the base name.
    pub fn read(&self, name: &str) -> Option<Value> {
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        for (_, z) in &self.archives {
            let Some(z) = z else { continue };
            if let Some(k) = z.root.find(base.as_bytes()) {
                return rdr::create(z.fetch(k)?);
            }
        }
        None
    }
}

/// A library's textures as `LoadTextures_PS2` read them: (name, texture).
pub struct TexLib {
    pub name: String,
    pub textures: Vec<(Vec<u8>, Texture)>,
}

/// The loaded libraries' textures, searched in order.
#[derive(Default)]
pub struct TexLibs {
    pub libs: Vec<TexLib>,
}

impl TexLibs {
    /// A library's `_txr.zed` (opened at the world's directory number), each key under
    /// `textures` read; `None` for no such file.
    pub fn add_zed(&mut self, files: &mut Files, lib: &str, path: &str) -> Option<()> {
        let z = Zar::open(&files.open(path)?, gamez::WORLD_VERSION, 1)?;
        let mut textures = vec![];
        if let Some(list) = z.root.find(b"textures") {
            for k in &list.children {
                if k.size == -1 {
                    continue;
                }
                if let Some(t) = tex::read_texture(&z, k) {
                    textures.push((k.name.clone().unwrap_or_default(), t));
                }
            }
        }
        self.libs.push(TexLib {
            name: lib.to_string(),
            textures,
        });
        Some(())
    }

    /// The start-up's font library (`common/assetlib/font`: run/common/font_txr.zed).
    pub fn font_library(files: &mut Files) -> TexLibs {
        let mut t = TexLibs::default();
        t.add_zed(files, "common/assetlib/font", "run/common/font_txr.zed");
        t
    }

    /// `GetTexHandle(name)`.
    pub fn find(&self, name: &[u8]) -> Option<(&[u8], &Texture)> {
        self.libs.iter().find_map(|l| {
            l.textures
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(n, t)| (n.as_slice(), t))
        })
    }

    /// A font's texture lookup.
    pub fn font_tex(&self, name: &[u8]) -> Option<FontTex> {
        self.find(name).map(|(n, t)| FontTex::from_texture(n, t))
    }
}
