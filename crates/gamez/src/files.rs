//! The files the game opens by name (`CFileIO::Open`): the disc's, or -- while a
//! package is mounted -- the package's and only those.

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

    /// `CFileIO::Open(name)` then a read of the whole file.
    pub fn open(&mut self, name: &str) -> Option<Vec<u8>> {
        match &self.mounted {
            Some((p, bytes)) => {
                let e = p.find(name.as_bytes())?;
                let (o, n) = (usize::try_from(e.offset).ok()?, usize::try_from(e.size).ok()?);
                bytes.get(o..o.checked_add(n)?).map(<[u8]>::to_vec)
            }
            None => self.disc_file(name),
        }
    }
}
