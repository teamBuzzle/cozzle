# cozzle-packages

The apt and rpm package repositories of [cozzle](https://github.com/teamBuzzle/cozzle), served with GitHub Pages at <https://teambuzzle.github.io/cozzle-packages>.

- Install steps: the [cozzle README](https://github.com/teamBuzzle/cozzle#install).
- This repository holds no packages. `.github/workflows/publish.yml` rebuilds the whole site from the `.deb` and `.rpm` files of the newest cozzle releases, checks them against each release's signed `SHA256SUMS.txt`, signs the indexes and deploys.
- The scripts live in cozzle: `scripts/package-repo-fetch.sh` and `scripts/package-repo.sh`, and this repository's own files are kept in `packaging/linux/repository`. Maintainer notes: `docs/MAINTAINING.md` there ("Linux package repositories").
- The repositories go live once the signing key is set up (`scripts/package-key-setup.sh` in cozzle). Until then the workflow ends with a notice and deploys nothing.
- Report problems in the [cozzle issues](https://github.com/teamBuzzle/cozzle/issues).
