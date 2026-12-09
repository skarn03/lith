# Download Lith

| Windows | Mac · Apple Silicon (M1 or later) | Mac · Intel |
| --- | --- | --- |
| **[Download for Windows](https://github.com/skarn03/lith/releases/latest/download/Lith-Windows.exe)** | **[Download for Apple Silicon](https://github.com/skarn03/lith/releases/latest/download/Lith-Mac-AppleSilicon.dmg)** | **[Download for Intel Mac](https://github.com/skarn03/lith/releases/latest/download/Lith-Mac-Intel.dmg)** |

These links always download the latest release. Starting in 0.23.0 the installer opens the redesigned Rust editor with side-by-side Review. **Settings → Appearance → Open Classic editor** opens the original editor. Lith Studio reads the existing Classic library and saves its edits separately. [All downloads & release notes](https://github.com/skarn03/lith/releases/latest).

Windows includes in-app updates. Mac builds are experimental, ad-hoc signed and not Apple-notarized, with automatic release notifications and manual installation; macOS may block them. Windows has no publisher certificate and may show SmartScreen warnings. See [installation troubleshooting](INSTALLATION.md). Mac bundle/DMG integrity and native app launch are checked in CI; this does not guarantee Gatekeeper approval on downloaded copies.

# Lith · Liᵗʰ

<img src="docs/images/lith-logo.png" width="88" alt="Lith Li with superscript th logo">

**Privacy matters. Your photos belong to you.**

A free, open-source, offline photo editor for Windows and Mac. Create film-inspired, vintage and dreamy photographs without paying expensive subscriptions to big tech companies. No account required and no photo upload needed. Originals and edits stay on your computer; update checks contact GitHub.

![Current Lith workspace: photo, gallery, Looks, Develop, Nodes and Scopes](docs/images/ui-dark.jpg)

## A roomier Gallery · Settings together

Gallery opens wider with larger thumbnails, colorful controls and a compact search toolbar. Project selection and creation sit beside the Lith logo. **Settings** brings Project, Export, Keyboard, Workspace, Local AI search, and Updates & library into one tabbed window. The sparkle beside Gallery search opens the same AI settings directly, including Index gallery now. Existing custom workspace sizes are preserved.

![Compact Gallery with project controls beside the logo](docs/images/ui-gallery-settings.jpg)

![Unified settings in Soft white](docs/images/ui-settings-hub.jpg)

## Export while you edit · Search your gallery

Use **Add to queue** beside Export to keep a snapshot of a photo's edits without exporting or opening a settings dialog. Open **Queue** to review or remove entries, then **Export queue…** to choose project-specific format, sharpening and destination. Original resolution and 100% quality are the defaults; PNG is lossless. Auto-export of new additions is **off by default** and can be enabled explicitly. Exports run in the background, and existing filenames receive numbers. Queued edits are saved locally and restored after restart, with automatic export off.

**Gallery → Search photos** finds filenames or camera makes/models within the current project. Camera search uses available embedded metadata. Search starts automatically one second after typing stops, combining filename and camera matches with visual matches when AI is enabled. For scenes such as “rainy street” or “flowers”, explicitly download and enable the optional model (about 150 MB). There is no filter dropdown; direct text matches appear ahead of approximate visual matches. Indexing uses small original-image previews in a background worker, pauses between photos while you edit or export, and can be paused manually. Images and search text stay on your computer; the initial model download contacts Hugging Face. Search works offline after setup and returns approximate matches among indexed photos. [Model and dependency details](THIRD-PARTY-AI.md).

![Gallery search and export queue while editing](docs/images/ui-search-queue.jpg)

## User-made · Dream Bloom

Eight dreamy, cinebloom-style recipes by **skarn03**: **Moss & Mist, Midnight Halo, Sage Cinema, Velvet Bloom, Vivid Reverie, Luminous Drift, Dreamspill and Daylight Veil**. Find them under **Looks → filter icon → User-made · Dream Bloom**, with creator tags on their photo previews. Preview first, apply when ready, then blend their strength.

[See all eight examples and download the shareable look files →](community/dream-bloom/README.md)

![User-made looks, creator tags and colorful node controls](docs/images/ui-user-made.jpg)

Node actions now have colored icons, clearer buttons and explicit Editing / Enabled / Disabled states. Reset, Focus, Undo/Redo and keyboard shortcut settings share the same visual treatment. Shortcut hints follow your custom key assignments.

## Light Studies · More effect recipes

Twelve additional recipes by **Lith Studio**, separate from skarn03’s Dream Bloom collection: Pearl Mist, Amber Afterglow, Blue Velvet, Prism Whisper, Neon Echo, Passing Hours, Rain on Glass, Rose Paper, Silver Lantern, Lantern Bokeh, Windowlight and Wide Awake.

Open **Looks → filter icon → User-made · Light Studies**. Each uses existing effects, with preview-before-apply and adjustable strength. [Browse sample exports and download the recipes →](community/light-studies/README.md)

## Creative light, motion and lens effects

Open **Effects → Creative**. Each tool has its own collapsible card, strength control and reset. Changes belong to the selected node and support undo, copies, batch sync and saved/shared looks.

- **Shutter drag:** directional motion trails with a movable, softly protected sharp area.
- **Bokeh painter:** paint round or hexagonal light discs directly onto the photograph; adjust color, size and soft edges.
- **Fisheye lens:** bend the scene around a movable lens center.
- **Color bleeding:** spread color into neighboring edges while retaining brightness detail.
- **Darkroom light leaks:** place a colored, elongated wash of light with angle and spread controls.
- **Artificial light placement:** click to add soft pools of colored light. This is an artistic overlay, without depth estimation or physical shadows.

![Creative tools in Lith, with bokeh placed on the photograph and preview status beside the zoom controls](docs/images/ui-creative.jpg)

These examples were exported by Lith from the same [original sample](docs/images/sample-town.jpg), with each effect applied separately:

| Shutter drag | Fisheye lens |
| --- | --- |
| ![Directional shutter trails with a protected sharp area](docs/images/creative-shutter.jpg) | ![Fisheye lens distortion](docs/images/creative-fisheye.jpg) |
| **Color bleeding** | **Darkroom light leak** |
| ![Soft color bleeding around edges](docs/images/creative-bleeding.jpg) | ![Warm light fog entering the left edge](docs/images/creative-leaks.jpg) |
| **Painted bokeh** | **Artificial light placement** |
| ![Manually placed bokeh discs](docs/images/creative-bokeh.jpg) | ![A soft warm light placed on the left](docs/images/creative-lighting.jpg) |

The indicator beside the zoom controls distinguishes **Quick preview · refining**, **fit-quality preview**, **full-resolution preview** and **100% visible-area detail**. Preview size never reduces export resolution. These creative effects run in background workers and use whole-image rendering rather than the tiled path; complex stacks and large exports take longer.

## Cinematic captions

Choose from **16 included font families**, from Cinzel and Cormorant Garamond to Bebas Neue, Montserrat, Courier Prime and Caveat. **Text → Browse cinematic fonts** offers searchable typeface previews, alongside eight additional caption styles for film titles, diary notes and understated subtitles. Included fonts work offline and use the same files in preview and export; existing system fonts remain available. See [font credits and licenses](THIRD-PARTY-FONTS.md).

![Searchable cinematic font previews and a caption applied to the photo](docs/images/ui-cinematic-fonts.jpg)

## From the export folder

[Browse the complete new gallery →](docs/gallery/README.md) — 13 photographs selected without identifiable facial detail, plus two historical app screenshots. Public copies are resized and stripped of location/camera metadata.

| Lamplight | After the rain | City lights |
| --- | --- | --- |
| ![Warm lamplight](docs/gallery/export-007.jpg) | ![Rainy town square](docs/gallery/export-052.jpg) | ![Night traffic and light trails](docs/gallery/export-059.jpg) |

## Your workspace, your way

Drag a panel by its icon, title or move handle in **Customize workspace**. Drop onto another title to group panels as tabs—the highlighted target shows where it will land. Arrange panels side by side or vertically, detach individual Develop sections, resize dividers, and save your layout automatically. Reset restores the default workspace.

| Drag with a visible drop target | Switch between grouped panels |
| --- | --- |
| ![Dragging Looks onto Develop with Drop to group as tabs feedback](docs/images/ui-drag-drop.jpg) | ![Looks and Develop sharing a tabbed workspace](docs/images/ui-tabbed.jpg) |

## Three appearances

Colorful tool icons stay readable across Dark gray, Soft gray and the warmer, lower-brightness Soft white theme.

| Soft gray | Soft white |
| --- | --- |
| ![Soft gray workspace](docs/images/ui-gray.jpg) | ![Warm soft white workspace](docs/images/ui-white.jpg) |

## Keep your favorite looks close

Click the **heart** on any look to save it as a favorite. The filled pink heart marks saved looks; the **Favorites** button filters the list while respecting your category and search. Favorites stay on this device across projects and restarts. Starring never previews or applies a look.

![Heart favorites and the Favorites filter](docs/images/ui-look-favorites.jpg)

## Explore a look before committing

See looks on your own photo in the sidebar. Click or use arrow keys to preview; **Apply look** beside the photo commits the result. Cancel keeps your edits. Adjust preview strength, layer applied looks, save custom recipes, and import/export `.lithlook` files with descriptions and creator credits. Only applied looks are saved and exported.

![Look preview with strength, Apply look and Cancel controls](docs/images/ui-look-preview.jpg)

## Develop tools, clearly organized

| Tools | What you can do |
| --- | --- |
| **Light** | Exposure, contrast, highlights, shadows, tone curves and highlight compression. |
| **Color** | White balance, individual color mixing, shadow/midtone/highlight/global grading wheels, CMY darkroom printing and paper toning. |
| **Detail** | Clarity, texture, sharpening and grain controls. |
| **Effects** | Diffusion/mist, bloom with threshold gate, layered halation, anamorphic flares, dynamic matte shadows, prism/glass reflections, double exposure, shutter drag, painted bokeh, fisheye, color bleeding, light leaks and placed lights. |
| **Masks** | Brush, gradient, radial and color-range selections; add, subtract, intersect and make inverted copies. |
| **Frame** | Crop, straighten, rotate, social ratios and white borders. |
| **Text** | Cinematic captions with font, placement and styling controls. |

| Color grading | Dreamy optical effects |
| --- | --- |
| ![Color grading tools](docs/images/ui-grading.jpg) | ![Diffusion and optical effects with edited image](docs/images/ui-effects.jpg) |

| Local masks | Crop and frame |
| --- | --- |
| ![Active radial mask controls](docs/images/ui-masks.jpg) | ![Framing tools](docs/images/ui-frame.jpg) |

![Text tools in the current workspace](docs/images/ui-text.jpg)

## See the difference

The wipe below compares an imported sample with **additional warmth, fade, diffusion, bloom and halation applied in Lith**. The source is already an exported photograph; this is a demonstration of the additional edits, not a claim about its original camera RAW appearance.

![Actual before/after wipe of additional optical edits](docs/images/ui-before-after.jpg)

## Nodes and scopes

Start with one node and keep all your edits there, or add nodes for separate stages. Label, enable/disable, remove and blend nodes; copy or move selected Develop sections without replacing unrelated crop, masks or text. **Ctrl/Command+2** selects node 2 or creates the next node.

The compact Scopes panel beside Nodes switches between **RGB histogram, luminance histogram, luma waveform and RGB parade**. Scopes analyze the displayed preview after it settles; they are not RAW sensor measurements.

![Two nodes and RGB parade scopes](docs/images/ui-nodes-scopes.jpg)

## Library, output and performance

- **Projects and favorites:** separate photo libraries and project export settings; ratings and configurable keyboard shortcuts.
- **Virtual copies:** multiple edits of one original, grouped under the photo thumbnail.
- **Batch sync and export:** select photos, copy chosen settings, and export with progress and cancellation.
- **Second display:** full-resolution viewing on another monitor with Fit/100% modes.
- **JPEG and supported RAW:** non-destructive parameters, preserved originals, developed 16-bit RAW detail and 16-bit PNG export in high-precision mode.
- **Responsive previews:** compatible operations use WebGPU; workers handle background processing. Fast previews refine after interaction; HQ and 100% zoom expose more source detail. Hardware and edit stacks affect performance.
- **Finishing:** before/after views, screen/print export sharpening and Ctrl/Command+S quick-save to the chosen folder.
- **Updates:** automatic prompts; Windows can download in-app, while experimental Mac builds provide a download link.

[Full user guide](LITH-GUIDE.md) · [Installation help](INSTALLATION.md) · [Release notes](RELEASE-NOTES.md)

## Made with Lith · 22 edits from the creator’s projects

These are real exported edits, resized for this gallery with embedded metadata removed. They illustrate finished looks, rather than before/after comparisons.

| Forest | Street | Night |
| --- | --- | --- |
| ![Forest walk](docs/images/sample-forest.jpg) | ![Street scene](docs/images/sample-street.jpg) | ![Night scene](docs/images/sample-night.jpg) |

| Town | Green | City lights |
| --- | --- | --- |
| ![Town scene](docs/images/sample-town.jpg) | ![Green architectural scene](docs/images/sample-green.jpg) | ![City lights](docs/images/sample-city-lights.jpg) |

| Lamplight | Quiet alley | Monochrome street |
| --- | --- | --- |
| ![Lamplight](docs/images/sample-lamplight.jpg) | ![Quiet alley](docs/images/sample-alley.jpg) | ![Monochrome street](docs/images/sample-monochrome.jpg) |

| Café window | Soft sunlight | Evening glow |
| --- | --- | --- |
| ![Café window](docs/images/sample-cafe.jpg) | ![Soft sunlight](docs/images/sample-sunlight.jpg) | ![Evening glow](docs/images/sample-evening.jpg) |

| Dreamy haze | Flowers and foliage | Golden street |
| --- | --- | --- |
| ![Dreamy haze](docs/images/sample-haze.jpg) | ![Flowers and foliage](docs/images/sample-flowers.jpg) | ![Golden street](docs/images/sample-golden-street.jpg) |

### More recent exports

| Street reflections | Motion study | Warm lamplight |
| --- | --- | --- |
| ![Layered street reflections](docs/images/export-street-reflections.jpg) | ![Motion study](docs/images/export-motion-study.jpg) | ![Warm lamplight](docs/images/export-warm-lamplight.jpg) |

| Lamplight portrait | Sunlit architecture | Garden light |
| --- | --- | --- |
| ![Lamplight portrait](docs/images/export-lamplight-portrait.jpg) | ![Sunlit architecture](docs/images/export-sunlit-architecture.jpg) | ![Garden light](docs/images/export-garden-light.jpg) |

![Rainy night export](docs/images/export-rainy-night.jpg)

## Image quality and processing

New imports use **High precision · 32-bit** processing. Supported RAW files retain their developed 16-bit source detail; high-precision PNG exports are 16-bit. Existing photos keep **Original rendering · 8-bit** to preserve their appearance; change Quality beside the photo name to opt in.

WebGPU accelerates compatible color, curves, grading, diffusion, glow, halation, detail, grain and mask adjustments. Fast previews appear during adjustments and refine automatically afterward. **HQ** requests a full-resolution settled preview; **100% zoom** shows native source detail. Mask shapes and fallback effects run in workers. Availability and speed depend on the GPU and edit stack.

Virtual copies are grouped under one photo with larger hover previews. Ctrl/Command-click Develop tabs to select several, then copy or move only those sections. **Ctrl/Command+C / V** copies selected tabs or the clicked node. **New mask → Inverted copy of active mask** creates an independent opposite selection. **Ctrl/Command+D** enables/disables a node; **Ctrl/Command+Backspace** removes it (one node is always retained).

## A smoother editing workflow

Keep separate projects with their own export settings and destination folders. Create virtual copies without duplicating originals, copy edits between photos, and export with separate Screen or Print sharpening. Preview caching and background rendering improve switching and interactive edits; final previews refine after you stop dragging.

**Ctrl/Command+S** saves an edited copy at original resolution and 100% JPEG quality to your chosen folder. Repeated saves use numbered filenames. **Ctrl/Command+F** opens the full-photo view. **Ctrl/Command+1–9** selects a node, adding one next node when the requested slot is missing. **1–7** selects a Develop section. Press **?** or the keyboard icon to customize shortcuts.

![Customizable keyboard shortcuts](docs/images/keyboard-settings.jpg)

## Getting started

1. Download the installer for your computer above and install Lith.
2. Create a project and import your photos.
3. Choose a look or develop your own edit. Originals remain unchanged.
4. Choose an export destination in project settings, then save an edited copy.

For existing portable libraries, close the old app and use **Updates → Import existing library** in an empty installed library. Keep a backup until you verify the import. Installed libraries live outside the application folder, so app updates preserve your work.

Lith works offline. Update checks contact GitHub; your photo library is not uploaded. Only the selected example exports on this page have been published.

## Current limits

Camera RAW support uses LibRaw and depends on the camera model and compression (currently up to 150 MB / 60 megapixels). **Light → RAW Develop** adds As Shot, Auto, custom warmth/tint, a neutral-point picker, RAW exposure and highlight reconstruction. Choose Wide-gamut RAW development, then Develop RAW; previous development stays available for compatibility. Originals remain untouched.

Wide-gamut RAW uses a 16-bit linear Rec.2020 cache, converted to extended sRGB float32 for the existing creative effects; optical blurs on this path operate in linear light. This is **not an entirely scene-linear workflow**. Custom camera profiles, lens profiles and print soft-proofing are not included. PNG exports in high-precision mode are 16-bit with an sRGB tag; JPEG/WebP exports carry an sRGB ICC profile and remain 8-bit, as does the normal display. Mask coverage, text rasterization and the flare intermediate remain 8-bit.

Compatible large renders use tiles, and compatible PNG exports stream strips to reduce working-buffer allocations. Complex spatial effects, transformed/resized browser sources and large-radius stacks fall back to the whole-image renderer to preserve appearance. RAW decoding itself still loads the complete source; this is not a universal low-memory guarantee. RAW development controls were validated with a synthetic DNG; camera-specific behavior still needs broader real-camera testing. Film looks are artistic interpretations. Nodes form a serial chain. AI masking and healing are not included.

Read the [full user guide](LITH-GUIDE.md), [release notes](RELEASE-NOTES.md), and [RAW third-party notices](THIRD-PARTY-RAW.md).

## Development

```sh
npm ci
npm start
npm test
```

Build installers with `npm run dist:win` on Windows or `npm run dist:mac` on macOS. See the [publishing guide](RELEASING.md). The renderer is isolated from Node.js; native file operations use a narrow preload bridge.
