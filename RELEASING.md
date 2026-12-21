# Releasing Meshora

1. Set the same version in `Cargo.toml`, `bindings/python/Cargo.toml`, `bindings/python/pyproject.toml`,
   `bindings/python/python/meshora/__init__.py`, `bindings/wasm/Cargo.toml`, `npm/package.json` and
   `godot/addons/meshora/plugin.cfg`.
2. Push to `main`, then publish a GitHub Release with the tag `vX.Y.Z`.
3. The Release workflow tests the code, attaches binaries for Linux, macOS and Windows, and
   publishes to crates.io, PyPI and npm.
4. If a job failed (for example a runner image was retired), fix the workflow on `main`, then
   run it by hand: Actions > Release > Run workflow, with the tag (`vX.Y.Z`) and only the jobs
   still missing (`binaries`, `crates`, `pypi`, `npm`). Registries refuse a version twice, so
   leave out the ones already published.

## One-time setup (owner only)

- **crates.io:** the first version has to be published by hand (`cargo login`, then
  `cargo publish -p meshora`). Then in the crate's Settings > Trusted Publishing add
  repository `xudikk/meshora`, workflow `release.yml`, environment `crates-io`.
- **PyPI:** in your account, Publishing > Add a pending publisher: project `meshora`, owner
  `xudikk`, repository `meshora`, workflow `release.yml`, environment `pypi`.
- **npm:** create an automation access token and save it as the repository secret `NPM_TOKEN`
  (Settings > Secrets and variables > Actions). After the first publish you can switch to npm
  trusted publishing and delete the token.
- In the repository, create the environments `crates-io`, `pypi` and `npm`
  (Settings > Environments) if you want an approval step before each publish.
