#!/usr/bin/env bash
# release.sh TAG: makes the GitHub release from dist/ and the notes kept in the repository, then
# downloads it again and compares. A release that already exists is left alone.
source "$(dirname "$0")/lib.sh"
need gh
tag=$1
[ "$tag" = "v$VERSION" ] || die "the tag is $tag but Cargo.toml says $VERSION"
notes=$ROOT/packaging/notes/$VERSION.md
[ -s "$notes" ] || die "$notes is missing"
bash "$ROOT/packaging/checksums.sh" complete
gh release create "$tag" --repo "$REPO" --verify-tag --title "Bloodshed $VERSION" --notes-file "$notes" --draft "$DIST"/*
back=$(mktemp -d)
gh release download "$tag" --repo "$REPO" --dir "$back"
DIST=$back bash "$ROOT/packaging/checksums.sh" complete
# Drafts are invisible, so nobody saw a half-uploaded release.
gh release edit "$tag" --repo "$REPO" --draft=false --latest
