# SigmaOS-namei

namei — follow a pathname until a terminal point is found (util-linux port)

**Status:** Beta · GPL-3.0-or-later

## Component Contract

- **Provides:** `namei`, `path-resolution-trace`
- **Depends on:** none declared
- **Test evidence:** `cargo test: 9 lib + 15 CLI tests green; 80-invocation differential vs util-linux 2.41.3 byte-identical`
- **Next milestone:** publish to GitHub; registry + wiki sync

## Overview

Follow a pathname until a terminal point is found — a faithful Rust port of
util-linux 2.41.3 `namei(1)`.

## Usage

```
namei [options] <pathname>...
```

- `-x, --mountpoints` — mark mount-point directories with `D`
- `-m, --modes` — show ls(1)-like mode bits per component
- `-o, --owners` — show owner/group names (NSS lookup, cached widths)
- `-l, --long` — `-m -o -v` long listing
- `-n, --nolinks` — do not follow symlinks (note: help text says
  `--nosymlinks`, but the registered long option is `--nolinks`, matching
  upstream)
- `-v, --vertical` — vertical alignment of modes/owners
- `-Z, --context` — SELinux context per component (`lgetfilecon` via
  dlopen'd libselinux; `?` when unavailable)

Symlinks are followed recursively (relative targets resolved against the
link's directory); the effective limit is `MAXSYMLINKS=20` from glibc's
`<sys/param.h>` (`SYMLOOP_MAX`), matching the reference build.

Exit status: `0` all resolved, `1` on missing components, symlink-limit
exceeded, or fatal stat/readlink errors.

## Verification

- `cargo test` — 9 lib + 15 CLI tests
- `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`
- Differential harness vs `/usr/bin/namei` (util-linux 2.41.3):
  80 invocations byte-identical on stdout+stderr+exit code

## See Also

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-namei)
- [README](../README.md) · [AGENTS](../AGENTS.md) · [COMPONENT.toml](../COMPONENT.toml)
- [SigmaOS Fleet Registry](https://github.com/AaryanSinghChauhan09/SigmaOS)
- [SigmaOS Documentation](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki)
