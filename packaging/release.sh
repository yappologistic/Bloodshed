#!/usr/bin/env bash
# release.sh TAG: makes the GitHub release from dist/ and the notes kept in the repository, then
# downloads it again and compares. GitHub's own page makes a tag only together with a release, so one
# that is empty or marked as a pre-release is unfinished, and is filled. A finished one is left alone.
source "$(dirname "$0")/lib.sh"
need gh
tag=$1
[ "$tag" = "v$VERSION" ] || die "the tag is $tag but Cargo.toml says $VERSION"
notes=$ROOT/packaging/notes/$VERSION.md
[ -s "$notes" ] || die "$notes is missing"
bash "$ROOT/packaging/checksums.sh" complete
# gh would make a second draft beside one that is left over, and then publish whichever it finds first.
state='if .draft then "draft" elif .prerelease or (.assets | length) == 0 then "unfinished" else "finished" end'
there=$(gh api --paginate "repos/$REPO/releases?per_page=100" --jq ".[] | select(.tag_name == \"$tag\") | $state")
case "$there" in
  '')
    # Until it is published the draft is ours alone, so one that went wrong goes away again.
    trap 'gh release delete "$tag" --repo "$REPO" --yes || true' EXIT
    gh release create "$tag" --repo "$REPO" --verify-tag --title "Bloodshed $VERSION" --notes-file "$notes" --draft "$DIST"/*
    ;;
  unfinished)
    # The mark says to visitors, and to a second run, that files are still to come.
    gh release edit "$tag" --repo "$REPO" --prerelease
    gh release upload "$tag" --repo "$REPO" --clobber "$DIST"/*
    ;;
  *) die "$tag has a release already ($there). If it is a leftover draft, delete it and run this again." ;;
esac
back=$(mktemp -d)
gh release download "$tag" --repo "$REPO" --dir "$back"
DIST=$back bash "$ROOT/packaging/checksums.sh" complete
trap - EXIT
gh release edit "$tag" --repo "$REPO" --title "Bloodshed $VERSION" --notes-file "$notes" \
  --draft=false --prerelease=false --latest
