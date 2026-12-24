# Setup, build, test, install

Everything below is the FMC apps repo's own flow (`make doctor`, `make build`, `make run`). Everything marked
**(not run by the author)** was written from the repo's Makefile and docs and not executed on that OS.

Drop this folder into the apps repo as `apps/glitch/` (next to `apps/orbit/`). The workspace picks it up (`members = ["*"]`).
Check which repo is canonical first: the README of `fmctools/apps` links `cmf-tech-community/apps` and
`cmf-tech-community/cmf-watch-sdk` (the Makefile clones the SDK from the latter).

## CachyOS (Arch)

```bash
sudo pacman -S --needed git base-devel rustup uv resvg      # resvg: or `cargo install resvg`
rustup default stable
rustup target add thumbv7em-none-eabi
rustup component add llvm-tools
git clone <your fork or the apps repo> apps && cd apps
cp -r /path/to/glitch apps/glitch
make sdk
make doctor                    # the "emulator only" lines may stay MISSING
make test APP=glitch         # host unit tests
make check
make build APP=glitch        # -> target/glitch.wp2app
make sim APP=glitch          # window; add SIM_ARGS="--headless --script s.txt --frames out" for screenshots
```

Install on the watch over BLE (needs the patched firmware and the App Loader on the watch, see the store's /firmware page):

```bash
make scan                                  # prints the watch address
make run APP=glitch ADDRESS=<address>    # installs the loader if missing, then the app
make list ADDRESS=<address>                # check; make remove SLOT=N ADDRESS=<address> to undo
```
BlueZ must be running (`systemctl status bluetooth`). **(not run by the author)**

## Windows 11 (not run by the author)

The Makefile needs `make`, `sed`, `uname` and a POSIX shell. Use **MSYS2** or **Git Bash** with make, in native Windows
(not WSL2: WSL2 has no Bluetooth, so the BLE install would fail; WSL2 is fine for build and test only).

```powershell
winget install Rustlang.Rustup Git.Git astral-sh.uv
winget install MSYS2.MSYS2        # then in an MSYS2 shell: pacman -S make
cargo install resvg
rustup target add thumbv7em-none-eabi
rustup component add llvm-tools
```
Then in Git Bash or MSYS2 (with `~/.cargo/bin` on PATH):
```bash
git clone <your fork or the apps repo> apps && cd apps
cp -r /path/to/glitch apps/glitch
make sdk && make doctor
make test APP=glitch && make build APP=glitch
make scan
make run APP=glitch ADDRESS=<address>
```
The SDK's `docs/emulator-windows.md` covers the Windows emulator.

## What `make doctor` still needs for the emulator or a real watch

Only for `make emu` and emulator installs: a `cmf-watch-utils` checkout (with `runtime/` and `fixtures/`), the stock
firmware `JX402_V1.0.0.73.bin` under its `dumps/binaries/firmware/`, a stock NOR image (`STOCK_NOR`), `netsimd` from the
Android SDK emulator, and Tk 8.6 `wish`. A real watch needs none of them, only BLE and the patched firmware plus loader.
The `make sim` simulator needs none of them.
