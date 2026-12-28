// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-namei engine — a faithful port of util-linux 2.41.3
//! `sys-utils/namei.c`.
//!
//! Walks a pathname component by component (lstat), follows symlinks
//! (up to MAXSYMLINKS=256), and renders an ls(1)-like listing with
//! optional mode bits, owner names, mount-point markers, vertical
//! alignment and SELinux contexts.
//!
//! `unsafe` is used for `getpwuid`/`getgrgid`/`lgetfilecon` FFI — the
//! same libc/libselinux calls the C reference makes; there is no
//! safe-std equivalent for NSS user/group lookup or SELinux contexts.

use std::collections::BTreeMap;
use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// Effective symlink-follow limit. namei.c has `#ifndef MAXSYMLINKS
/// #define MAXSYMLINKS 256`, but it includes <sys/param.h> first, which
/// on glibc defines MAXSYMLINKS=SYMLOOP_MAX=20 — matching the oracle.
pub const MAXSYMLINKS: usize = 20;
pub const EXIT_SUCCESS: i32 = 0;
pub const EXIT_FAILURE: i32 = 1;

/// Namei display flags (NAMEI_* bits from namei.c).
#[derive(Clone, Copy, Default)]
pub struct Flags {
    pub nolinks: bool,     // NAMEI_NOLINKS
    pub modes: bool,       // NAMEI_MODES
    pub mountpoints: bool, // NAMEI_MNTS
    pub owners: bool,      // NAMEI_OWNERS
    pub vertical: bool,    // NAMEI_VERTICAL
    pub context: bool,     // NAMEI_CONTEXT
}

/// `struct stat` subset used by namei.
#[derive(Clone, Copy, Default)]
pub struct StatInfo {
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub dev: u64,
    pub ino: u64,
}

impl StatInfo {
    fn from_md(md: &fs::Metadata) -> Self {
        Self {
            mode: md.mode(),
            uid: md.uid(),
            gid: md.gid(),
            dev: md.dev(),
            ino: md.ino(),
        }
    }
}

fn is_dir(m: u32) -> bool {
    m & 0o170000 == 0o040000
}
fn is_symlink(m: u32) -> bool {
    m & 0o170000 == 0o120000
}

/// lstat a path given as raw bytes.
pub fn lstat_path(path: &[u8]) -> std::io::Result<StatInfo> {
    let md = fs::symlink_metadata(Path::new(std::ffi::OsStr::from_bytes(path)))?;
    Ok(StatInfo::from_md(&md))
}

/// stat(2) a path given as raw bytes.
pub fn stat_path(path: &[u8]) -> std::io::Result<StatInfo> {
    let md = fs::metadata(Path::new(std::ffi::OsStr::from_bytes(path)))?;
    Ok(StatInfo::from_md(&md))
}

/// readlink(2) a path given as raw bytes.
pub fn readlink_path(path: &[u8]) -> std::io::Result<Vec<u8>> {
    fs::read_link(Path::new(std::ffi::OsStr::from_bytes(path)))
        .map(|p| p.as_os_str().as_bytes().to_vec())
}

/// Bare strerror text for an errno value.
pub fn errno_str(errno: i32) -> String {
    let e = std::io::Error::from_raw_os_error(errno);
    let msg = e.to_string();
    match msg.rfind(" (os error") {
        Some(p) => msg[..p].to_string(),
        None => msg,
    }
}

/// ls(1)-like mode string — literal port of lib/strutils.c `xstrmode`.
pub fn xstrmode(mode: u32) -> String {
    const S_IRUSR: u32 = 0o400;
    const S_IWUSR: u32 = 0o200;
    const S_IXUSR: u32 = 0o100;
    const S_IRGRP: u32 = 0o040;
    const S_IWGRP: u32 = 0o020;
    const S_IXGRP: u32 = 0o010;
    const S_IROTH: u32 = 0o004;
    const S_IWOTH: u32 = 0o002;
    const S_IXOTH: u32 = 0o001;
    const S_ISUID: u32 = 0o4000;
    const S_ISGID: u32 = 0o2000;
    const S_ISVTX: u32 = 0o1000;
    let m = mode & 0o7777;
    let mut s = String::with_capacity(11);
    // Type char: literal port — unknown types leave index 0 for perms.
    let ty = match mode & 0o170000 {
        0o040000 => 'd',
        0o120000 => 'l',
        0o020000 => 'c',
        0o060000 => 'b',
        0o140000 => 's',
        0o010000 => 'p',
        0o100000 => '-',
        _ => '\0',
    };
    if ty != '\0' {
        s.push(ty);
    }
    s.push(if m & S_IRUSR != 0 { 'r' } else { '-' });
    s.push(if m & S_IWUSR != 0 { 'w' } else { '-' });
    s.push(if m & S_ISUID != 0 {
        if m & S_IXUSR != 0 {
            's'
        } else {
            'S'
        }
    } else if m & S_IXUSR != 0 {
        'x'
    } else {
        '-'
    });
    s.push(if m & S_IRGRP != 0 { 'r' } else { '-' });
    s.push(if m & S_IWGRP != 0 { 'w' } else { '-' });
    s.push(if m & S_ISGID != 0 {
        if m & S_IXGRP != 0 {
            's'
        } else {
            'S'
        }
    } else if m & S_IXGRP != 0 {
        'x'
    } else {
        '-'
    });
    s.push(if m & S_IROTH != 0 { 'r' } else { '-' });
    s.push(if m & S_IWOTH != 0 { 'w' } else { '-' });
    s.push(if m & S_ISVTX != 0 {
        if m & S_IXOTH != 0 {
            't'
        } else {
            'T'
        }
    } else if m & S_IXOTH != 0 {
        'x'
    } else {
        '-'
    });
    s
}

/// Pair of idcaches (usernames + groupnames) shared across operands,
/// exactly like the C `ucache`/`gcache` globals.
#[derive(Default)]
pub struct Caches {
    /// Username cache.
    pub ucache: IdCache,
    /// Groupname cache.
    pub gcache: IdCache,
}

/// idcache equivalent: id -> display name + max width.
#[derive(Default)]
pub struct IdCache {
    names: BTreeMap<u32, String>,
    pub width: usize,
}

fn cstr_to_string(p: *const libc::c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    unsafe { std::ffi::CStr::from_ptr(p) }
        .to_str()
        .ok()
        .map(str::to_owned)
}

/// Port of add_id(): use the NSS name when non-empty, else the decimal id.
fn add_id(cache: &mut IdCache, name: Option<String>, id: u32) {
    let disp = match name {
        Some(n) if !n.is_empty() => n,
        _ => id.to_string(),
    };
    let w = disp.chars().count();
    cache.width = cache.width.max(w);
    cache.names.entry(id).or_insert(disp);
}

/// add_uid(): getpwuid lookup, cached.
pub fn add_uid(cache: &mut IdCache, id: u32) {
    if cache.names.contains_key(&id) {
        return;
    }
    let name = unsafe {
        let pw = libc::getpwuid(id as libc::uid_t);
        if pw.is_null() {
            None
        } else {
            cstr_to_string((*pw).pw_name)
        }
    };
    add_id(cache, name, id);
}

/// add_gid(): getgrgid lookup, cached.
pub fn add_gid(cache: &mut IdCache, id: u32) {
    if cache.names.contains_key(&id) {
        return;
    }
    let name = unsafe {
        let gr = libc::getgrgid(id as libc::gid_t);
        if gr.is_null() {
            None
        } else {
            cstr_to_string((*gr).gr_name)
        }
    };
    add_id(cache, name, id);
}

/// get_id(): cached display name for an id.
pub fn get_id(cache: &IdCache, id: u32) -> String {
    cache
        .names
        .get(&id)
        .cloned()
        .unwrap_or_else(|| id.to_string())
}

/// lgetfilecon(3) via dlopen'd libselinux — returns the context string
/// and its length (as returned by lgetfilecon), or None on failure.
/// Mirrors `nm->context_len = lgetfilecon(path, &nm->context)`.
pub fn lgetfilecon(path: &[u8]) -> Option<(String, usize)> {
    use std::sync::OnceLock;
    // (lgetfilecon_addr, freecon_addr) resolved via dlopen once.
    static ADDRS: OnceLock<Option<(usize, usize)>> = OnceLock::new();
    let addrs = ADDRS.get_or_init(|| unsafe {
        let lib = CString::new("libselinux.so.1").unwrap();
        let h = libc::dlopen(lib.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if h.is_null() {
            return None;
        }
        let a = libc::dlsym(h, c"lgetfilecon".as_ptr());
        let b = libc::dlsym(h, c"freecon".as_ptr());
        if a.is_null() || b.is_null() {
            return None;
        }
        Some((a as usize, b as usize))
    });
    type FnLget = unsafe extern "C" fn(*const libc::c_char, *mut *mut libc::c_char) -> libc::c_int;
    type FnFree = unsafe extern "C" fn(*mut libc::c_char);
    let (lget, freecon) = (*addrs)?;
    let lget: FnLget = unsafe { std::mem::transmute(lget) };
    let freef: FnFree = unsafe { std::mem::transmute(freecon) };
    let cpath = CString::new(path).ok()?;
    let mut ctx: *mut libc::c_char = std::ptr::null_mut();
    let len = unsafe { lget(cpath.as_ptr(), &mut ctx) };
    if len < 0 || ctx.is_null() {
        return None;
    }
    let s = unsafe { std::ffi::CStr::from_ptr(ctx) }
        .to_str()
        .ok()
        .map(str::to_owned)?;
    unsafe { freef(ctx) };
    Some((s, len as usize))
}

/// One `struct namei` list element.
#[derive(Clone)]
pub struct NameiEntry {
    /// Component name bytes ("/" for the root entry).
    pub name: Vec<u8>,
    /// lstat path used for this component.
    pub lstat_path: Vec<u8>,
    /// lstat result (zeroed when `noent`).
    pub st: StatInfo,
    /// errno from failed lstat.
    pub noent: Option<i32>,
    /// For symlinks: (abslink, relstart) — `abslink[relstart..]` is the
    /// displayed target and the re-parse start offset.
    pub link: Option<(Vec<u8>, usize)>,
    /// mountpoint flag (NAMEI_MNTS).
    pub mountpoint: bool,
    /// Recursion level (symlink-follow depth).
    pub level: i32,
    /// SELinux context + length when -Z was given.
    pub context: Option<(String, usize)>,
}

impl NameiEntry {
    fn is_symlink(&self) -> bool {
        self.noent.is_none() && is_symlink(self.st.mode)
    }
}

/// dotdot_stat(): stat "<path>/.." — fatal error on failure (err()).
fn dotdot_stat(path: &[u8]) -> Result<StatInfo, Fatal> {
    let mut p = path.to_vec();
    p.extend_from_slice(b"/..");
    match stat_path(&p) {
        Ok(s) => Ok(s),
        Err(e) => Err(Fatal::new(
            format!("stat of {} failed", String::from_utf8_lossy(&p)),
            e.raw_os_error().unwrap_or(0),
        )),
    }
}

/// Port of readlink_to_namei(): compute (abslink, relstart).
fn link_target(lstat_path: &[u8], sym: &[u8]) -> (Vec<u8>, usize) {
    let isrel = sym.first() != Some(&b'/');
    if !isrel {
        return (sym.to_vec(), 0);
    }
    // relative link: abslink = dir-of-link + '/' + sym
    match lstat_path.iter().rposition(|&b| b == b'/') {
        Some(p) => {
            let mut abs = Vec::with_capacity(p + 1 + sym.len());
            abs.extend_from_slice(&lstat_path[..p]);
            abs.push(b'/');
            abs.extend_from_slice(sym);
            (abs, p + 1)
        }
        None => (sym.to_vec(), 0),
    }
}

/// Fatal error from the C `err()` paths (stat of .. failed, readlink failed).
#[derive(Debug)]
pub struct Fatal {
    pub msg: String,
    pub errno: i32,
}

impl Fatal {
    fn new(msg: String, errno: i32) -> Self {
        Self { msg, errno }
    }
}

/// Parent context needed for mountpoint detection of the first entry
/// produced by add_namei (the `parent` argument in C).
#[derive(Clone)]
struct ParentCtx {
    level: i32,
    /// (mode, dev, ino) of parent st when the parent exists.
    st: Option<(u32, u64, u64)>,
    is_symlink: bool,
    exists: bool,
}

impl ParentCtx {
    fn from_entry(e: &NameiEntry) -> Self {
        Self {
            level: e.level,
            st: if e.noent.is_none() {
                Some((e.st.mode, e.st.dev, e.st.ino))
            } else {
                None
            },
            is_symlink: e.is_symlink(),
            exists: e.noent.is_none(),
        }
    }
}

/// Port of new_namei() for a single component.
fn new_namei(
    lpath: &[u8],
    name: &[u8],
    level: i32,
    parent: Option<&ParentCtx>,
    flags: &Flags,
    caches: &mut Caches,
) -> Result<NameiEntry, Fatal> {
    let mut e = NameiEntry {
        name: name.to_vec(),
        lstat_path: lpath.to_vec(),
        st: StatInfo::default(),
        noent: None,
        link: None,
        mountpoint: false,
        level,
        context: if flags.context {
            lgetfilecon(lpath)
        } else {
            None
        },
    };
    match lstat_path(lpath) {
        Ok(st) => e.st = st,
        Err(err) => {
            e.noent = Some(err.raw_os_error().unwrap_or(0));
            return Ok(e);
        }
    }
    if is_symlink(e.st.mode) {
        match readlink_path(lpath) {
            Ok(sym) if !sym.is_empty() => {
                e.link = Some(link_target(lpath, &sym));
            }
            Ok(_) => {
                // readlink returned empty — C treats sz<1 as fatal err.
                return Err(Fatal::new(
                    format!("failed to read symlink: {}", String::from_utf8_lossy(lpath)),
                    libc::EINVAL,
                ));
            }
            Err(err) => {
                return Err(Fatal::new(
                    format!("failed to read symlink: {}", String::from_utf8_lossy(lpath)),
                    err.raw_os_error().unwrap_or(0),
                ));
            }
        }
    }
    if flags.owners {
        add_uid(&mut caches.ucache, e.st.uid);
        add_gid(&mut caches.gcache, e.st.gid);
    }
    if flags.mountpoints && is_dir(e.st.mode) {
        // sb = parent->st when parent is a dir; dotdot_stat when
        // !parent or parent is a symlink; NULL otherwise (incl. a
        // parent whose lstat failed — its zeroed st is neither).
        let sb = match parent {
            Some(p) if p.exists && p.st.map(|s| is_dir(s.0)).unwrap_or(false) => p.st,
            None => Some(dotdot_stat(lpath)?).map(|s| (s.mode, s.dev, s.ino)),
            Some(p) if p.is_symlink => Some(dotdot_stat(lpath)?).map(|s| (s.mode, s.dev, s.ino)),
            _ => None,
        };
        if let Some((_, pdev, pino)) = sb {
            if pdev != e.st.dev || pino == e.st.ino {
                e.mountpoint = true;
            }
        }
    }
    Ok(e)
}

/// Port of add_namei(): parse `orgpath` starting at byte offset `start`
/// into a chain of entries. `parent` supplies level/stat context for
/// the first entry (the C `parent` argument).
fn add_namei(
    orgpath: &[u8],
    start: usize,
    parent: Option<&ParentCtx>,
    flags: &Flags,
    caches: &mut Caches,
) -> Result<Vec<NameiEntry>, Fatal> {
    if orgpath.is_empty() && start >= orgpath.len() {
        return Ok(Vec::new());
    }
    let level = parent.map(|p| p.level + 1).unwrap_or(0);
    let mut out: Vec<NameiEntry> = Vec::new();
    let fname0 = start.min(orgpath.len());

    // Track the "previous entry" for mountpoint parent semantics.
    // For the first produced entry the parent is the passed ParentCtx;
    // afterwards it is the previous entry in `out`.
    let mut prev_parent: Option<ParentCtx> = parent.cloned();

    // Root directory entry.
    if fname0 < orgpath.len() && orgpath[fname0] == b'/' {
        let mut i = fname0;
        while i < orgpath.len() && orgpath[i] == b'/' {
            i += 1;
        }
        let e = new_namei(b"/", b"/", level, prev_parent.as_ref(), flags, caches)?;
        prev_parent = Some(ParentCtx::from_entry(&e));
        out.push(e);
        // continue parsing from i — but C sets fname=path+i; components
        // are delimited by '/' in orgpath from i onward.
        let mut pos = i;
        while pos < orgpath.len() {
            // find end of component
            let mut end = pos;
            while end < orgpath.len() && orgpath[end] != b'/' {
                end += 1;
            }
            if end == pos {
                // only slashes remain — eat them; if string ends, done
                pos = end;
                while pos < orgpath.len() && orgpath[pos] == b'/' {
                    pos += 1;
                }
                if pos >= orgpath.len() {
                    break;
                }
                continue;
            }
            // lstat path = orgpath[0..end] — but must collapse the
            // leading-run handling: C keeps orgpath verbatim; the
            // cumulative path is orgpath[..end] only when start==0.
            // For symlink re-parse (start>0) C's `path` is still the
            // full abslink and fname=path+start; the component's
            // lstat path is abslink[..end] too (path is truncated at
            // the '/' after the component). BUT the prefix before
            // `start` is NOT part of fname — however `path` retains
            // it, so lstat sees abslink[..end] which includes prefix.
            let comp = &orgpath[pos..end];
            let lpath = &orgpath[..end];
            let e = new_namei(lpath, comp, level, prev_parent.as_ref(), flags, caches)?;
            prev_parent = Some(ParentCtx::from_entry(&e));
            out.push(e);
            // skip the '/' and any extra slashes
            pos = end;
            while pos < orgpath.len() && orgpath[pos] == b'/' {
                pos += 1;
            }
        }
        return Ok(out);
    }

    // Relative path (or symlink re-parse without leading '/'):
    // components from `start`, lstat path = orgpath[..end_of_comp].
    let mut pos = fname0;
    while pos < orgpath.len() {
        let mut end = pos;
        while end < orgpath.len() && orgpath[end] != b'/' {
            end += 1;
        }
        if end == pos {
            pos = end;
            while pos < orgpath.len() && orgpath[pos] == b'/' {
                pos += 1;
            }
            if pos >= orgpath.len() {
                break;
            }
            continue;
        }
        let comp = &orgpath[pos..end];
        let lpath = &orgpath[..end];
        let e = new_namei(lpath, comp, level, prev_parent.as_ref(), flags, caches)?;
        prev_parent = Some(ParentCtx::from_entry(&e));
        out.push(e);
        pos = end;
        while pos < orgpath.len() && orgpath[pos] == b'/' {
            pos += 1;
        }
    }
    Ok(out)
}

/// Public entry point: parse `path` (operand bytes) into a namei chain.
pub fn build_entries(
    path: &[u8],
    flags: &Flags,
    caches: &mut Caches,
) -> Result<Vec<NameiEntry>, Fatal> {
    add_namei(path, 0, None, flags, caches)
}

/// Public entry point: follow symlinks in `entries` (no-op with -n).
pub fn expand_links(
    entries: &mut Vec<NameiEntry>,
    flags: &Flags,
    caches: &mut Caches,
) -> Result<bool, Fatal> {
    follow_symlinks(entries, flags, caches)
}

/// Port of follow_symlinks(): expand symlink entries in place.
/// Returns Ok(exceeded) — true when MAXSYMLINKS was exceeded.
pub fn follow_symlinks(
    entries: &mut Vec<NameiEntry>,
    flags: &Flags,
    caches: &mut Caches,
) -> Result<bool, Fatal> {
    if flags.nolinks {
        return Ok(false);
    }
    let mut symcount = 0usize;
    let mut i = 0usize;
    while i < entries.len() {
        if entries[i].noent.is_some() || !entries[i].is_symlink() {
            i += 1;
            continue;
        }
        symcount += 1;
        if symcount > MAXSYMLINKS {
            entries.truncate(i + 1);
            return Ok(true);
        }
        let (abslink, relstart) = entries[i].link.clone().unwrap();
        let parent = ParentCtx::from_entry(&entries[i]);
        let sub = add_namei(&abslink, relstart, Some(&parent), flags, caches)?;
        // splice sub-chain after i (old tail already follows at i+1)
        let tail: Vec<NameiEntry> = entries.drain(i + 1..).collect();
        entries.extend(sub);
        entries.extend(tail);
        i += 1;
    }
    Ok(false)
}

/// Port of print_namei() — appends rendered output to `out`.
/// Returns true when a noent entry terminated the listing (rc failure).
pub fn print_namei(
    entries: &[NameiEntry],
    path: &[u8],
    flags: &Flags,
    ucache: &IdCache,
    gcache: &IdCache,
    out: &mut String,
) -> bool {
    out.push_str("f: ");
    out.push_str(&String::from_utf8_lossy(path));
    out.push('\n');
    for e in entries {
        if let Some(errno) = e.noent {
            let mut blanks = 1usize;
            if flags.modes {
                blanks += 9;
            }
            if flags.owners {
                blanks += ucache.width + gcache.width + 2;
            }
            if !flags.vertical {
                blanks += 1;
            }
            if !flags.context {
                blanks += 1;
            }
            blanks += e.level.max(0) as usize * 2;
            out.push_str(&" ".repeat(blanks));
            out.push(' ');
            out.push_str(&String::from_utf8_lossy(&e.name));
            out.push_str(" - ");
            out.push_str(&errno_str(errno));
            out.push('\n');
            return true;
        }

        let md = {
            let mut m = xstrmode(e.st.mode);
            if e.mountpoint {
                let mut b = m.into_bytes();
                if !b.is_empty() {
                    b[0] = b'D';
                }
                m = String::from_utf8_lossy(&b).into_owned();
            }
            m
        };

        if !flags.vertical {
            for _ in 0..e.level.max(0) {
                out.push_str("  ");
            }
            out.push(' ');
        }
        if flags.modes {
            out.push_str(&md);
        } else {
            out.push(md.chars().next().unwrap_or(' '));
        }
        if flags.owners {
            out.push_str(&format!(
                " {:<width$}",
                get_id(ucache, e.st.uid),
                width = ucache.width
            ));
            out.push_str(&format!(
                " {:<width$}",
                get_id(gcache, e.st.gid),
                width = gcache.width
            ));
        }
        if flags.context {
            match &e.context {
                Some((ctx, len)) => {
                    out.push_str(&format!(" {:<width$}", ctx, width = *len));
                }
                None => out.push_str(" ?"),
            }
        }
        if flags.vertical {
            for _ in 0..e.level.max(0) {
                out.push_str("  ");
            }
        }
        out.push(' ');
        out.push_str(&String::from_utf8_lossy(&e.name));
        if e.is_symlink() {
            if let Some((abs, rel)) = &e.link {
                out.push_str(" -> ");
                out.push_str(&String::from_utf8_lossy(&abs[*rel..]));
            }
        }
        out.push('\n');
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xstrmode_formats() {
        assert_eq!(xstrmode(0o040755), "drwxr-xr-x");
        assert_eq!(xstrmode(0o100644), "-rw-r--r--");
        assert_eq!(xstrmode(0o120777), "lrwxrwxrwx");
        assert_eq!(xstrmode(0o104755), "-rwsr-xr-x");
        assert_eq!(xstrmode(0o102755), "-rwxr-sr-x");
        assert_eq!(xstrmode(0o102700), "-rwx--S---");
        assert_eq!(xstrmode(0o101755), "-rwxr-xr-t");
        assert_eq!(xstrmode(0o010644), "prw-r--r--");
        assert_eq!(xstrmode(0o060660), "brw-rw----");
        assert_eq!(xstrmode(0o020666), "crw-rw-rw-");
        assert_eq!(xstrmode(0o140755), "srwxr-xr-x");
    }

    #[test]
    fn errno_str_strips_suffix() {
        assert_eq!(errno_str(2), "No such file or directory");
        assert_eq!(errno_str(20), "Not a directory");
        assert_eq!(errno_str(40), "Too many levels of symbolic links");
    }

    #[test]
    fn link_target_absolute() {
        let (abs, rel) = link_target(b"/tmp/nmlink", b"/etc/hostname");
        assert_eq!(abs, b"/etc/hostname");
        assert_eq!(rel, 0);
    }

    #[test]
    fn link_target_relative() {
        let (abs, rel) = link_target(b"/tmp/dir/rellink", b"sub/file");
        assert_eq!(abs, b"/tmp/dir/sub/file");
        assert_eq!(&abs[rel..], b"sub/file");
    }

    #[test]
    fn link_target_no_slash() {
        let (abs, rel) = link_target(b"rellink", b"hostname");
        assert_eq!(abs, b"hostname");
        assert_eq!(rel, 0);
    }

    #[test]
    fn build_simple_chain() {
        let mut c = Caches::default();
        let f = Flags::default();
        let e = build_entries(b"/etc/hostname", &f, &mut c).unwrap();
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].name, b"/");
        assert_eq!(e[1].name, b"etc");
        assert_eq!(e[2].name, b"hostname");
        assert!(e.iter().all(|x| x.noent.is_none()));
        assert!(e.iter().all(|x| x.level == 0));
    }

    #[test]
    fn missing_tail_is_noent() {
        let mut c = Caches::default();
        let f = Flags::default();
        let e = build_entries(b"/nonexistent_xyz/abc", &f, &mut c).unwrap();
        assert_eq!(e.len(), 3);
        assert!(e[0].noent.is_none());
        assert_eq!(e[1].noent, Some(2));
        assert_eq!(e[2].noent, Some(2));
    }

    #[test]
    fn relative_operand_no_root() {
        let mut c = Caches::default();
        let f = Flags::default();
        let e = build_entries(b"nosuchfile", &f, &mut c).unwrap();
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].name, b"nosuchfile");
        assert_eq!(e[0].noent, Some(2));
    }

    #[test]
    fn symlink_expansion_levels() {
        let dir = std::env::temp_dir().join(format!("namei-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("target");
        std::fs::write(&target, b"x").unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink("target", &link).unwrap();
        let path = link.as_os_str().as_bytes().to_vec();
        let mut c = Caches::default();
        let mut f = Flags::default();
        let mut e = build_entries(&path, &f, &mut c).unwrap();
        let exceeded = expand_links(&mut e, &f, &mut c).unwrap();
        assert!(!exceeded);
        let last = e.last().unwrap();
        assert_eq!(last.name, b"target");
        assert_eq!(last.level, 1);
        // -n stops expansion: chain ends at the symlink itself
        f.nolinks = true;
        let mut e2 = build_entries(&path, &f, &mut c).unwrap();
        expand_links(&mut e2, &f, &mut c).unwrap();
        assert_eq!(e2.last().unwrap().name, b"link");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
