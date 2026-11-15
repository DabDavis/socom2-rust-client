//! The EE the disc's loader runs in: MAIN out of `SCUS_972.75`, its crt0 run to `main`, and
//! stand-ins for what leaves the EE (the kernel's syscalls, SIF RPC to the IOP, the IOP's file
//! server behind `sceOpen`/`sceRead`). Everything else -- MAIN's libc, its loader, DNAS.BIN --
//! is the disc's code, interpreted (`cpu.rs`).
//!
//! Adapted from eqoa-rust-client-vanilla's `dnas::Machine` (same author, MIT): there the DNAS
//! library is a relocatable module with named imports; here it is an MWo3 overlay linked against
//! MAIN, so MAIN itself is loaded and run, and the stand-ins sit at MAIN's addresses (valid for
//! the one `SCUS_972.75` whose digest `lib.rs` checks first).

use crate::cpu::{A0, Cpu, Mem, RA, SP, Stop, Trap, V0, V1};
use std::collections::{BTreeMap, HashMap};

/// `$ra` for a call from here: reaching it ends the call.
pub const RETURN: u32 = 0x0000_0100;
/// Where SetupThread puts the main thread's stack (its argument -1: the top of RAM).
pub const STACK_TOP: u32 = 0x01FF_FF00;
/// What SetupHeap answers as the heap's end: room below the stack for the loader's 1.5 MB frame.
const HEAP_END: u32 = 0x01C0_0000;
/// The stretch of RAM run decoded: MAIN, both overlay slots and their `.bss`.
const CODE: (u32, u32) = (0x0010_0000, 0x0070_0000);
/// A guard against code that never returns (a whole load is ~1.02 x 10^9 instructions).
pub const BUDGET: u64 = 20_000_000_000;

#[derive(Debug)]
pub enum Error {
    Trap(Trap),
    /// Code reached something with no stand-in (a syscall, an RPC server, a file).
    Unsupported(String),
    Budget,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Error::Trap(t) => write!(f, "{t}"),
            Error::Unsupported(s) => write!(f, "the loader reached {s}, which has no stand-in"),
            Error::Budget => write!(f, "the loader ran past {BUDGET} instructions"),
        }
    }
}

impl From<Trap> for Error {
    fn from(t: Trap) -> Self {
        Error::Trap(t)
    }
}

/// A function the interpreter does not run (a stand-in for what leaves the EE), or a place to stop.
#[derive(Clone, Copy)]
pub enum Hook {
    Stand(Stand),
    /// Where a `run_to` stops.
    Stop,
}

/// MAIN's functions that talk to the IOP, answered here (their addresses are in `lib.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    /// `sceSifBindRpc(client, sid, mode)`: bound at once (the client's `server` set).
    SifBindRpc,
    /// `sceSifCallRpc(client, fno, mode, send, ssize, recv, rsize, end, end_arg)`.
    SifCallRpc,
    /// `sceSifCheckStatRpc(client)`: never busy (every call completes inside `SifCallRpc`).
    SifCheckStatRpc,
    /// `sceOpen(name, flags)`, `sceClose(fd)`, `sceLseek(fd, off, whence)`, `sceRead(fd, buf, n)`:
    /// the IOP's file server, over the files given to the machine.
    Open,
    Close,
    Lseek,
    Read,
    /// A function that returns 0 and does nothing (the kernel-patch search in `_InitSys`).
    Nothing,
    /// The loader's `(image, len)` step after an overlay is inflated in place: the image is
    /// taken here as it stands, and the step (zero its `.bss`, run its static constructors:
    /// engine code) is not run.
    Loaded,
}

/// The console the S-commands describe. For the disc's package nothing verifies these (its
/// content was not personalized for a console): any fixed values serve.
const CONSOLE_ID: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
const ILINK_ID: [u8; 8] = [0x21, 0x02, 0x00, 0x1A, 0x78, 0x56, 0x34, 0x12];
const MECHACON: [u8; 4] = [3, 6, 0, 0];
const CLOCK: [u8; 8] = [0, 0x00, 0x00, 0x12, 0, 0x11, 0x10, 0x03];
/// libcdvd's S-command server (cdvdfsv).
const SID_CDVD_SCMD: u32 = 0x8000_0593;
/// libcdvd's init server.
const SID_CDVD_INIT: u32 = 0x8000_0592;

struct File {
    data: Vec<u8>,
    pos: u64,
}

pub struct Machine {
    pub cpu: Cpu,
    pub mem: Mem,
    hooks: Vec<Hook>,
    /// The files the IOP's file server holds, by their disc path (upper case, `/`-separated).
    files: Vec<(String, Vec<u8>)>,
    open: HashMap<i32, File>,
    next_fd: i32,
    /// RPC clients bound, and the server each is bound to.
    clients: HashMap<u32, u32>,
    semas: HashMap<u32, i32>,
    next_sema: u32,
    next_thread: u32,
    /// What was called that is not the disc's code: syscalls, stand-ins, RPCs (for the report).
    pub calls: BTreeMap<String, u64>,
    pub trace: bool,
    /// The images `Stand::Loaded` took, in order: (address, bytes).
    pub loaded: Vec<(u32, Vec<u8>)>,
    /// When set, `pc` sampled about every thousand instructions (where the time goes).
    pub profile: Option<BTreeMap<u32, u64>>,
}

impl Machine {
    /// An EE with MAIN loaded (its PT_LOAD segments, `.bss` zeroed) and nothing run.
    pub fn new(elf: &[u8], files: Vec<(String, Vec<u8>)>) -> Option<Self> {
        let mut mem = Mem::default();
        if elf.get(..4)? != b"\x7FELF" {
            return None;
        }
        let u16at = |o: usize| elf.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let u32at = |o: usize| elf.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        let (phoff, phnum) = (u32at(0x1C)? as usize, u16at(0x2C)? as usize);
        for i in 0..phnum {
            let p = phoff + 32 * i;
            let (ty, off, va, filesz, memsz) = (u32at(p)?, u32at(p + 4)?, u32at(p + 8)?, u32at(p + 16)?, u32at(p + 20)?);
            if ty != 1 {
                continue;
            }
            mem.slice_mut(va, memsz as usize)?.fill(0);
            mem.slice_mut(va, filesz as usize)?
                .copy_from_slice(elf.get(off as usize..(off + filesz) as usize)?);
        }
        mem.watch_code(CODE.0, CODE.1 - CODE.0);
        Some(Machine {
            cpu: Cpu::default(),
            mem,
            hooks: Vec::new(),
            files,
            open: HashMap::new(),
            next_fd: 3,
            clients: HashMap::new(),
            semas: HashMap::new(),
            next_sema: 1,
            next_thread: 1,
            calls: BTreeMap::new(),
            trace: false,
            loaded: Vec::new(),
            profile: None,
        })
    }

    /// Runs the function at `at` through `hook` instead from now on, until its entry is written
    /// (then the interpreter has it again: it is no longer the code the stand-in is for).
    pub fn hook(&mut self, at: u32, name: &'static str, hook: Hook) {
        self.mem.natives.push((at, 4, name));
        self.hooks.push(hook);
    }

    /// Runs from `pc` with the current registers until `pc` reaches `stop`.
    pub fn run_to(&mut self, stop: u32) -> Result<(), Error> {
        // a stop inside the decoded stretch is an entry the decoded loop returns at
        let marker = (CODE.0..CODE.1).contains(&stop).then(|| {
            self.hook(stop, "(stop)", Hook::Stop);
            self.mem.natives.len() - 1
        });
        let r = self.run_until(stop);
        if let Some(k) = marker {
            // retire the marker: its entry decoded again as the plain instruction
            self.mem.natives[k].0 = u32::MAX;
            let w = self.mem.r32(stop).unwrap_or(0);
            let _ = self.mem.w32(stop, w);
        }
        r
    }

    fn run_until(&mut self, stop: u32) -> Result<(), Error> {
        let end = self.cpu.insns + BUDGET;
        loop {
            if self.cpu.pc == stop {
                return Ok(());
            }
            let until = if self.profile.is_some() {
                end.min(self.cpu.insns + 997)
            } else {
                end
            };
            let r = self.cpu.run(&mut self.mem, until);
            if let Some(p) = &mut self.profile {
                *p.entry(self.cpu.pc).or_default() += 1;
            }
            match r {
                Ok(Stop::Native(k)) => {
                    if matches!(self.hooks[k], Hook::Stop) {
                        if self.cpu.pc == stop {
                            return Ok(());
                        }
                        // an earlier run's marker, retired but still decoded
                        self.step()?;
                        continue;
                    }
                    self.dispatch(k)?;
                }
                Ok(Stop::Left) => {
                    if self.cpu.pc == stop {
                        return Ok(());
                    }
                    if self.cpu.insns >= end {
                        return Err(Error::Budget);
                    }
                    if self.cpu.insns >= until {
                        continue;
                    }
                    self.step()?;
                }
                Err(Trap::Syscall { .. }) => self.syscall()?,
                Err(t) => return Err(t.into()),
            }
        }
    }

    /// Steps one instruction outside the decoded stretch (a syscall there handled too).
    fn step(&mut self) -> Result<(), Error> {
        match self.cpu.step(&mut self.mem) {
            Ok(()) => Ok(()),
            Err(Trap::Syscall { .. }) => self.syscall(),
            Err(t) => Err(t.into()),
        }
    }

    /// Calls a guest function with up to eight word arguments (EABI: `a0-a3` then `t0-t3`) on a
    /// fresh stack and returns `v0`.
    pub fn call(&mut self, at: u32, args: &[u32]) -> Result<u64, Error> {
        for (k, &a) in args.iter().enumerate() {
            self.cpu.gpr[A0 + k] = a as i32 as i64 as u64;
        }
        self.cpu.gpr[SP] = STACK_TOP as u64;
        self.cpu.gpr[RA] = RETURN as u64;
        self.cpu.jump(at);
        self.run_to(RETURN)?;
        Ok(self.cpu.gpr[V0])
    }

    fn count(&mut self, what: String) {
        *self.calls.entry(what).or_default() += 1;
    }

    fn arg(&self, k: usize) -> u32 {
        self.cpu.gpr[A0 + k] as u32
    }

    fn ret(&mut self, v: i64) {
        self.cpu.gpr[V0] = v as u64;
    }

    fn dispatch(&mut self, k: usize) -> Result<(), Error> {
        let name = self.mem.natives[k].2;
        match self.hooks[k] {
            Hook::Stop => self.step(),
            Hook::Stand(s) => {
                self.count(name.to_string());
                if self.trace {
                    eprintln!(
                        "{:>12} {name}({:#x}, {:#x}, {:#x}, {:#x})",
                        self.cpu.insns,
                        self.arg(0),
                        self.arg(1),
                        self.arg(2),
                        self.arg(3)
                    );
                }
                self.stand(s)?;
                let ra = self.cpu.gpr[RA] as u32;
                self.cpu.jump(ra);
                Ok(())
            }
        }
    }

    fn bad(&self, va: u32) -> Error {
        Error::Trap(Trap::Fault { pc: self.cpu.pc, va })
    }

    fn stand(&mut self, s: Stand) -> Result<(), Error> {
        match s {
            Stand::Nothing => self.ret(0),
            Stand::Loaded => {
                let (at, len) = (self.arg(0), self.arg(1));
                let b = self.mem.slice(at, len as usize).ok_or(self.bad(at))?.to_vec();
                self.loaded.push((at, b));
            }
            Stand::SifBindRpc => {
                let (client, sid) = (self.arg(0), self.arg(1));
                self.clients.insert(client, sid);
                // t_SifRpcClientData.server (+0x24): non-null is "bound"
                let e = self.bad(client);
                self.mem.w32(client + 0x24, 0x0000_1234).ok_or(e)?;
                self.ret(0);
            }
            Stand::SifCheckStatRpc => self.ret(0),
            Stand::SifCallRpc => {
                let (client, fno, recv) = (self.arg(0), self.arg(1), self.arg(5));
                let rsize = self.cpu.gpr[A0 + 6] as u32;
                let sid = self.clients.get(&client).copied().unwrap_or(0);
                self.count(format!("rpc {sid:#x}/{fno:#x}"));
                let reply: Vec<u8> = match (sid, fno) {
                    // cdvdfsv's S-commands: the result word, then the payload
                    (SID_CDVD_SCMD, 0x24) => [&1u32.to_le_bytes()[..], &CONSOLE_ID].concat(),
                    (SID_CDVD_SCMD, 0x22) => [&1u32.to_le_bytes()[..], &ILINK_ID].concat(),
                    (SID_CDVD_SCMD, 0x26) => [&1u32.to_le_bytes()[..], &MECHACON].concat(),
                    // sceCdReadClock: status, then BCD second, minute, hour, pad, day, month, year.
                    // A fixed moment (the r0001 build's day); nothing decrypted depends on it.
                    (SID_CDVD_SCMD, 0x01) => [&1u32.to_le_bytes()[..], &CLOCK].concat(),
                    // cdvdfsv's init (sceCdInit's mode): no reply is read
                    (SID_CDVD_INIT, 0) => Vec::new(),
                    _ => {
                        let regs: Vec<String> = (0..8).map(|k| format!("{:#x}", self.cpu.gpr[A0 + k] as u32)).collect();
                        return Err(Error::Unsupported(format!(
                            "RPC server {sid:#x} function {fno:#x} (sceSifCallRpc({}))",
                            regs.join(", ")
                        )));
                    }
                };
                if recv != 0 && rsize != 0 {
                    let mut b = reply;
                    b.resize(rsize as usize, 0);
                    let e = self.bad(recv);
                    self.mem.slice_mut(recv, b.len()).ok_or(e)?.copy_from_slice(&b);
                }
                self.ret(0);
            }
            Stand::Open => {
                let name = cstr(&self.mem, self.arg(0)).ok_or(self.bad(self.arg(0)))?;
                let path = disc_path(&String::from_utf8_lossy(&name));
                match self.files.iter().find(|(p, _)| *p == path) {
                    Some((_, data)) => {
                        let fd = self.next_fd;
                        self.next_fd += 1;
                        self.open.insert(
                            fd,
                            File {
                                data: data.clone(),
                                pos: 0,
                            },
                        );
                        self.ret(fd as i64);
                    }
                    None => return Err(Error::Unsupported(format!("sceOpen of {:?}", String::from_utf8_lossy(&name)))),
                }
            }
            Stand::Close => {
                let fd = self.arg(0) as i32;
                let r = if self.open.remove(&fd).is_some() { 0 } else { -1 };
                self.ret(r);
            }
            Stand::Lseek => {
                let (fd, off, whence) = (self.arg(0) as i32, self.arg(1) as i32 as i64, self.arg(2));
                let r = match self.open.get_mut(&fd) {
                    Some(f) => {
                        let base = match whence {
                            0 => 0,
                            1 => f.pos as i64,
                            _ => f.data.len() as i64,
                        };
                        let p = (base + off).clamp(0, f.data.len() as i64);
                        f.pos = p as u64;
                        p
                    }
                    None => -1,
                };
                self.ret(r);
            }
            Stand::Read => {
                let (fd, buf, n) = (self.arg(0) as i32, self.arg(1), self.arg(2) as usize);
                let Some(f) = self.open.get_mut(&fd) else {
                    self.ret(-1);
                    return Ok(());
                };
                let at = f.pos as usize;
                let take = n.min(f.data.len() - at);
                let bytes = f.data[at..at + take].to_vec();
                f.pos += take as u64;
                self.mem
                    .slice_mut(buf, take)
                    .ok_or(Error::Trap(Trap::Fault { pc: 0, va: buf }))?
                    .copy_from_slice(&bytes);
                self.ret(take as i64);
            }
        }
        Ok(())
    }

    /// The EE kernel's syscalls the loader makes (`v1` the number; negative is the interrupt-
    /// context form of the same call). `pc` is already past the `syscall`.
    fn syscall(&mut self) -> Result<(), Error> {
        let n = self.cpu.gpr[V1] as i32;
        let num = n.unsigned_abs();
        self.count(format!("syscall {num:#x}"));
        let r: i64 = match num {
            // SetupThread(gp, stack, size, args, root): the stack's top
            0x3C => {
                let (stack, size) = (self.arg(1), self.arg(2));
                if stack == u32::MAX {
                    STACK_TOP as i64
                } else {
                    (stack.wrapping_add(size) & !15) as i64
                }
            }
            // SetupHeap(start, size): the heap's end
            0x3D => {
                let (start, size) = (self.arg(0), self.arg(1));
                if size == u32::MAX {
                    HEAP_END as i64
                } else {
                    start.wrapping_add(size) as i64
                }
            }
            // EndOfHeap: where SetupHeap put it
            0x3E => HEAP_END as i64,
            // FlushCache; _InitSys's kernel patches (Copy into kernel memory, GetEntryAddress, SetSyscall) for a
            // kernel that is not here; _print
            0x64 | 0x5A | 0x5B | 0x74 | 0x75 => 0,
            // GetThreadId
            0x2F => 1,
            // CreateThread: an id; the thread is never run (nothing the loader decrypts waits on one)
            0x20 => {
                self.next_thread += 1;
                self.next_thread as i64
            }
            // Delete/Start/Terminate/Suspend/ResumeThread, ChangeThreadPriority,
            // RotateThreadReadyQueue, ReferThreadStatus, WakeupThread, (En|Dis)ableDispatchThread
            0x21 | 0x22 | 0x25 | 0x26 | 0x27 | 0x28 | 0x29 | 0x2B | 0x30 | 0x31 | 0x33 | 0x34 | 0x37 | 0x38 | 0x39 => 0,
            // CreateSema(&sema): its initial count at +4
            0x40 => {
                let p = self.arg(0);
                let init = self.mem.r32(p + 4).ok_or(self.bad(p))? as i32;
                let id = self.next_sema;
                self.next_sema += 1;
                self.semas.insert(id, init);
                id as i64
            }
            0x41 => {
                self.semas.remove(&self.arg(0));
                self.arg(0) as i64
            }
            // SignalSema / iSignalSema
            0x42 | 0x43 => {
                *self.semas.entry(self.arg(0)).or_default() += 1;
                self.arg(0) as i64
            }
            // WaitSema: nothing else runs here, so a zero count would never be signalled
            0x44 => {
                let id = self.arg(0);
                let c = self.semas.entry(id).or_default();
                if *c <= 0 {
                    return Err(Error::Unsupported(format!(
                        "WaitSema on semaphore {id} with nothing left to signal it (at {:#x}, ra {:#x})",
                        self.cpu.pc, self.cpu.gpr[RA] as u32
                    )));
                }
                *c -= 1;
                id as i64
            }
            // PollSema / iPollSema
            0x45 | 0x46 => {
                let id = self.arg(0);
                let c = self.semas.entry(id).or_default();
                if *c > 0 {
                    *c -= 1;
                    id as i64
                } else {
                    -1
                }
            }
            // Set/GetOsdConfigParam(&param): the console's settings, left as they are (zeros)
            0x4A | 0x4B => 0,
            // interrupt and DMA handlers: registered, never raised
            0x10..=0x17 => 1,
            // SifDmaStat: done
            0x76 => -1,
            // SifSetDma: a transfer id
            0x77 => 1,
            // SifSetDChain
            0x78 => 0,
            // SifSetReg
            0x79 => 0,
            // SifGetReg: the IOP is up (SIF_STAT bits SIFINIT | CMDINIT | BOOTEND...)
            0x7A => match self.arg(0) & 0xFF {
                1 | 2 => 0x1000,
                3 | 4 => 0x000F_0000,
                _ => 0,
            },
            _ => return Err(Error::Unsupported(format!("syscall {n:#x} at {:#x}", self.cpu.pc.wrapping_sub(4)))),
        };
        self.ret(r);
        Ok(())
    }
}

/// `cdrom0:\OVERLAY\REL\DNAS.BIN;1` -> `OVERLAY/REL/DNAS.BIN`.
fn disc_path(name: &str) -> String {
    let p = name.split_once(':').map_or(name, |(_, p)| p);
    let p = p.split(';').next().unwrap_or(p);
    p.replace('\\', "/")
        .trim_start_matches(['/', '.'])
        .trim_start_matches('/')
        .to_ascii_uppercase()
}

/// The NUL-terminated string at `va` (without the NUL).
pub fn cstr(mem: &Mem, va: u32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut p = va;
    loop {
        let c = mem.r8(p)?;
        if c == 0 {
            return Some(out);
        }
        out.push(c);
        p = p.wrapping_add(1);
        if out.len() > 4096 {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn disc_paths() {
        assert_eq!(super::disc_path("cdrom0:\\OVERLAY\\REL\\DNAS.BIN;1"), "OVERLAY/REL/DNAS.BIN");
        assert_eq!(super::disc_path("host0:./OVERLAY/REL/DNAS.BIN"), "OVERLAY/REL/DNAS.BIN");
    }
}
