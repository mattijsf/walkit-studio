# walkit-studio

Browser-based workbench for creating, inspecting, painting, scripting, debugging, and exporting Winamp Classic (`.wsz`) and Modern (`.wal`) skins, powered by [walkit](https://github.com/mattijsf/walkit).

**Live app:** https://mattijsf.github.io/walkit-studio/  
**Skinning guide:** https://mattijsf.github.io/walkit/skinning/

## Highlights

- **Stage & Inspector**: live interactive Classic and Modern skin preview at `1x` or `2x`, object picking, live XML attribute edits, container/shade toggles, and a Modern color theme editor.
- **Paint Studio**: pixel editor with Classic & Modern sprite zone overlays, zone locking, `@2x` companion generation/sync, `genex.bmp` palette inspector, chroma-key `region.txt` generator, 9-slice helper, and `.cur` / `.ani` cursor preview.
- **Code Studio**: CodeMirror 6 IDE with schema-driven XML & MAKI autocomplete, hover docs, `Cmd/Ctrl+Click` go-to-definition, live color pickers in the gutter, and read-only `.maki` bytecode disassembly.
- **Debug & Validator**: RenderDoc-style draw list inspector with paint replay scrubber (`0..N`), live frame diffing, MAKI bytecode inspector, and XML/MAKI broken-reference validation with clickable `file:line` jumps.
- **Local-first**: runs 100% client-side in WebAssembly, auto-saves sessions to IndexedDB, supports project-level undo/redo for file operations, and exports `.wsz` / `.wal` archives directly.

## Architecture

- `src/`: Rust & WebAssembly core (`walkit-studio`), depending on the published [`walkit`](https://crates.io/crates/walkit) crate.
- `web/`: React 19 + TypeScript + Vite + Tailwind CSS v4 + CodeMirror 6 workbench.
- `spec/`: Schema documentation JSON (`skin-docs.json`, `maki-docs.json`) powering autocomplete, hover docs, and sprite zone overlays.
- `assets/`: Bundled example skins (`walkit-classic.wsz`, `walkit-modern.wal`) and fallback TrueType fonts.

## Local Development

Prerequisites: Rust (`wasm32-unknown-unknown` target), `wasm-pack`, and Node.js 20+.

```bash
# 1. Build the WebAssembly core into ./pkg
wasm-pack build . --target web --release --out-dir pkg --no-opt

# 2. Install frontend dependencies and start Vite dev server
cd web
npm install
npm run dev
```

Run Rust & TypeScript checks:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cd web && npm run typecheck && npm run build
```

## URL Parameters

Launch directly with a skin, template, mode, or file:

- `?url=<encoded .wsz or .wal URL>&name=<display name>`
- `?template=walkit-classic|walkit-modern|starter|drawer|minimal|blank-classic|blank-modern`
- `?mode=stage|paint|code|debug&file=<path>`

## License

GPL-3.0-or-later. See [LICENSE](LICENSE). Bundled font licenses are in `assets/fonts/`.
