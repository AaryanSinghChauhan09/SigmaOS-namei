// SPDX-License-Identifier: GPL-3.0-or-later
//! CLI integration tests for sigmaos-namei.

use std::process::Command;

fn ni(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_sigmaos-namei"))
        .args(args)
        .output()
        .unwrap()
}

fn stderr(o: &std::process::Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}
fn stdout(o: &std::process::Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn version_string() {
    let o = ni(&["--version"]);
    assert!(o.status.success());
    assert_eq!(stdout(&o), "namei from util-linux 2.41.3\n");
}

#[test]
fn help_exits_zero() {
    let o = ni(&["--help"]);
    assert!(o.status.success());
    let out = stdout(&o);
    assert!(out.contains("Follow a pathname until a terminal point is found."));
    assert!(out.contains("--nosymlinks")); // help text (longopt is --nolinks)
    assert!(out.contains("namei(1)"));
}

#[test]
fn simple_path_listing() {
    let o = ni(&["/etc/hostname"]);
    assert!(o.status.success());
    let out = stdout(&o);
    assert!(out.starts_with("f: /etc/hostname\n"));
    assert!(out.contains(" d /\n"));
    assert!(out.contains(" d etc\n"));
    assert!(out.contains(" - hostname\n"));
}

#[test]
fn missing_path_rc1() {
    let o = ni(&["/nonexistent_xyz"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stdout(&o).contains("nonexistent_xyz - No such file or directory"));
}

#[test]
fn modes_flag() {
    let o = ni(&["-m", "/etc/hostname"]);
    assert!(o.status.success());
    assert!(stdout(&o).contains(" drwxr-xr-x /\n"));
}

#[test]
fn owners_flag() {
    let o = ni(&["-o", "/etc/hostname"]);
    assert!(o.status.success());
    assert!(stdout(&o).contains("root"));
}

#[test]
fn long_format() {
    let o = ni(&["-l", "/etc/hostname"]);
    assert!(o.status.success());
    let out = stdout(&o);
    assert!(out.contains("drwxr-xr-x"));
    assert!(out.contains("root"));
}

#[test]
fn mountpoints_marks_root() {
    let o = ni(&["-x", "/"]);
    assert!(o.status.success());
    assert!(stdout(&o).contains(" D /\n"));
}

#[test]
fn symlink_followed() {
    let dir = std::env::temp_dir().join(format!("namei-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t"), b"x").unwrap();
    std::os::unix::fs::symlink("t", dir.join("l")).unwrap();
    let p = dir.join("l");
    let o = ni(&[p.to_str().unwrap()]);
    assert!(o.status.success());
    let out = stdout(&o);
    assert!(out.contains(" -> t\n"));
    assert!(out.contains(" t\n"));
    let o2 = ni(&["-n", p.to_str().unwrap()]);
    assert!(!stdout(&o2).contains("\n t\n") || stdout(&o2).lines().count() < out.lines().count());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_operands() {
    let o = ni(&[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("pathname argument is missing"));
    assert!(stderr(&o).contains("Try '"));
}

#[test]
fn invalid_option() {
    let o = ni(&["-Q", "/"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("invalid option"));
}

#[test]
fn unrecognized_long() {
    let o = ni(&["--bogus", "/"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("unrecognized option"));
}

#[test]
fn nosymlinks_long_rejected() {
    // help advertises --nosymlinks but the registered longopt is --nolinks
    let o = ni(&["--nosymlinks", "/etc/hostname"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("unrecognized option"));
}

#[test]
fn nolinks_long_accepted() {
    let o = ni(&["--nolinks", "/etc/hostname"]);
    assert!(o.status.success());
}

#[test]
fn multiple_operands_continues() {
    let o = ni(&["/nonexistent_xyz", "/etc/hostname"]);
    assert_eq!(o.status.code(), Some(1));
    let out = stdout(&o);
    assert!(out.contains("f: /nonexistent_xyz"));
    assert!(out.contains("f: /etc/hostname"));
}
