# STATUS — SigmaOS-SigmaOS-namei

- **Status**: Implemented (Beta)
- **Upstream**: util-linux 2.41.3 `sys-utils/namei.c` port
- **Engine**: component-wise `lstat` chain builder faithful to
  `add_namei`/`new_namei` (cumulative-path truncation semantics, extra-slash
  handling, `relstart` symlink re-parse), `follow_symlinks` with
  `MAXSYMLINKS=20` (glibc `SYMLOOP_MAX` via `<sys/param.h>`), mount-point
  detection via parent dev/ino comparison + `stat(path/..)` for
  symlink/root parents, `xstrmode` port, NSS idcache with display-width
  tracking, `lgetfilecon` via dlopen.
- **Oracle parity**: 80/80 differential invocations byte-identical
  (stdout+stderr+rc) vs util-linux 2.41.3 — all flag combos, symlink
  chains/loops, noent blank alignment, `--nolinks` vs advertised
  `--nosymlinks` quirk, getopt abbreviation/ambiguity.
- **Limits**: idcache width uses char count (upstream uses `wcswidth`;
  differs only for non-printable/wide usernames); SELinux context column
  shows `?` whenever `lgetfilecon` fails (as on SELinux-disabled hosts).
