# RustyFin desktop UI polish plan

Keep the number of titles on screen. Make the artwork the first thing the eye sees, the title the second and the technical strip the third. In the player, let the picture show through the space between controls and put contrast directly behind the things people need to read or click.

The working tree already has a 48 px custom navigation row, a 2 px active underline, black quality strips and a player dock at about 78% opacity. The changes below build on those implementations. The Browse and Discover sizing functions remain the reference for every viewport. [Current design](cinematic-theme.md) · [Navigation](../crates/desktop-ui/src/ui/screens/navigation.rs) · [Quality strip](../crates/desktop-ui/src/ui/screens/format_strip.rs) · [Theme](../crates/desktop-ui/src/ui/theme.rs)

## 1. Visual hierarchy, typography and technical badges

Use the application's Segoe UI family. The sizes below are logical pixels at a 16 px reference rem. Express type in `rems()`, geometry in `px()`, and let Windows display scaling handle physical pixels. An authored title logo keeps its intrinsic aspect ratio. The hero type scale applies to its text fallback.

| Role | Size / line height | Weight | Ink and use |
| --- | --- | --- | --- |
| Hero title | 40/44 compact, 48/52 regular, 56/60 wide | Semibold 600 | White. One primary title, with two lines available for long names. |
| Page or shelf heading | 24/28, secondary group 18/22 | Semibold 600 | White. Keep shelf headings on the existing baseline with their paging buttons. |
| Poster title | 14/17, 13/15 in the compact Browse wall | Semibold 600 | White. Use the full caption width. Keep the year or series run directly below. |
| Episode title / synopsis | 15/18 and 13/18 | Semibold 600 / regular 400 | White title, silver synopsis. The runtime aligns to the title baseline. |
| Hero synopsis / settings body | 16/22 and 14/20 | Regular 400 | Cool body text. Limit the hero synopsis to about 60 characters per line. |
| Secondary caption / inactive label | 12/16, 11/12 in the compact wall | Regular 400 / medium 500 | Metadata silver for facts, muted blue-gray for idle navigation. |
| Technical strip / clock | 11.5/14 and 14/18 | Semibold 600 / medium 500 | Near-white strip text. Use tabular numerals for time, bitrates and measurements. Keep codec and language names in the UI face. |

For aligned numbers, set `tnum` on a cached GPUI `Font` with `FontFeatures`. Consolas is a suitable fallback for numbers in File Info and the performance overlay. On the proposed solid card surface, white measures **18.1:1**, body **11.4:1**, metadata **7.0:1** and muted text **6.0:1** using the sRGB contrast formula. Verify over-art text on the composited pixels. Aim for at least 4.5:1 on small text and 3:1 on meaningful control outlines and focus cues. [Text contrast](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html) · [Non-text contrast](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html)

**One black strip, with meaning carried by words.** Use a dark translucent backing, a 1 px white edge at 10%, 5 px corners, 5 × 2 px internal padding and a 3 px semantic dot beside HDR, DV or Atmos. Resolution, codec, channels, bitrate and language stay neutral. The dot is decorative. A screen reader says “Dolby Vision” and “Dolby Atmos”. White Play, Resume and the active tab keep their prominence.

| Surface | Placement and overflow |
| --- | --- |
| Discover posters, Continue Watching and recommendations | Put the strip at the existing top-left inset and reserve space for the context target at right. Keep the progress line visible. Lead with resolution, range and video codec, then audio codec/layout, bitrate and other supplied flags. Wrap whole values within the strip. Long sets can continue in the caption on the same left edge. The artwork retains its dimensions. |
| Episode rows | Keep the compact video strip on the still. Let the full audio, subtitle and bitrate values flow alongside the episode information when the still is too narrow. Runtime stays with the title. The watched check gets a dark backing and an accessible “Watched” state. |
| Series, season and mixed-edition cards | Show shared values once. Print the alternatives inline when editions differ, for example `4K / 1080p` and `DV / SDR`. Where combinations matter, identify the edition or track on its own line. “Mixed formats” can still open source selection. A missing value on one file must never turn another file's attribute into a series-wide claim. |
| Technical specs and File Info | Use visible, wrapping Video, Audio and Subtitles groups with a label for each track. Keep exact bitrates, channel layouts, sample rates, flags, languages and stream properties as supplied. Preserve per-track association, including two tracks in the same language. Give a long list normal page scrolling. |

**Two implementation changes unlock this.** The current format summary stores three fields and returns only a single value per fully known field. Use the underlying source and track records for the richer presentation and the existing variation data for mixed sets. In series details, remove the path that replaces all but three track labels with a `+N` counter. Feed the same ordered label model to the div-based shelf and the canvas-based Browse poster. Cache shaped and wrapped labels by media/source identity, metadata revision, width, font and scale. This keeps every supplied value available at rest without repeat work on scroll. [Jellyfin formats](../src/jellyfin/formats.rs) · [Series specs](../crates/desktop-ui/src/ui/screens/series.rs) · [Browse poster painter](../crates/desktop-ui/src/ui/screens/catalog_poster.rs)

## 2. Motion and micro-interactions

| Interaction | Timing and curve | Behaviour |
| --- | --- | --- |
| Poster or episode focus | 140 ms in, 110 ms out, quintic ease-out | Grow the art face from 1.00 to 1.03 about its centre and lift it 2 px. Interpolate the 10% border to 25% and the shadow to black at 28%, y +4, blur 12. Keep the slot, caption and hit target fixed. On a wide episode row, scale the still and brighten the row edge. |
| Quick Play and More | Fade over the card transition | Keep the quality strip at full opacity. Reveal contextual controls on hover or keyboard/controller focus inside the card. Make the actions available as soon as the user enters the card. Give the active item local paint precedence within its clipped shelf. |
| Hero | 360 ms smoothstep crossfade, up to 0.8% artwork drift during a dwell | Keep the outgoing texture until its replacement has decoded. Paint the new image over the opaque old one and fade the new image in. Crossfade the scrim/palette in sync. Drift only while the hero is visible, with enough overscan to cover the edge. Change title, actions and accessible identity together. |
| Carousel indicator | 160 ms quintic selection with linear dwell progress | Use a 6 px dot growing into a 22 × 6 px active pill with a fill tied to the actual carousel clock. Pause both clocks on explicit pause, focus inside the hero, an open menu or a background window. The user's pause survives pointer exit. |
| Settings switches and segments | 120 ms knob slide and 160 ms selected plate | Keep text and click targets stationary. Retarget from the current position on rapid changes. Commit and announce the value on activation. |
| Customise Home reorder | 100 ms reveal, 80 ms exit | Reserve the current trailing action width. Show both arrows when the pointer or focus is in the row, throughout a drag and for the active reorder session. The name and switch keep their alignment. |
| Horizontal paging | Existing exponential decay, 43 ms time constant | Reuse `WheelMotion` for shelf arrows and remote paging. It covers about 95% of its distance in 129 ms, then settles at the edge. A reversed input takes effect on the next frame. Vertical wheel input over a shelf continues scrolling the page. |
| Player dock | 130 ms ease-out reveal with a 6 px lift, 180 ms fade after 2.6 s idle | Wake on intentional pointer, key or remote input. Pin during a drag, menu, drawer, keyboard exploration or an active accessibility interaction. Retire the dock's hit regions when its exit completes. Retain the accessible “Show playback controls” action. |

GPUI **0.2.2** exports `AnimationExt::with_animation()`. Use a stable card identity and change the transition ID only on an actual state change. Sample the current visual value when reversing. Animate a single face or plate within its existing slot. Stop requesting frames when transitions settle. Respect the Windows client-area animation setting. Under reduced motion, show focus and state immediately, use static hero art and provide manual carousel paging. [GPUI animation API](https://docs.rs/gpui/0.2.2/gpui/trait.AnimationExt.html) · [Current scrolling](../crates/desktop-ui/src/ui/scrolling.rs) · [Player visibility](../crates/desktop-ui/src/player/mod.rs)

## 3. Canvas painting, glass player controls and window chrome

**Hero into shelf.** Keep text, buttons and focus on normal GPUI elements. Paint the artwork, vignette and light as a small number of composited layers. For a Discover hero, use this stack from back to front.

1. Paint the full-bleed backdrop. Centre the composition using the existing artwork treatment. Retain the title logo or text fallback.
2. Bake a soft elliptical pool from the artwork palette. As a starting point use normalized radial distance/alpha stops of 0/18%, 0.45/9% and 1/0%, with radii about 55% of hero width and 70% of its height. Position the light towards the copy and fade its contribution across the focal subject. Preserve the stronger left-side scrim under the text.
3. Bake a bottom vignette into the same guarded mask. At 40%, 65%, 86% and 100% of hero height use base-surface alpha of 0%, 18%, 65% and 100%. Interpolate stops with smoothstep and combine the left and bottom scrims as `1 − (1 − left) × (1 − bottom)`. Match the terminal colour to the first shelf's background at their shared edge. In Discover, carry the artwork wash through Continue Watching, diminish it through TV and reach charcoal by Recently Added Movies. Use the existing shelf-order-aware wash calculation when shelves move or disappear. Series details end at the base behind Episodes.
4. Reuse the cached texture and fixed, physical-pixel dither. Bake new values on a palette or artwork change, then composite them in `canvas()` or draw the cached image as the existing hero does. Keep the one-texel guard band, quantize after interpolation and crossfade colours before adding stationary dither. Keep dither off posters, type and video. Inspect near-black skies at 100%, 125% and 150% scale for banding and a straight seam at the shelf edge. [Artwork glass and dither](../crates/desktop-ui/src/ui/glass.rs) · [Guarded hero mask](../crates/desktop-ui/src/ui/theme.rs) · [Discover wash](../crates/desktop-ui/src/ui/screens/discover.rs)

**Player dock.** Start at `rgba(15,16,22,0.42)` and allow 0.38–0.45 while tuning real video. Retain the 24 px side insets, 20 px bottom margin and 14 px radius. Use a 1 px perimeter at 10% white and a short 19% white top highlight inside the rounded ends. Leave the space between the transport and utility groups transparent enough to see movement through it.

| Dock area | Treatment |
| --- | --- |
| Time and seek | Elapsed at left, remaining at right, tabular white with local ink backing or the existing dark glyph outline. A 4 px rail becomes 6 px on hover, focus or drag inside a 32 px hit target. Paint unplayed track, measured buffered intervals, played fill, chapter ticks with dark outlines, then the 12 px thumb. Add a small halo only during interaction. |
| Preview | Paint a thin vertical hover mark. Float the measured time and current chapter in a small dark pill, clamped inside the rail at both ends. Reuse trickplay imagery when available. Seeking stays usable while imagery loads. The live thumb stays at playback time until the user commits. |
| Transport | Group Previous episode, Back 10, Play/Pause, Forward 10, Next episode in that order. Give each a 20 px glyph and a 36 px desktop target. Keep the existing 1.2 s episode-preview dwell on hover and extend it to keyboard/controller focus. |
| Utilities | Put mute and volume together, then captions/audio, Episodes, settings and fullscreen. Keep hit areas distinct. On narrow windows reuse the existing menu for secondary controls. Keep Play, timeline, captions and fullscreen directly reachable. |
| Legibility | On a white SDR frame, white glyphs on the 42% dock calculate to only **2.8:1**. A small `#080A10` backing at 42% around the clocks and pods takes that to **6.4:1**. Use that backing and the existing subtle glyph outline on bright moving footage. The empty middle can stay light. |

**Blur depends on which surface owns the picture.** On a GPUI-owned artwork or paused-preview image, reuse an 8–12 logical px downsampled blur of that image, clipped to the dock. During native video, GPUI paints controls above a separate video surface. A GPUI canvas can paint its own textures but has no live backdrop sampler for that surface. Ship the translucent material, inner highlight and local contrast backings on both playback paths. Evaluate regional Windows compositor blur only if the compositor can sample the actual video visual with its colour space intact. Gate it per backend on identical hidden/visible HDR behaviour, correct Dolby Vision output and sustained presentation cadence. Reuse the transparent playback root and keep native video out of GPUI texture uploads. [GPUI canvas](https://docs.rs/gpui/0.2.2/gpui/fn.canvas.html) · [Playback surface](../crates/desktop-ui/src/platform/windows/native.rs) · [Transparent root](../crates/desktop-ui/src/ui/theme.rs)

**One rail for paint and input.** Store the actual track endpoints during GPUI prepaint, in window coordinates. Let mouse, remote preview, chapter hit testing, resize and DPI changes share that measurement. A seekable VOD can supply the interval from its current position to the backend's reported buffered end. Multiple reported intervals can be painted separately if a backend exposes them. Clear stale ranges after seeks and source changes. For a live/non-seekable stream or unknown duration, disable seeking and keep transport available. The only time labels on the dock are elapsed, remaining and the intentional hover preview. [Existing timeline and accessible slider](../crates/desktop-ui/src/ui/screens/player_chrome.rs) · [mpv buffer reporting](../crates/desktop-ui/src/player/mpv.rs) · [Media Foundation buffer reporting](../crates/desktop-ui/src/platform/windows/native.rs)

**One Windows top bar.** Keep the existing transparent `TitlebarOptions` and use the current 48 px navigation height as the shared baseline. Lay out Waterline, destinations, flexible drag space, Search, utilities and the three caption targets from left to right. Keep the soft-outline caption controls flush to the top-right and the native resize edge at the top. Let Search expand inside its slot when space permits. Collapse destinations into the existing More menu before taking the last 44 px of drag space. Give the active destination a quiet selected fill plus its existing 2 px white underline. Use 36 px utility targets around 18–20 px glyphs. Retain the artwork tint and scroll-dependent opacity. Align Customise Home with the Discover heading on the page.

Continue using explicit `WindowControlArea::Drag/Min/Max/Close` regions. Interactive tabs, Search and menus own their own hits. Test drag, double-click maximize/restore, resize, Snap Layouts over Maximize, top-right Close and the playback-window variant. [RustyFin window setup](../src/main.rs) · [Caption hit regions](../crates/desktop-ui/src/ui/titlebar.rs) · [Windows title bar guidance](https://learn.microsoft.com/en-us/windows/apps/develop/title-bar)

## 4. Surface elevation and virtualization at the current density

| Surface | Treatment within its existing footprint |
| --- | --- |
| Discover | Keep 24 px side insets, 14 px shelf gaps, 12 px above the first row and 18 px between subsequent sections. Continue Watching targets 225 px, 16:9. Recently Added TV and Movies target 150 px, 2:3. Keep the current ±5 px fitting range and uncapped Discover calculation. Apply the frosted shelf treatment only to Continue Watching. |
| Browse and More like this | Preserve the Browse size preference, existing row-fit logic and 6 px catalogue gutter. Paint a quiet rest edge and the same quality strip used on Home. Keep ratings with their existing provider labels and affordances. |
| TV and movie details | Keep the 65% episodes / 3% gutter / 32% sidebar split and the existing narrow-window stack. Give episode surfaces a single dark plane, the cast/specs/details cards a 75% glass fill, and their top edges a faint highlight. Use one shared panel shadow. Reserve the moving shadow for the active still. Keep the 36 px glass Back control aligned across both detail views. |
| Settings and Customise Home | Retain the compact hub, playback groups, desktop two-column Customise view and narrow-width stack. Align titles and switches to common baselines. Give interactive rows a 4% white hover wash. Keep the drag handle, label and on/off switch steady. Show the reserved reorder controls on hover or focus. A single switch state and its spoken value are sufficient in a shelf row. |

For the Settings cards, use the existing 16 px radius and one shared shadow at y +6, blur 18. Let the section heading sit on the glass card and draw the highlight inside its top edge. An off switch has a light thumb at the leading end. An on switch has a dark thumb at the trailing end of a white track, so colour and position both convey the state. Right-align switches, chevrons and segmented selectors to the same inset across Playback, Video output, Playback buffer, Audio and Subtitles. The buffer label applies to both playback engines. [Settings components](../crates/desktop-ui/src/ui/screens/settings.rs) · [Customise Home](../crates/desktop-ui/src/ui/screens/home_settings.rs)

**Calculate density in logical pixels.** At 3840 physical pixels and 125% scaling the window is about 3072 logical pixels wide. With the live Discover formula and a full-width client, this gives 19 full poster slots of 145 px. At 150% it gives 15 slots of 154 px. At a 1440 logical-pixel client it gives eight at 145 px. Compare slot counts before and after the polish pass at the same client width and scale. [Discover fitting](../crates/desktop-ui/src/ui/screens/discover.rs) · [Catalogue geometry and size tests](../crates/desktop-ui/src/ui/screens.rs)

**Virtualize construction, preserve geometry.**

- Browse already virtualizes whole grid rows with `uniform_list` and paints static artwork and shaped captions in a canvas. Keep that fast path. Share label layout, colours and focus geometry with Discover. Ordinary rows retain a fixed extent at a given width and text scale. If unusually long metadata needs an additional caption line, use a measured extent for that exceptional row with `list`/`ListState`. Preserve the item and pixel offset across remeasurement. [Browse row virtualization](../crates/desktop-ui/src/ui/screens/catalog.rs) · [GPUI uniform list](https://docs.rs/gpui/0.2.2/gpui/fn.uniform_list.html) · [GPUI ListState](https://docs.rs/gpui/0.2.2/gpui/struct.ListState.html)
- Discover currently builds every card on each shelf. For long shelves use the horizontal `ScrollHandle`, a full-width logical content strip and only visible children plus two slots of overscan on either side. With stride `s = width + gap`, start at `max(0, floor(-offset.x / s) − 2)` and stop before `min(count, ceil((-offset.x + viewport_width) / s) + 2)`. The strip extent is `count × s − gap` for a nonempty shelf and zero when empty. Position each mounted slot at its original index. Keep the moving focus target mounted through handoff. Short shelves may render directly.
- Key scroll, focus and animation state by shelf, server, item and edition identity. Keep an outer row hit box stationary. Clip at the shelf viewport, allow art to lift inside its current gutter and paint the active face last locally. Keep context menus in their own popup layer. Scope subscriptions and thumbnail prefetch to the visible/overscan range. Reuse decoded images, disk cache and shaped text on Back. [Artwork cache](../crates/desktop-ui/src/ui/artwork.rs) · [Shelf scrolling](../crates/desktop-ui/src/ui/scrolling.rs)

## 5. Keyboard, mouse and media remote

Use a roving focus stop per collection and stable `FocusHandle`s for actionable controls. Keep the existing shelf-level handle and selected item on Discover. Add scoped `KeyContext` bindings at the shelf, settings form, menu and player boundaries. Route D-pad, keyboard and pointer activation through the same existing application actions. Use a 2 px near-white ring with a 1 px dark inner edge for keyboard/remote focus on changing artwork. Pointer hover gets the softer edge and lift. A selected tab or enabled switch keeps its persistent state when focus moves. [GPUI focus handle](https://docs.rs/gpui/0.2.2/gpui/struct.FocusHandle.html) · [GPUI key contexts](https://docs.rs/gpui/0.2.2/gpui/struct.KeyContext.html)

| Surface | Keyboard / remote | Mouse and restoration |
| --- | --- | --- |
| Navigation and shelves | Tab moves between regions. Left/Right moves by one item, Up/Down selects the closest visual column in the adjacent shelf. Enter/A invokes the item's existing primary action. Menu/Shift+F10 opens actions, Escape/B closes them. | Hover previews the controls. Clicking opens the item once. Back restores the same server/item, shelf offset and focus. When an item was removed, focus the next surviving neighbour and retain access to Undo. |
| Details and technical specs | Navigate season, episode and sidebar groups in reading order. Textual values are readable in Narrator browse mode. Focus actual source selectors, episode actions and scrollable regions. | Hovering a badge can expand an abbreviation. All values are already visible. Returning from an episode restores its row and season. |
| Settings and Customise Home | Use the existing painted-bounds navigation. Enter/A toggles once. Row focus reveals Up/Down buttons before moving into them. Announce the new position after a reorder, for example “Recently Added TV, 2 of 8”. Disable the impossible move at each end. | Drag and arrows perform the same reorder. Keep the row visible while dragging. After save, cancel or resize, restore the row by shelf ID and keep the settings profile intact. |
| Player and timeline | Space toggles playback outside a modal. Focus the seek slider to preview a position with Left/Right, confirm with Enter/A and cancel with Escape/B. Up reaches the neighbouring control group. Use the existing seek increment and repeat handling. | Pointer hover previews time/chapter. Drag previews continuously and commits once on release, including release outside the track. Clicking a transport icon returns shortcut ownership to playback. The dock remains visible while a menu or remote scrub owns focus. |

Reuse the Windows AccessKit bridge. Expose destinations as selected, headings with levels, switches with checked state, posters with title plus technical description, and the timeline as a slider with a value in seconds. Reveal routines must move the viewport before focusing a virtualized child. On a modal close, restore its invoking control. Announce user-initiated seek/reorder changes once and keep periodic clock, buffer, carousel and animation ticks out of the live region. Test Narrator, Windows reduced motion and high contrast in addition to mouse and D-pad. [Accessibility bridge](../crates/desktop-ui/src/ui/accessibility.rs) · [Settings focus and restoration](../crates/desktop-ui/src/ui/screens/settings_navigation.rs)

## 6. RustyFinTheme tokens and GPUI starter code

The companion module contains the complete palette, a wrapping technical strip, a reversible poster transition and a dock with a measured canvas scrubber. It is a reference module outside the application target. At integration, merge tokens into the existing theme and map the same values into `gpui_component::Theme`. [Compilable Rust starter](gpui_media_surfaces.rs) · [Current theme mapping](../crates/desktop-ui/src/ui/theme.rs)

| Token | Value | Purpose |
| --- | --- | --- |
| `BASE` | `#0B0D12` | Browsing canvas, final hero fade and ink on white CTAs |
| `AMBIENT_LOW / AMBIENT_HIGH / AMBIENT_INDIGO` | `#07090E / #121622 / #34395D` | Ambient endpoints and fallback glow |
| `SURFACE / RAISED / SELECTED` | `#13161F / #1D202B / #303646` | Rest, elevation and persistent selection |
| `PANEL / MENU` | `#13161FBF / #13161FEB` | 75% settings/metadata glass and 92% popup glass |
| `BADGE / BADGE_INK` | `#0B0E10D6 / #F4F7FB` | 84% black quality strip and legible text, about 11.5:1 over white artwork |
| `DOCK / INK_BACKING` | `#0F10166B / #080A106A` | 42% dock and local backing behind the clock, icons and rail |
| `EDGE / HOT_EDGE / SPECULAR` | `#FFFFFF1A / #FFFFFF40 / #FFFFFF30` | 10% resting edge, 25% hover edge and 19% top highlight |
| `HOVER / PRESS / SHADOW` | `#FFFFFF0A / #FFFFFF17 / #00000048` | 4% hover, 9% press and 28% elevation shadow |
| `PRIMARY / BODY / META / MUTED` | `#FFFFFF / #C4CEDC / #94A3B8 / #8895AA` | CTA/title, body, metadata and inactive labels |
| `FOCUS / FOCUS_INNER` | `#F2F6FF / #090A0FDA` | Two-tone focus outline over light or dark art |
| `HDR / DV / SPATIAL` | `#E9C686 / #CFB5FF / #85D5CD` | Warm HDR, lilac DV and sea-glass spatial-audio dots |
| `BRAND_RUST / BRAND_WATER` | `#D3653A / #59AA9D` | The existing Waterline identity |
| `TRACK / BUFFER / HALO` | `#FFFFFF28 / #FFFFFF40 / #FFFFFF2B` | Rail, measured buffer and engaged playhead halo |
| `ART_RADIUS / DOCK_RADIUS / DOCK_INSET / DOCK_BOTTOM` | `8 / 14 / 24 / 20 px` | Artwork shape and dock geometry |
| `THUMB / SEEK_HIT` | `12 / 32 px` | Playhead diameter and desktop scrub target height |

**A format strip.** Build the sequence from server data. This example shows the presentation order of a single illustrative source. A title with a different edition, bitrate or audio track supplies its own sequence.

```rust
fn sample_strip() -> Option<Div> {
    tech_strip([
        ("4K".into(), None),
        ("DV".into(), Some(RustyFinTheme::DV)),
        ("HEVC".into(), None),
        ("DD+ 5.1".into(), None),
        ("Atmos".into(), Some(RustyFinTheme::SPATIAL)),
        ("18.4 Mb/s".into(), None),
    ])
}
```

**A focusable poster.** The host keeps its registered button, current focus model and actions. Store `PosterMotion` by stable identity. The host invalidates on hover enter/exit and focus changes. The overlay builder receives a 0–1 reveal level for Play/More and paints its format strip at full opacity. Each caller supplies the existing card width and art ratio.

```rust
struct Tile {
    focus: FocusHandle,
    pointer_inside: bool,
    motion: PosterMotion,
    art: Arc<RenderImage>,
    slot: Size<Pixels>,
}

impl Tile {
    fn artwork(
        &mut self,
        button: Stateful<Div>,
        keyboard_mode: bool,
        animate: bool,
        overlays: impl Fn(f32) -> Div + 'static,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let button = button.on_hover(cx.listener(|tile, inside, _, cx| {
            tile.pointer_inside = *inside;
            cx.notify();
        }));
        let state = PosterState {
            focus: &self.focus,
            pointer_inside: self.pointer_inside,
            keyboard_selected: keyboard_mode && self.focus.contains_focused(w, cx),
            animate,
        };
        poster(button, state, &mut self.motion, self.slot, self.art.clone(), overlays)
    }
}
```

Inside `poster`, `.track_focus()` and `.hover()` belong to the stable hit target. `.with_animation()` drives only the absolute artwork face and its border, shadow and contextual controls. On Discover use the existing roving selection for `keyboard_selected`. In the Browse wall apply the same interpolation to the painter's art bounds for the active cell. An opacity-zero affordance should become interactive only after its row owns hover or focus.

**A player dock.** Pass the current transport and utility buttons into the glass shell. Wrap the resulting track with RustyFin's existing accessible slider in the player integration. The shared `SeekRail` belongs to the player view and supplies `fraction_at(event.position.x)` to its pointer handlers. The starter's `canvas()` measures the real track and hover pill in prepaint, then paints the ranges, ticks, thumb and preview using those bounds.

```rust
fn player_dock(
    rail: SeekRail,
    state: Rc<Timeline>,
    engaged: bool,
    clocks: (AnyElement, AnyElement),
    track_with_handlers: Stateful<Div>,
    transport: Div,
    utilities: Div,
) -> Div {
    let track = scrubber(track_with_handlers, rail, state, engaged);
    glass_dock(clocks, track, transport, utilities)
}
```

**Integration order and acceptance**

1. Land the shared tokens and lossless metadata presentation. Compare the same title in Discover, Browse, More like this and its detail page. Use a mixed-edition series, a film with multiple Atmos/DTS tracks and a title with missing metadata. Count the visible values against the input and check them with Narrator.
2. Apply the material and navigation changes, then motion and horizontal virtualization. On the second monitor compare the same windowed and maximized 4K library, Windows scale and poster-size preference. Check the card counts, stable neighbours during lift, page wheel over every shelf, focus restoration and zero repeat poster fetches on a warm Back through the 96-poster case.
3. Integrate the dock with mpv and Windows Media Foundation. Check windowed/fullscreen, SDR, HDR and native Dolby Vision with dark scenes, bright skies and subtitles. Test chapters, one or more reported buffer intervals, a seek that invalidates them, unavailable previews and both ends of the rail. Compare overlay visible/hidden on the same paused frame. Test mouse, keyboard, D-pad and Narrator including after auto-hide.
4. Measure a release build on the second monitor at its actual refresh rate. Record UI frame times, missed presents, GPU time and image uploads during a warm scroll, a focus transition and an idle screen. Target p95 UI frame time within **8.33 ms at 120 Hz** or **4.17 ms at 240 Hz**, and inspect p99 and missed-frame bursts alongside p95. Report decoder/video drops separately from UI refresh. These are acceptance targets for the implementation.

The starter and all three usage examples were type-checked against the project's GPUI 0.2.2. Four headless checks passed for duration bounds, chapter/clock selection, pointer mapping after resize and SDR contrast on white. Live 4K frame pacing, blur support and HDR presentation require the integrated player.


## Integrated spotlight and motion

The compact Browse preview measures 147–184 logical pixels on desktop and 115 in short windows. Its native 12 px backdrop blur sits under the cached art wash. A 48 × 16 diffuse sample carries the image colours across the entire preview, including for portrait-only titles. An alpha feather attached to the image edge and a five-stop scrim carry the image into the copy. The first three video fields form a single black strip across Browse, Discover and episode cards. Track details and bitrate belong in File Info.

| Surface | Response |
| --- | --- |
| Selected title | Crossfade decoded artwork over 200 ms with quintic easing. Reveal the title and metadata first, followed by the actions 28 ms later. |
| Posters and episodes | A critically damped spring lifts the art 2 px and scales it to 1.03. The label and pointer target keep their original bounds. Retargeting the spring preserves its velocity. |
| Discover | Crossfade ready backdrops over 360 ms with a 9 px directional slide. The subtle 1.6% drift follows the carousel clock and pauses with it. |
| Navigation and shelves | Spring the active indicator on and off. Precision horizontal input tracks the gesture. Stepped input and paging ease out using elapsed time. Vertical wheel input stays with the page. |
| Settings and player | Switches and section heights animate on interaction. The player dock rises 6 px and fades in over 150 ms, then fades over 180 ms when idle. |

Windows reduced motion applies the end state immediately. Playback owns its native video surface. GPUI paints and animates the controls above it.
