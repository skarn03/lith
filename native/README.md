# Lith Native

The Rust desktop editor runs with egui and OpenGL. The main installers use Lith’s existing Electron launch and update service and include the Classic editor. The standalone editor uses Node and LibRaw WASM for camera RAW files.

Build from this directory with `cargo build --release --locked`. Run `target/release/lith-native.exe` on Windows. The native build and Electron release can be used side by side.

Import camera RAW, JPEG, PNG, WebP, TIFF, BMP, or GIF from the toolbar or drop photos onto the window. The toolbar switches projects, the left sidebar browses photos, and the right sidebar groups Develop and Looks. Use `1`–`7` for tools and `Ctrl` + `1`–`7` for phases. Click a look to audition it, then use Apply look beside the image. Use Ctrl or Space with the wheel to zoom, and drag while zoomed to pan.

On startup Lith Studio checks the installed Lith library. Open Lith library accepts another library’s `catalog.json`. It reads original image paths and translates supported edit parameters from catalog phases and looks. Studio edits go into their own local settings. A catalog containing unsupported features can produce a different render. Use Classic for finished work that depends on exact legacy RAW, mask and curve behavior, grading wheels, text, and export compatibility.

Preview work runs off the UI thread using cached decoded images, separate interactive and refined previews, and a latest-request slot. Max detail renders from the full source after interaction when it fits the preview texture limit (8192 px or the graphics driver's limit, whichever is lower). The preview keeps the previous frame visible and reuses its texture. The preview readout measures request to texture update, excluding actual screen presentation.

Native masks support brush, gradient, radial and color range, with local adjustments and add, subtract and intersect components. Mask drawing currently uses the uncropped, unrotated canvas. The overlay shows the drawn shapes; color range supports choosing a swatch. Native Effects is grouped into Optics, Film, Creative, Blend and Finish. Bokeh and artificial light currently use one photo placement per phase, and double exposure references a local source file. Legacy masks, curves and effects can render differently from the Electron editor. The first phase's optical cache and the preceding phase cache are limited to preview-sized images.

Exports render from the full-resolution original with the same CPU float engine. The queue overlaps one upcoming decode with the current export, and reports total decode, render, encode and write time. JPEG and 16-bit PNG are supported. The queue currently accepts images up to 100 megapixels. OpenGL displays the result; GPU image processing is pending.

**Develop → Color → Grading** gives each Phase color wheels and luminance controls for shadows, midtones, highlights, and global color. **HSL Mixer** adjusts hue, saturation, and luminance independently across eight color bands. Both tools work in previews and exports and can be saved in looks or copied using Color batch sync.
