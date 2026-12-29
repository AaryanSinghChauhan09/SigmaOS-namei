# SigmaOS-namei

Follow a pathname until a terminal point is found: component-wise lstat chain, recursive symlink resolution (MAXSYMLINKS=20 via sys/param.h), mount-point D markers, -m/-o/-l/-v/-Z listing modes, NSS idcache, util-linux-faithful getopt diagnostics (util-linux namei port)

## Overview

`SigmaOS-namei` — Follow a pathname until a terminal point is found: component-wise lstat chain, recursive symlink resolution (MAXSYMLINKS=20 via sys/param.h), mount-point D markers, -m/-o/-l/-v/-Z listing modes, NSS idcache, util-linux-faithful getopt diagnostics (util-linux namei port). It follows the fleet-wide
engineering principles: single responsibility, fail-fast errors, secure
defaults, AAA-tested code, and SigmaOS identity only.

## Component Contract

See `COMPONENT.toml` for the machine-readable contract (`provides`,
`depends_on`, maturity). See `AGENTS.md` for agent/contributor rules.

## See Also

- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector and registry
