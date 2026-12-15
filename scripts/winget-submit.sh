#!/usr/bin/env bash
# Manifests of one release for the Windows package repository (microsoft/winget-pkgs).
#
#   scripts/winget-submit.sh render <tag> <outdir>   writes the manifest files of <tag> into <outdir>
#   scripts/winget-submit.sh submit <tag>            opens the pull request upstream
#
# The files in packaging/winget are the source; only the version, URL, hash, date and release notes
# link change per release. `submit` needs GH_TOKEN from the account that owns the fork (a classic
# token with the public_repo scope); it pushes through the GitHub API, so nothing is cloned.
# See docs/MAINTAINING.md.
set -euo pipefail

REPO=teamBuzzle/cozzle
UPSTREAM=microsoft/winget-pkgs
ID=teamBuzzle.Cozzle
DIR=manifests/t/teamBuzzle/Cozzle

usage() {
  sed -n '2,6p' "$0" >&2
  exit 2
}

render() { # <tag> <outdir>
  local tag=$1 out=$2 version=${1#v} asset sha date src
  src="$(cd "$(dirname "$0")/.." && pwd)/packaging/winget"
  asset="cozzle-$tag-windows-x86_64.zip"
  sha=$(gh release download "$tag" -R "$REPO" -p SHA256SUMS.txt -O - | awk -v f="$asset" '$2 == f { print toupper($1) }')
  [ ${#sha} = 64 ] || { echo "No checksum for $asset in the $tag release." >&2; exit 1; }
  date=$(gh release view "$tag" -R "$REPO" --json publishedAt --jq '.publishedAt[:10]')
  mkdir -p "$out"
  for file in "$src"/"$ID"*.yaml; do
    sed -e '/^# [^y]/d' \
      -e "s|^PackageVersion: .*|PackageVersion: $version|" \
      -e "s|^ReleaseDate: .*|ReleaseDate: $date|" \
      -e "s|^  InstallerUrl: .*|  InstallerUrl: https://github.com/$REPO/releases/download/$tag/$asset|" \
      -e "s|^  InstallerSha256: .*|  InstallerSha256: $sha|" \
      -e "s|^ReleaseNotesUrl: .*|ReleaseNotesUrl: https://github.com/$REPO/releases/tag/$tag|" \
      "$file" > "$out/$(basename "$file")"
  done
}

submit() { # <tag>
  local tag=$1 version=${1#v} out user fork branch base title box additions body
  if gh api "repos/$UPSTREAM/contents/$DIR/$version" >/dev/null 2>&1; then
    echo "::notice::$ID $version is already in $UPSTREAM."
    return 0
  fi
  # One open pull request per package: upstream asks for it, and a second one would be a duplicate.
  open=$(gh pr list -R "$UPSTREAM" --state open --search "$ID in:title" --json url --jq '.[0].url // empty')
  if [ -n "$open" ]; then
    echo "::notice::An open pull request for $ID exists ($open); not opening another for $version."
    return 0
  fi
  out=$(mktemp -d)
  trap 'rm -rf "$out"' RETURN
  render "$tag" "$out"

  user=$(gh api user --jq .login)
  fork="$user/winget-pkgs"
  gh repo fork "$UPSTREAM" --clone=false >/dev/null 2>&1 || true
  # A new fork takes a moment to appear.
  for _ in 1 2 3 4 5 6; do
    gh repo sync "$fork" --source "$UPSTREAM" --force >/dev/null 2>&1 && break
    sleep 10
  done
  base=$(gh api "repos/$fork/git/ref/heads/master" --jq .object.sha)
  branch="$ID-$version"
  gh api "repos/$fork/git/refs" -f ref="refs/heads/$branch" -f sha="$base" >/dev/null

  if gh api "repos/$UPSTREAM/contents/$DIR" >/dev/null 2>&1; then
    title="Update: $ID to $version"
  else
    title="New package: $ID version $version"
  fi
  additions='[]'
  for file in "$out"/*.yaml; do
    additions=$(jq --arg path "$DIR/$version/$(basename "$file")" --arg contents "$(base64 < "$file" | tr -d '\n')" \
      '. + [{path: $path, contents: $contents}]' <<<"$additions")
  done
  jq -n --arg repo "$fork" --arg branch "$branch" --arg oid "$base" --arg title "$title" --argjson additions "$additions" '{
    query: "mutation($input: CreateCommitOnBranchInput!) { createCommitOnBranch(input: $input) { commit { oid } } }",
    variables: { input: {
      branch: { repositoryNameWithOwner: $repo, branchName: $branch },
      expectedHeadOid: $oid,
      message: { headline: $title },
      fileChanges: { additions: $additions }
    } }
  }' | gh api graphql --input - >/dev/null

  # Only what was really done gets a check mark.
  box() { [ "${1:-}" = true ] && printf x || printf ' '; }
  body="$out/body.md"
  cat > "$body" <<EOF
## 📖 Description
$ID $version: https://github.com/$REPO/releases/tag/$tag

The archive holds two portable executables, the app (\`cozzle\`) and its command line tool (\`cozzle-cli\`).

## ✅ Checklist

- [$(box "${WINGET_CLA_SIGNED:-}")] Signed the [Contributor License Agreement](https://cla.opensource.microsoft.com)
- [ ] Linked to an issue (if applicable)

## 📦 Manifest Checklist

- [x] Checked that there aren't other open [pull requests](https://github.com/$UPSTREAM/pulls) for the same manifest update/change
- [x] This PR only modifies one (1) manifest
- [$(box "${WINGET_VALIDATED:-}")] Validated manifest locally with \`winget validate --manifest <path>\` ([validation guide](https://github.com/$UPSTREAM/blob/master/doc/ValidationFailureGuide.md))
- [$(box "${WINGET_VALIDATED:-}")] Tested manifest locally with \`winget install --manifest <path>\`
- [x] Manifest conforms to the [1.28 schema](https://github.com/$UPSTREAM/tree/master/doc/manifest/schema/1.28.0)
EOF
  gh pr create -R "$UPSTREAM" --base master --head "$user:$branch" --title "$title" --body-file "$body"
}

case "${1:-}" in
  render) [ $# = 3 ] || usage; render "$2" "$3" ;;
  submit) [ $# = 2 ] || usage; submit "$2" ;;
  *) usage ;;
esac
