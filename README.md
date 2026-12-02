# Baseplate Renderer

A minimal application built around the **Rustudio renderer on WGPU's Vulkan backend**. It contains only the renderer and a single Roblox Baseplate scene—no editor panels, Luau runtime, gameplay systems, or unrelated Studio features.

## Renderer

The renderer and shared math/document code are pinned to the official Rustudio **v0.8.0** source commit:

- [rustudio-render](https://github.com/rustudio-org/rustudio/tree/5dae9c38977a2a37a2cf7f654bb83f4c6f8fb633/crates/rustudio-render)
- [rustudio-core](https://github.com/rustudio-org/rustudio/tree/5dae9c38977a2a37a2cf7f654bb83f4c6f8fb633/crates/rustudio-core)

The upstream renderer workspace is pinned as a Git submodule at Rustudio v0.8.0, including the exact local patches for `egui`, `egui-wgpu`, `epaint`, and `rbx_dom_weak`. The patched `egui-wgpu` is required because the renderer uses Rustudio's `prewarm` texture pool. The app requests `wgpu::Backends::VULKAN` explicitly; it does not silently switch to OpenGL. At startup it logs the selected Vulkan adapter name, device type, and driver. The actual renderer supplies material and texture sampling, lighting, sun shadows, sky, atmosphere, post-processing, water/cloud passes, and GPU capability handling.

## Baseplate scene

The scene follows Rustudio's measured default Baseplate template:

- Part size: **2048 × 16 × 2048 studs**
- Center: **(0, −8, 0)** — top surface at Y = 0
- Default baseplate color: **RGB (91, 91, 91)**
- Default SpawnLocation pad: **12 × 1 × 12 studs**, centered at **(0, 0.5, 0)**, with a procedural top marker
- Procedural, tiled stud texture; no Roblox asset download is required
- Subtle 32-stud guide grid with stronger 256-stud divisions

## Camera

Drag to orbit, mouse-wheel to zoom, and middle/right-button drag to pan on desktop. Touch-drag orbits on Android.

## Android APK

The Actions workflow checks out the pinned Rustudio submodule and builds a signed **arm64-v8a APK** on every push to `main`. The APK is uploaded as the artifact `baseplate-renderer-arm64` (Actions → latest run → Artifacts). You can also start a build manually from the Actions tab.

## Desktop

```sh
cargo run --release
```

## License and attribution

This application is GPL-3.0-or-later. It links to the Rustudio renderer and core, also GPL-3.0-or-later. The upstream project retains its copyright and license notices; see [Rustudio](https://github.com/rustudio-org/rustudio) and the included [LICENSE](LICENSE).
