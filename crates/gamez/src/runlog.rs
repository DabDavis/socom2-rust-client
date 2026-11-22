//! A port record's `run.log`, plain or compressed. Records are kept zstd-compressed on a full
//! disk (`run.log.zst`, `zstd -10`: 20-50x smaller); every reader opens them through here, which
//! takes `run.log` when it exists, else streams `run.log.zst` through the system's `zstd -dc`.
//! The bytes are the same either way.

use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

fn zst(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".zst");
    PathBuf::from(p)
}

/// Whether the log exists, plain or compressed.
pub fn exists(path: impl AsRef<Path>) -> bool {
    let p = path.as_ref();
    p.exists() || zst(p).exists()
}

/// The decompressor's output; waits on the child when dropped.
struct Zstd {
    child: Child,
}

impl Read for Zstd {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.child.stdout.as_mut().expect("piped").read(buf)
    }
}

impl Drop for Zstd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The log as a buffered stream.
pub fn open(path: impl AsRef<Path>) -> io::Result<Box<dyn BufRead>> {
    let p = path.as_ref();
    match std::fs::File::open(p) {
        Ok(f) => Ok(Box::new(BufReader::with_capacity(1 << 20, f))),
        Err(e) if e.kind() == io::ErrorKind::NotFound && zst(p).exists() => {
            let child = Command::new("zstd")
                .args(["-dcq", "--"])
                .arg(zst(p))
                .stdout(Stdio::piped())
                .spawn()?;
            Ok(Box::new(BufReader::with_capacity(1 << 20, Zstd { child })))
        }
        Err(e) => Err(e),
    }
}

/// The whole log.
pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let p = path.as_ref();
    match std::fs::read(p) {
        Err(e) if e.kind() == io::ErrorKind::NotFound && zst(p).exists() => {
            let out = Command::new("zstd").args(["-dcq", "--"]).arg(zst(p)).output()?;
            if !out.status.success() {
                return Err(io::Error::other(format!("zstd -d {}: {}", zst(p).display(), String::from_utf8_lossy(&out.stderr))));
            }
            Ok(out.stdout)
        }
        r => r,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn plain_and_compressed_agree() {
        let d = std::env::temp_dir().join(format!("runlog-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("run.log");
        let text: Vec<u8> = (0..200_000u32).flat_map(|i| format!("[sim] F {i}\n").into_bytes()).collect();
        std::fs::write(&p, &text).unwrap();
        assert_eq!(super::read(&p).unwrap(), text);
        let st = std::process::Command::new("zstd").args(["-q", "--rm"]).arg(&p).status().unwrap();
        assert!(st.success());
        assert!(!p.exists() && super::exists(&p));
        assert_eq!(super::read(&p).unwrap(), text);
        let mut s = Vec::new();
        std::io::Read::read_to_end(&mut super::open(&p).unwrap(), &mut s).unwrap();
        assert_eq!(s, text);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
