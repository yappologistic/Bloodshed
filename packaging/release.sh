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
# gh would make a second draft beside one that is left over, and then publish whichever it finds first.
there=$(gh api --paginate "repos/$REPO/releases?per_page=100" --jq ".[] | select(.tag_name == \"$tag\") | .html_url")
[ -z "$there" ] || die "$tag has a release already: $there. If it is a leftover draft, delete it and run this again."
# Until it is published the draft is ours alone, so one that went wrong goes away again.
trap 'gh release delete "$tag" --repo "$REPO" --yes || true' EXIT
gh release create "$tag" --repo "$REPO" --verify-tag --title "Bloodshed $VERSION" --notes-file "$notes" --draft "$DIST"/*
back=$(mktemp -d)
gh release download "$tag" --repo "$REPO" --dir "$back"
DIST=$back bash "$ROOT/packaging/checksums.sh" complete
trap - EXIT
# Drafts are invisible, so nobody saw a half-uploaded release.
gh release edit "$tag" --repo "$REPO" --draft=false --latest
