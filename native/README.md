# Lith Native

The Rust desktop editor runs with egui and OpenGL. The main installers use Lith’s existing Electron launch and update service and include the Classic editor. The standalone editor uses Node and LibRaw WASM for camera RAW files.

Build from this directory with `cargo build --release --locked`. Run `target/release/lith-native.exe` on Windows. The native build and Electron release can be used side by side.

Import camera RAW, JPEG, PNG, WebP, TIFF, BMP, or GIF from the toolbar or drop photos onto the window. The toolbar switches projects, the left sidebar browses photos, and the right sidebar groups Develop and Looks. Use `1`–`7` for tools and `Ctrl` + `1`–`7` for phases. Click a look to audition it, then use Apply look beside the image. Use Ctrl or Space with the wheel to zoom, and drag while zoomed to pan.

On startup Lith Studio checks the installed Lith library. Open Lith library accepts another library’s `catalog.json`. It reads original image paths and translates supported edit parameters from catalog phases and looks. Studio edits go into their own local settings. A catalog containing unsupported features can produce a different render. Use Classic for finished work that depends on exact legacy RAW, mask and curve behavior, grading wheels, text, and export compatibility.

Preview work runs off the UI thread. The viewer, comparison worker and export queue share a memory cache bounded to 384 MiB and 32 entries. Cache keys include the file revision and RAW settings. For full RAW development, a separate local disk cache retains up to 2 GiB of lossless 16-bit decoded images across sessions.

The viewer opens with a quick preview, then renders more detail based on the canvas size, display scaling and zoom. Max Detail allows zoomed previews up to the graphics driver's texture limit or 8192 pixels, whichever is lower. Sliders use a 720-pixel preview during interaction. New requests cancel older work between pixel blocks, and the last visible frame stays in place during refinement. The preview readout measures request to texture update.

Native masks support brush, gradient, radial and color range, with local adjustments and add, subtract and intersect components. Mask drawing temporarily shows the full, unrotated image, and leaving Masks restores the frame. The overlay shows the drawn shapes; color range supports choosing a swatch. Native Effects is grouped into Optics, Film, Creative, Blend and Finish. Bokeh and artificial light currently use one photo placement per phase, and double exposure references a local source file. Legacy masks, curves and effects can render differently from the Electron editor. The first phase's optical cache and the preceding phase cache are limited to preview-sized images.

Exports render from the full-resolution original with the same CPU float engine. The queue overlaps one upcoming decode with the current export, and reports total decode, render, encode and write time. JPEG and 16-bit PNG are supported. The queue currently accepts images up to 100 megapixels. OpenGL displays the result; GPU image processing is pending.

**Develop → Color → Grading** gives each Phase color wheels and luminance controls for shadows, midtones, highlights, and global color. **HSL Mixer** adjusts hue, saturation, and luminance independently across eight color bands. Both tools work in previews and exports and can be saved in looks or copied using Color batch sync.

Develop → Frame includes preview zoom, free crop with draggable edges and corners, and centered aspect ratios. The free crop is applied at source resolution on export. Scroll over the Batch filmstrip to move horizontally.
