Vendored from iced_webview_v2 0.1.12 (Apache-2.0), https://github.com/franzos/iced_webview_v2.

Depends on `cef` 158 instead of upstream's 145. CEF 158's build script uses
download-cef 3.0.1, which can read the CEF CDN's index now that it is over
10 MiB; older releases fail to build. The engine compiled unchanged, and
`map_render_probe` (with and without `--concurrent`) passed on Wayland.

`PageType::Html` pages are served from memory at
`https://webview.invalid/page/<n>` through a CEF scheme handler instead of a
data: URL. A data: document has an opaque ("null") origin, and Mapbox GL JS
3.27 and later never finish loading a map there (tiles download, but the style
never loads and no error is raised). The reserved .invalid domain never
resolves, so nothing reaches the network; responses are `no-store`, and each
view's page is dropped when it navigates away or closes.

Local changes: keep GPU/WebGL enabled for Mapbox GL JS; locate installed CEF resources beside the executable or via TIMEPARAGON_CEF_DIR.
Use the parent app’s Wayland-only Iced configuration while enabling the shader renderer. Declare unpublished backend cfg names for check-cfg.
Input fixes: focus Chromium on click; send composed CHAR events for text entry; preserve held mouse-button flags for map panning and forward releases outside the widget.
Wheel events use the actual pointer position so zoom stays anchored under the pointer.

Rendering fixes: retain Chromium's BGRA pixels and upload directly to matching
BGRA GPU textures; convert only the CPU image fallback to RGBA. Build the
webview with opt-level 3 in dev and release. CEF 145 on Wayland ignored the
requested OSR device scale in a live probe. Render the surface in physical
pixels at native DSF 1 and apply matching Chromium page zoom for CSS layout,
text and Mapbox canvas density. Scale pointer coordinates to match. Screen
rectangles now describe the full surface. See examples/map_render_probe.rs for
checks at 1x, 1.25x and 2x, including pointer alignment and actual painted frames.

Give each engine a private temporary root_cache_path, retained until CEF
shutdown, so Chromium's process singleton does not redirect map startup to a
different TimeParagon process. Startup errors no longer assume missing resources.
Run `cargo run --example map_render_probe -- --concurrent` to check overlapping
CEF lifetimes, including rendering on the dock task editor's worker thread.
