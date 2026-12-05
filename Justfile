# Q-CTRL build recipes
# Requires: https://github.com/casey/just
# On Windows, run just from Git Bash: the recipes use sh, cp and tee.
#
# Usage:
#   just        → debug build + copy binary to repo root
#   just build  → same as above
#   just release → release build + copy binary to repo root
#   just run    → debug build, copy, then launch from repo root
#
# Local builds, debug and release, are copied to the repo root as qctrl-app
# (qctrl-app.exe on Windows). A root file called qctrl would collide with the
# qctrl/ source folder. The binaries published on GitHub Releases are named by
# the release workflow instead (qctrl-macos-aarch64, qctrl-linux-x86_64, qctrl.exe).

repo_root := justfile_directory()
bin_name  := "qctrl"
# Cargo adds .exe to the binary name on Windows.
exe       := if os_family() == "windows" { ".exe" } else { "" }
built     := bin_name + exe
src_dir   := repo_root / "qctrl"
dest      := repo_root / ("qctrl-app" + exe)

# Default: debug build
default: build

# Debug build — fast iteration
build:
    cd "{{src_dir}}" && cargo build
    rm -f "{{dest}}"
    cp "{{src_dir}}/target/debug/{{built}}" "{{dest}}"
    @echo "Binary copied to: {{dest}}"

# Release build — optimised, for distribution
release:
    cd "{{src_dir}}" && cargo build --release
    rm -f "{{dest}}"
    cp "{{src_dir}}/target/release/{{built}}" "{{dest}}"
    @echo "Binary copied to: {{dest}}"

# Build (debug) and launch immediately from repo root, tee logs to qctrl-debug.log
run: build
    "{{dest}}" 2>&1 | tee qctrl-debug.log
