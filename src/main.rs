// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-namei — CLI entry point (util-linux namei.c port).

use sigmaos_namei::*;
use std::env;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::process::exit;
use std::sync::{Mutex, OnceLock};

static ARGV0: OnceLock<String> = OnceLock::new();
static PROG: OnceLock<String> = OnceLock::new();
static OUT: OnceLock<Mutex<String>> = OnceLock::new();

fn out_buf() -> &'static Mutex<String> {
    OUT.get_or_init(|| Mutex::new(String::new()))
}

fn argv0_raw() -> &'static str {
    ARGV0.get().map(String::as_str).unwrap_or("namei")
}
fn prog() -> &'static str {
    PROG.get().map(String::as_str).unwrap_or("namei")
}

fn out_push(s: &str) {
    if let Ok(mut o) = out_buf().lock() {
        o.push_str(s);
    }
}

fn flush_out() {
    let s = out_buf()
        .lock()
        .map(|mut o| std::mem::take(&mut *o))
        .unwrap_or_default();
    let mut so = std::io::stdout().lock();
    let _ = so.write_all(s.as_bytes());
    let _ = so.flush();
}

fn err_errno(msg: &str, errno: i32) -> ! {
    flush_out();
    eprintln!("{}: {}: {}", prog(), msg, errno_str(errno));
    exit(1);
}

fn warnx(msg: &str) {
    eprintln!("{}: {}", prog(), msg);
}

fn tryhelp() -> ! {
    eprintln!("Try '{} --help' for more information.", prog());
    exit(1);
}

fn errtryhelp(msg: &str) -> ! {
    flush_out();
    eprintln!("{}: {}", argv0_raw(), msg);
    tryhelp();
}

fn usage() -> ! {
    flush_out();
    print!("\nUsage:\n namei [options] <pathname>...\n\nFollow a pathname until a terminal point is found.\n\nOptions:\n -x, --mountpoints   show mount point directories with a 'D'\n -m, --modes         show the mode bits of each file\n -o, --owners        show owner and group name of each file\n -l, --long          use a long listing format (-m -o -v) \n -n, --nosymlinks    don't follow symlinks\n -v, --vertical      vertical align of modes and owners\n -Z, --context       print any security context of each file \n -h, --help          display this help\n -V, --version       display version\n\nFor more details see namei(1).\n");
    let _ = std::io::stdout().flush();
    exit(0);
}

fn version() -> ! {
    flush_out();
    println!("namei from util-linux 2.41.3");
    exit(0);
}

const LONGOPTS: &[(&str, u8)] = &[
    ("help", b'h'),
    ("version", b'V'),
    ("mountpoints", b'x'),
    ("modes", b'm'),
    ("owners", b'o'),
    ("long", b'l'),
    ("nolinks", b'n'),
    ("vertical", b'v'),
    ("context", b'Z'),
];

fn match_long(name: &str) -> Result<usize, Vec<String>> {
    let matches: Vec<usize> = LONGOPTS
        .iter()
        .enumerate()
        .filter(|(_, (n, _))| n.starts_with(name))
        .map(|(i, _)| i)
        .collect();
    if matches.len() == 1 {
        Ok(matches[0])
    } else if matches.is_empty() {
        Err(vec![])
    } else {
        Err(matches.iter().map(|&i| LONGOPTS[i].0.to_string()).collect())
    }
}

fn main() {
    let args: Vec<Vec<u8>> = env::args_os()
        .map(|a| a.as_os_str().as_bytes().to_vec())
        .collect();
    if !args.is_empty() {
        let _ = ARGV0.set(String::from_utf8_lossy(&args[0]).into_owned());
        let base = args[0]
            .iter()
            .rposition(|&b| b == b'/')
            .map(|i| &args[0][i + 1..])
            .unwrap_or(&args[0]);
        let _ = PROG.set(String::from_utf8_lossy(base).into_owned());
    }

    let mut flags = Flags::default();
    let mut operands: Vec<Vec<u8>> = Vec::new();
    let mut i = 1usize;
    let mut end_opts = false;
    while i < args.len() {
        let a = &args[i];
        if end_opts || a.is_empty() || a[0] != b'-' || a.len() == 1 {
            operands.push(a.clone());
            i += 1;
            continue;
        }
        if a == b"--" {
            end_opts = true;
            i += 1;
            continue;
        }
        if a.starts_with(b"--") {
            let body = &a[2..];
            let (name, has_eq) = match body.iter().position(|&b| b == b'=') {
                Some(p) => (&body[..p], true),
                None => (body, false),
            };
            let name_s = String::from_utf8_lossy(name).into_owned();
            match match_long(&name_s) {
                Ok(idx) => {
                    if has_eq {
                        errtryhelp(&format!(
                            "option '--{}' doesn't allow an argument",
                            LONGOPTS[idx].0
                        ));
                    }
                    apply_flag(&mut flags, LONGOPTS[idx].1);
                    i += 1;
                }
                Err(names) if names.is_empty() => {
                    errtryhelp(&format!("unrecognized option '--{}'", name_s));
                }
                Err(names) => {
                    let list: Vec<String> = names.iter().map(|n| format!("'--{}'", n)).collect();
                    errtryhelp(&format!(
                        "option '--{}' is ambiguous; possibilities: {}",
                        name_s,
                        list.join(" ")
                    ));
                }
            }
            continue;
        }
        for &b in &a[1..] {
            match b {
                b'h' => usage(),
                b'V' => version(),
                _ => apply_flag(&mut flags, b),
            }
        }
        i += 1;
    }

    if operands.is_empty() {
        warnx("pathname argument is missing");
        flush_out();
        tryhelp();
    }

    let mut caches = Caches::default();
    let mut rc = EXIT_SUCCESS;

    for path in &operands {
        // top-level stat(2): failure sets rc but processing continues
        if stat_path(path).is_err() {
            rc = EXIT_FAILURE;
        }
        let mut entries = match build_entries(path, &flags, &mut caches) {
            Ok(e) => e,
            Err(f) => err_errno(&f.msg, f.errno),
        };
        if entries.is_empty() {
            continue;
        }
        let sml = match expand_links(&mut entries, &flags, &mut caches) {
            Ok(s) => s,
            Err(f) => err_errno(&f.msg, f.errno),
        };
        let mut buf = String::new();
        let failed = print_namei(
            &entries,
            path,
            &flags,
            &caches.ucache,
            &caches.gcache,
            &mut buf,
        );
        out_push(&buf);
        if failed {
            rc = EXIT_FAILURE;
            continue;
        }
        if sml {
            rc = EXIT_FAILURE;
            warnx(&format!(
                "{}: exceeded limit of symlinks",
                String::from_utf8_lossy(path)
            ));
        }
    }

    flush_out();
    exit(rc);
}

fn apply_flag(flags: &mut Flags, c: u8) {
    match c {
        b'h' => usage(),
        b'V' => version(),
        b'l' => {
            flags.owners = true;
            flags.modes = true;
            flags.vertical = true;
        }
        b'm' => flags.modes = true,
        b'n' => flags.nolinks = true,
        b'o' => flags.owners = true,
        b'x' => flags.mountpoints = true,
        b'v' => flags.vertical = true,
        b'Z' => flags.context = true,
        _ => errtryhelp(&format!("invalid option -- '{}'", c as char)),
    }
}
