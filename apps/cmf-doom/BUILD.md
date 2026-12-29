# CMF Doom

Run `make build APP=cmf-doom` and `make test APP=cmf-doom` from the repository root.
The build uses uv, Python 3.12, Zig 0.13.0, pyelftools 0.33 and the SDK from make sdk.
The desktop simulator lacks the direct display and memory services this app needs.

The MIT integration checks the source ZIP against the SHA-256 in compile.py
before extracting or running anything from it. To use a reviewed local copy
set CMF_DOOM_SOURCE to its absolute path. The digest check still applies.
Review the [source tree](https://github.com/DuGanTaDa/CMF-Arcade/tree/main/source/cmf-doom)
and the ZIP before accepting a new digest.

The builder needs network access to the CMF Arcade data pack to derive
metadata and timbres. It verifies the archive before reading its contents.
The port compiles C and Rust, separates the runtime tables, and compresses
the code to fit the watch. It emits ARM assembly with an entry point and
relocations for the standard FMC linker and package steps.

The resulting app includes PureDOOM. The proposed distribution uses GPLv2
for the combined app, with the original MIT and zlib notices preserved.
The upstream license and earlier source header wording require clarification.
Distribution needs maintainer approval and matching source access for each
store build, including this integration and the exact SDK revision.

## Revision 12 performance behavior

During active levels the port checks every 450 ms whether it can extend
the firmware's existing input timeout to 2000 ms. This uses private firmware
addresses selected by signature for Watch Pro 2 and Watch 3 Pro. Physical Watch 3 Pro verification is pending. The helper
checks instruction signatures, the input pointer, callback and pending timer
state before rescheduling. A mismatch skips renewal. It cannot revive an
expired boost. Menus, suspension and exit allow normal expiry. See
`src/input_boost.c` in the pinned source for review.
