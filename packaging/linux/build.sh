#!/usr/bin/env bash
# Builds the release binary. Meant to run inside the container `container.sh` starts: AlmaLinux 9
# has glibc 2.34, the oldest the Blood compiler itself runs on, so nothing newer can slip in.
source "$(dirname "$0")/../lib.sh"
FLOOR=2.34
if command -v dnf >/dev/null; then
  dnf -q -y install --setopt=install_weak_deps=False gcc clang lld git-core tar gzip findutils binutils diffutils
fi
bash "$ROOT/packaging/toolchain.sh"
export PATH="$HOME/.cargo/bin:$HOME/.blood/bin:$PATH" RUSTUP_TOOLCHAIN=$RUST_VERSION
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target/floor}
BLOOD_CPU=$(engine_cpu); export BLOOD_CPU
git config --global --add safe.directory '*'
cd "$ROOT"
profile=${PROFILE:-release}
cargo build --profile "$profile" --locked -p bloodshed
[ "$profile" = dev ] && profile=debug
out=$ROOT/target/package/linux-$(arch_of "$(uname -m)")
mkdir -p "$out"
install -m755 "$CARGO_TARGET_DIR/$profile/bloodshed" "$out/bloodshed"

newest=$(objdump -T "$out/bloodshed" | grep -o 'GLIBC_[0-9.]*' | cut -d_ -f2 | sort -Vu | tail -1)
say "newest glibc symbol: $newest (floor $FLOOR)"
[ "$(printf '%s\n' "$newest" "$FLOOR" | sort -V | tail -1)" = "$FLOOR" ] || die "needs glibc $newest"
objdump -p "$out/bloodshed" | sed -n 's/ *NEEDED *//p' | tee "$out/needed.txt"
# Whoever started the container owns the results.
[ -z "${OWNER:-}" ] || chown -R "$OWNER" "$ROOT/target"
