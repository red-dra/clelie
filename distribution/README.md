# Clelie launch plan

## First release

1. **Build locally.** Use the in-game exporter with a clean starter state for the browser edition. Keep the original repository private. Package the Apple silicon host separately.
2. **Test the actual files.** Check the archive, isolated embedded game, offline play, responsive landing page, download, and local two-player flow. Confirm model work with a loopback test provider. Keep internet invitations experimental.
3. **GitHub publication requires authorization.** Use a separate public repository named `Ismail-Mokoena/clelie-play`. Start with a new Git history containing only the eight files in the Pages bundle. Never change visibility on the development repository or mirror its history. Publish the Mac preview only if approved. Configure Pages for main at the root. Check the home page, Play now, Save offline, and release links while signed out. Verify downloaded checksums.
4. **Publisher review.** The review kit contains a clean web archive, draft listing, cover and three gameplay screenshots. An eligible publisher should review the content, AI disclosures, rights and platform terms. Test the hosted draft before announcing any public link. No account creation, paid hosting or domain is needed for the local build.
5. **First players.** With permission, invite ten testers to try building Echo Hall without coaching. Ask which action was confusing, whether they reached the light show and whether they would play again. Track volunteered feedback and aggregate downloads. No tracking code is embedded in this demo.
6. **Week two.** Fix the biggest onboarding issue, publish a changelog and invite the same group back. A first target is five unassisted builds and three returning players. Revisit hosting costs only after learning what people want to do together.

## Rebuild from the repository root

Use Node 22.12 or newer, Python 3.9+, zip, unzip, Cargo with the locked dependencies, Playwright and Chrome. The native build requires an Apple silicon Mac.

```sh
cargo test --locked --workspace
sh distribution/build-mac.sh
node distribution/build-web.mjs --mac
mkdir -p target/debug
cc -Wall -Werror -framework JavaScriptCore distribution/studio/check.c -o target/debug/clelie-studio-check
node --test tests/*.test.mjs
node tests/studio.e2e.cjs
node tests/launch.e2e.cjs
node tests/online.e2e.cjs
unzip -oq target/launch/release/Clelie-macOS-arm64.zip -d target/launch/unpacked
CLELIE_BIN=target/launch/unpacked/Clelie/clelie node tests/aether.e2e.cjs
python3 distribution/assemble.py
python3 distribution/review.py
```

Omit `--mac` from the web build for a browser-only page. The native files stay separate. The tests generate screenshots from the starter world. The staged site uses a reviewed gameplay capture from `distribution/site/plaza.jpg`. To update it, review the new `media/panorama.jpg` before copying it to that source file and rebuilding.

All outputs are in `target/launch`. `Pages.zip` is the allowlisted site. `release/` contains download assets and SHA256SUMS. `Review.zip` is private review material. Open `Review.html` for the standalone offline preview of the listing and embedded game. The nested `Aether-Isles.zip` is the only web game archive and contains just index.html. Neither the development repository nor the entire launch directory belongs on a public server.

## If a release fails

Keep the previous good site and downloads available until the replacement passes. Revert a broken public site commit and remove affected download assets when authorized. Public copies may persist. Never submit credentials or player data in issues.
