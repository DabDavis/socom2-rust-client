//! The files the game opens by name (`CFileIO::Open`): while a package is mounted
//! the package's, and the disc's where it has none (util_sonyio.cpp: an entry not
//! found leaves the descriptor -1, and the CD boot then looks on the disc).

use crate::package::Package;

pub struct Files {
    pub disc: iso::Iso,
    mounted: Option<(Package, Vec<u8>)>,
}

impl Files {
    pub fn new(disc: iso::Iso) -> Files {
        Files { disc, mounted: None }
    }

    /// A disc path as the game spells it ("run/readerc.zar", "cdrom0:\\RUN\\X.ZAR;1").
    fn disc_path(name: &str) -> String {
        let n = name.strip_prefix("cdrom0:").unwrap_or(name);
        let n = n.split(';').next().unwrap_or(n);
        n.trim_start_matches(['\\', '/']).replace('\\', "/")
    }

    /// A file off the disc, the package ignored.
    pub fn disc_file(&mut self, name: &str) -> Option<Vec<u8>> {
        self.disc.read(&Self::disc_path(name)).ok()
    }

    /// `CPackage::Open` as UpdateMissionArchive calls it: the .zdb's directory
    /// (`None` unmounts, as does a package that does not open).
    pub fn mount(&mut self, zdb: Option<&str>) -> Option<&Package> {
        self.mounted = None;
        let bytes = self.disc_file(zdb?)?;
        let p = Package::parse(&bytes)?;
        self.mounted = Some((p, bytes));
        self.mounted.as_ref().map(|m| &m.0)
    }

    pub fn package(&self) -> Option<&Package> {
        self.mounted.as_ref().map(|m| &m.0)
    }

    /// `MakeFileName`: the path's components (either separator, empty ones dropped)
    /// joined by `\\`, upper case.
    pub fn game_name(name: &str) -> String {
        name.split(['/', '\\'])
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\\")
            .to_ascii_uppercase()
    }

    /// `CFileIO::Open(name)` then a read of the whole file: the mounted package's
    /// file of that name (`MakeFileName`'s, any case), else -- as the game's CD boot
    /// does when the package has none -- the disc's.
    pub fn open(&mut self, name: &str) -> Option<Vec<u8>> {
        let up = Self::game_name(name);
        if let Some((p, bytes)) = &self.mounted
            && let Some(e) = p.find(up.as_bytes())
        {
            let (o, n) = (usize::try_from(e.offset).ok()?, usize::try_from(e.size).ok()?);
            return bytes.get(o..o.checked_add(n)?).map(<[u8]>::to_vec);
        }
        self.disc_file(name)
    }
}
