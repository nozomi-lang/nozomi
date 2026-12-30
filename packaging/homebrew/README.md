# Homebrew tap formula

Nothing here works yet: there are no releases. Until then, build Nozomi from source, as the
[README](../../README.md#install) says.

`nozomi.rb` is the Homebrew formula that will install prebuilt `nozomi` binaries via:

```sh
brew install nozomi-lang/tap/nozomi
```

## Publishing to `nozomi-lang/homebrew-tap`

1. Create a public repository named `nozomi-lang/homebrew-tap`.
2. Create and push a git tag (for example `v0.1.0`) to `nozomi-lang/nozomi`, then
   manually run the `Release` workflow from the Actions tab with that tag so it
   builds the archives and publishes `SHA256SUMS` to GitHub Releases.
3. Copy `packaging/homebrew/nozomi.rb` to `Formula/nozomi.rb` in
   `nozomi-lang/homebrew-tap`, update `version`, and replace each `REPLACE_WITH_SHA256_*`
   placeholder with the matching digest from `SHA256SUMS`.
4. Commit and push to `nozomi-lang/homebrew-tap`.
