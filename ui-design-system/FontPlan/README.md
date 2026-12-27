# Canopy typography · 1.1

This standalone update replaces the Segoe UI recommendation in Canopy 1.0. Apply it to all ten palettes. Keep the MPC-BE backend, colors, video geometry, icons and interaction model unchanged.

![Geist player and settings](reference/Canopy-Geist.png)

**Start here.** Open specimen.html after extracting the complete directory. It uses local fonts. Compare it with the reference PNG at normal desktop scale. The PNG illustrates hierarchy and spacing. The logical sizes in tokens/typography.json govern implementation.

**Codex task.** Read implementation.md and acceptance.md. Inspect the target project's instructions and pinned GPUI revision. Implement the typography migration in the Rust frontend, include the supplied assets and licenses in release packaging, then run the checks. Report changed files, actual resolved faces, tests and any remaining platform gaps. Avoid unrelated dependency upgrades. This archive is a plan and asset kit. It does not modify the original ZIP.

## Assets

- fonts/Geist/Geist.ttf is the upright variable face, version 1.800, weight range 100–900. [Google Fonts source](https://github.com/google/fonts/tree/main/ofl/geist).
- fonts/JetBrainsMono/JetBrainsMonoNerdFontMono-Regular.ttf is the upright fixed-width Regular face, JetBrains Mono 2.304 patched by Nerd Fonts 3.5.1. [Nerd Fonts source](https://github.com/ryanoasis/nerd-fonts/tree/master/patched-fonts/JetBrainsMono/Ligatures).
- Distribute both OFL.txt files under their separate directories, plus Nerd-Fonts-LICENSE.txt. The binaries are unmodified. No network request or system-wide installation is needed.
- tokens/metrics.json is a copy of the original Canopy metrics with the UI family updated. For projects that have customized metrics, merge only type.ui. The role table in tokens/typography.json extends those metrics.
- SHA256SUMS records file hashes. Run sha256sum -c SHA256SUMS in this directory to verify the extracted kit on systems with GNU coreutils.
