---
name: release-check
description: Verify a published Mac release from what people actually download - both disk images notarised and stapled, both Sparkle feeds signed over the right files, each image holding the right architecture and version. Read-only. Run after every pnpm release (the release skill runs it), and whenever a release is doubted. A release that fails this isn't done.
---

# Check a release

A release is checked from the files people download, not from what the build printed. A locked
keychain once let a version go out signed but not notarised, and it was reported as notarised without
anyone looking. `scripts/bundle.sh` now stops on that; this check is what proves it worked.

## 1. Download what's published

In a temp folder of your own:

```sh
dir=$(mktemp -d "${TMPDIR:-/tmp}/release-check.XXXXXX") && cd "$dir"
tag=v<version>
gh release download "$tag" --repo itsjonasarden/akyba --dir .
for kind in apple-silicon intel; do
  curl -sSLo "latest-appcast-$kind.xml" "https://github.com/itsjonasarden/akyba/releases/latest/download/appcast-$kind.xml"
done
```

Right after publishing, `releases/latest` can serve the previous feed for a few minutes. A feed
that looks old is fetched again before it's called wrong.

## 2. Check each disk image

For each of `Akyba-<version>-apple-silicon.dmg`, `Akyba-<version>-intel.dmg` and the unversioned
`Akyba-apple-silicon.dmg`, `Akyba-intel.dmg`:

- **Notarised**: `spctl -a -t open --context context:primary-signature -v <dmg>` says
  `accepted` and `source=Notarized Developer ID`. Anything else fails.
- **Stapled**: `xcrun stapler validate <dmg>` says `The validate action worked!`.
- **The unversioned copy is the same file**: `shasum -a 256` of it equals the versioned one's.
- **What's inside**: `hdiutil attach -nobrowse -readonly -mountpoint <dir>/mnt <dmg>`, then
  - `lipo -archs <mnt>/Akyba.app/Contents/MacOS/akyba`: `arm64` in the Apple Silicon image,
    `x86_64` in the Intel one;
  - `/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' <mnt>/Akyba.app/Contents/Info.plist`
    is the version;
  - `codesign --verify --deep --strict -v <mnt>/Akyba.app` passes, and
    `spctl -a -t exec -vv <mnt>/Akyba.app` says `Notarized Developer ID`;
  - `hdiutil detach <dir>/mnt`.

## 3. Check each feed

For `appcast-apple-silicon.xml` and `appcast-intel.xml`, both the release's and `latest`'s:

- `sparkle:version` and `shortVersionString` are the version, and the enclosure's `url` points to
  this tag's image of the same kind (never the other kind's).
- `length` equals the image's size in bytes (`stat -f%z`).
- `sparkle:edSignature` is right for the image. Ed25519 signatures are deterministic, so signing
  the downloaded image again (`"$(sh scripts/sparkle.sh)/bin/sign_update" <dmg>`, with the key in
  the keychain) prints the same signature and length. Without the key on this Mac, say this point
  wasn't checked.
- The notes in `<description>` are `docs/releases/<version>.md`, not commit subjects.

## 4. Report

A table: each file, each check, pass or fail, with the line of output that proves it. Any fail means
the release isn't done: say so first, in words, and stop. The fix is the maintainer's call. It's
usually signing, notarising and stapling the images again, running `sign_update` again, patching
`edSignature` and `length` in both feeds, and `gh release upload --clobber` with the versioned and
unversioned images and the feeds. That publishes, so it needs their yes.

Clean up the temp folder when done.
