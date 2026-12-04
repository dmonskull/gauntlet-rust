//! Reading and writing a running Dolphin's GameCube RAM from outside, the
//! way Dolphin Memory Engine does on Linux: Dolphin keeps the emulated
//! 24 MB MEM1 in a shared-memory file (`dolphin-emu.<pid>`, a memfd on new
//! builds) that it maps into its own address space; this finds that mapping
//! in `/proc/<pid>/maps` and uses `process_vm_readv`/`process_vm_writev`.
//! The RAM holds the GameCube's bytes as they are: big-endian.
//!
//! Needs permission to look into another process (ptrace): run as root, or
//! give the binary the capability once (`sudo setcap cap_sys_ptrace=eip
//! target/release/gdl-warp`), or lower `kernel.yama.ptrace_scope` to 0.

use std::fs;

/// MEM1's size (24 MB used, 32 MB mapped).
const MEM1_MAPPED: u64 = 0x200_0000;
pub const MEM1_LEN: u32 = 0x180_0000;

pub struct Dolphin {
    pub pid: i32,
    base: u64,
}

pub const PERMISSION_HELP: &str = "Linux won't let this program look into Dolphin's memory. Fix it once with:\n  \
     sudo setcap cap_sys_ptrace=eip ./target/release/gdl-warp\n(run that again after each rebuild), or for this boot only:\n  \
     sudo sysctl kernel.yama.ptrace_scope=0";

fn dolphin_pids() -> Vec<i32> {
    let mut v = Vec::new();
    let Ok(dir) = fs::read_dir("/proc") else { return v };
    for e in dir.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) else { continue };
        let comm = fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
        let comm = comm.trim();
        if comm.starts_with("dolphin-emu") || comm == "Dolphin" || comm.starts_with("dolphin") {
            v.push(pid);
        }
    }
    v
}

/// MEM1's address in Dolphin's own memory: the first mapping of its
/// shared-memory file at offset 0 that is 32 MB long.
fn mem1_base(pid: i32) -> Option<u64> {
    let maps = fs::read_to_string(format!("/proc/{pid}/maps")).ok()?;
    for line in maps.lines() {
        let mut f = line.split_whitespace();
        let (Some(range), Some(_perms), Some(offset), Some(_dev), Some(_inode)) = (f.next(), f.next(), f.next(), f.next(), f.next()) else {
            continue;
        };
        let path: String = f.collect::<Vec<_>>().join(" ");
        if !path.contains("dolphin-emu") || u64::from_str_radix(offset, 16).ok()? != 0 {
            continue;
        }
        let (a, b) = range.split_once('-')?;
        let (a, b) = (u64::from_str_radix(a, 16).ok()?, u64::from_str_radix(b, 16).ok()?);
        if b - a == MEM1_MAPPED {
            return Some(a);
        }
    }
    None
}

impl Dolphin {
    /// The running Dolphin that has a game's RAM mapped.
    pub fn attach() -> Result<Self, String> {
        let pids = dolphin_pids();
        if pids.is_empty() {
            return Err("Dolphin isn't running (start the game in Dolphin first)".into());
        }
        let mut saw_maps = false;
        for pid in pids {
            if fs::read_to_string(format!("/proc/{pid}/maps")).is_ok() {
                saw_maps = true;
            }
            if let Some(base) = mem1_base(pid) {
                let d = Dolphin { pid, base };
                // A mapping that can't be read is a permission problem.
                d.read(0x8000_0000, 4)?;
                return Ok(d);
            }
        }
        if saw_maps {
            Err("Dolphin is running but no game is booted (start Gauntlet Dark Legacy in it)".into())
        } else {
            Err(PERMISSION_HELP.into())
        }
    }

    fn offset(&self, addr: u32, len: usize) -> Result<u64, String> {
        let off = addr.wrapping_sub(0x8000_0000);
        if off as u64 + len as u64 > MEM1_LEN as u64 {
            return Err(format!("address {addr:#010x} is outside MEM1"));
        }
        Ok(self.base + off as u64)
    }

    pub fn read(&self, addr: u32, len: usize) -> Result<Vec<u8>, String> {
        let mut buf = vec![0u8; len];
        let at = self.offset(addr, len)?;
        let local = libc::iovec { iov_base: buf.as_mut_ptr().cast(), iov_len: len };
        let remote = libc::iovec { iov_base: at as *mut libc::c_void, iov_len: len };
        // SAFETY: the local buffer is ours and `len` long; the remote range
        // is only read by the kernel.
        let n = unsafe { libc::process_vm_readv(self.pid, &local, 1, &remote, 1, 0) };
        if n != len as isize {
            return Err(errno_text("reading"));
        }
        Ok(buf)
    }

    pub fn write(&self, addr: u32, bytes: &[u8]) -> Result<(), String> {
        let at = self.offset(addr, bytes.len())?;
        let local = libc::iovec { iov_base: bytes.as_ptr() as *mut libc::c_void, iov_len: bytes.len() };
        let remote = libc::iovec { iov_base: at as *mut libc::c_void, iov_len: bytes.len() };
        // SAFETY: as above; the kernel copies `bytes` into Dolphin's mapping.
        let n = unsafe { libc::process_vm_writev(self.pid, &local, 1, &remote, 1, 0) };
        if n != bytes.len() as isize {
            return Err(errno_text("writing"));
        }
        Ok(())
    }

    pub fn u32(&self, addr: u32) -> Result<u32, String> {
        let b = self.read(addr, 4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn f32(&self, addr: u32) -> Result<f32, String> {
        self.u32(addr).map(f32::from_bits)
    }

    pub fn put_f32(&self, addr: u32, v: f32) -> Result<(), String> {
        self.write(addr, &v.to_bits().to_be_bytes())
    }

    pub fn cstring(&self, addr: u32, max: usize) -> Result<String, String> {
        let b = self.read(addr, max)?;
        let end = b.iter().position(|&c| c == 0).unwrap_or(max);
        Ok(String::from_utf8_lossy(&b[..end]).into_owned())
    }
}

fn errno_text(what: &str) -> String {
    let e = std::io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::EPERM) || e.raw_os_error() == Some(libc::EACCES) {
        PERMISSION_HELP.into()
    } else {
        format!("{what} Dolphin's memory: {e}")
    }
}
