//! Byte-level reading and writing (the EE is little-endian; every layout here is the MW/ee-gcc struct as the
//! sender wrote it) and the accounting of opaque bytes.

use crate::Error;

pub struct Rd<'a> {
    pub b: &'a [u8],
    pub o: usize,
}

impl<'a> Rd<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Rd { b, o: 0 }
    }
    pub fn left(&self) -> usize {
        self.b.len() - self.o
    }
    pub fn take(&mut self, n: usize, what: &str) -> Result<&'a [u8], Error> {
        if self.left() < n {
            return Err(Error(format!("{what}: {n} bytes wanted, {} left", self.left())));
        }
        let s = &self.b[self.o..self.o + n];
        self.o += n;
        Ok(s)
    }
    pub fn rest(&mut self) -> &'a [u8] {
        let s = &self.b[self.o..];
        self.o = self.b.len();
        s
    }
    pub fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1, "u8")?[0])
    }
    pub fn u16(&mut self) -> Result<u16, Error> {
        let s = self.take(2, "u16")?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    pub fn u32(&mut self) -> Result<u32, Error> {
        let s = self.take(4, "u32")?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
}

/// A value with a fixed wire layout. `opaque` counts the bytes of it that no named member covers or that the
/// sender never writes (struct padding, uninitialised members): carried as they came, never interpreted.
pub trait Wire: Sized {
    fn get(r: &mut Rd) -> Result<Self, Error>;
    fn put(&self, w: &mut Vec<u8>);
    fn opaque(&self) -> usize {
        0
    }
}

macro_rules! prim {
    ($($t:ty),*) => {$(
        impl Wire for $t {
            fn get(r: &mut Rd) -> Result<Self, Error> {
                let s = r.take(std::mem::size_of::<$t>(), stringify!($t))?;
                Ok(<$t>::from_le_bytes(s.try_into().unwrap()))
            }
            fn put(&self, w: &mut Vec<u8>) {
                w.extend_from_slice(&self.to_le_bytes());
            }
        }
    )*};
}
prim!(u8, i8, u16, i16, u32, i32);

impl Wire for f32 {
    fn get(r: &mut Rd) -> Result<Self, Error> {
        Ok(f32::from_bits(u32::get(r)?))
    }
    fn put(&self, w: &mut Vec<u8>) {
        self.to_bits().put(w)
    }
}

impl<T: Wire + Copy + Default, const N: usize> Wire for [T; N] {
    fn get(r: &mut Rd) -> Result<Self, Error> {
        let mut a = [T::default(); N];
        for x in a.iter_mut() {
            *x = T::get(r)?;
        }
        Ok(a)
    }
    fn put(&self, w: &mut Vec<u8>) {
        for x in self {
            x.put(w)
        }
    }
    fn opaque(&self) -> usize {
        self.iter().map(|x| x.opaque()).sum()
    }
}

/// Bytes the sender's struct holds but never writes, or padding no member covers: carried, never read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pad<const N: usize>(pub [u8; N]);

impl<const N: usize> Wire for Pad<N> {
    fn get(r: &mut Rd) -> Result<Self, Error> {
        Ok(Pad(r.take(N, "padding")?.try_into().unwrap()))
    }
    fn put(&self, w: &mut Vec<u8>) {
        w.extend_from_slice(&self.0)
    }
    fn opaque(&self) -> usize {
        N
    }
}

/// A fixed char buffer sent whole (`char name[N]`): the text up to its NUL, and whatever the buffer held after it
/// (a `strcpy` into an unzeroed buffer leaves the old bytes there; the receivers read only up to the NUL).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Str<const N: usize>(pub [u8; N]);

impl<const N: usize> Str<N> {
    pub fn text(&self) -> String {
        let n = self.0.iter().position(|&c| c == 0).unwrap_or(N);
        String::from_utf8_lossy(&self.0[..n]).into_owned()
    }
}

impl<const N: usize> Wire for Str<N> {
    fn get(r: &mut Rd) -> Result<Self, Error> {
        Ok(Str(r.take(N, "string")?.try_into().unwrap()))
    }
    fn put(&self, w: &mut Vec<u8>) {
        w.extend_from_slice(&self.0)
    }
}

/// A struct with a fixed layout: its members in order, each a `Wire`.
macro_rules! wire_struct {
    ($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $f:ident : $t:ty),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Debug, PartialEq)]
        pub struct $name { $($(#[$fm])* pub $f: $t),* }
        impl $crate::wire::Wire for $name {
            fn get(r: &mut $crate::wire::Rd) -> Result<Self, $crate::Error> {
                Ok(Self { $($f: <$t as $crate::wire::Wire>::get(r)?),* })
            }
            fn put(&self, w: &mut Vec<u8>) {
                $($crate::wire::Wire::put(&self.$f, w);)*
            }
            fn opaque(&self) -> usize {
                0 $(+ $crate::wire::Wire::opaque(&self.$f))*
            }
        }
    };
}
pub(crate) use wire_struct;

pub fn get_exact<T: Wire>(b: &[u8], what: &str) -> Result<T, Error> {
    let mut r = Rd::new(b);
    let v = T::get(&mut r)?;
    if r.left() != 0 {
        return Err(Error(format!("{what}: {} bytes left over", r.left())));
    }
    Ok(v)
}
