# Design System

SecretVault uses a **cosmic violet** visual language designed for a calm, private, phone-only second brain: near-black indigo surfaces, layered violet radial glows, static star dust, glassy tinted cards with thin violet borders, large ~22–26 dp corner radii, pill buttons and chips, strong Outfit typography and colorful rounded icon tiles. Screens are intentionally minimalist and scannable — typography, whitespace, icon actions and compact metadata rows are preferred over extra cards, labels and duplicate buttons. Original Compose Canvas illustrations replace stock art, and layouts adapt to narrow/wide screens, orientation and large system font scales.

The visual direction was built against the project's dark-violet reference. Earlier interaction/composition principles from Magic UI, Motion, shadcn/ui and UI/UX Pro Max remain recorded in [ATTRIBUTIONS.md](ATTRIBUTIONS.md); no upstream runtime code, React, Tailwind or CSS bundle was added.

## Truthfulness rules

UI copy and visuals must reflect what the local Rust core actually does:

- No fake cloud sync, fake upload/download progress, fake quotas, invented storage totals or placeholder percentages.
- Counts, folder totals, project counts, graph data, audit entries, storage bytes, storage ring segments and progress bars come from real Rust responses only (`dashboard`, `folders.list`, `documents.list`, `storage.stats`, `graph`, `audit.list`, …).
- Synchronization is labelled **manual, local, encrypted**; there is no automatic cloud sync or remote gateway.
- Storage shows measured app-private bytes (SQLite + attachments) and real temp-cache size. The `StorageRing` is proportional to measured bytes, never a quota gauge.
- Locked/encrypted, offline and free claims are worded as capabilities, not performance guarantees.
- Graph UI copy distinguishes **Project graph** (isolated to one project) from the explicitly optional **Global graph** overview. No project graph mixes other projects' memories.

## Tokens (`android/app/src/main/java/com/secretvault/app/ui/Theme.kt`)

- **Brand/accent:** `Violet` `#8B5CF6`, `VioletBright` `#C4A7FF`, `VioletDeep` `#5B2BD9`, `VioletPink` `#C084FC`.
- **Semantic:** `Mint` `#4ADEA0` (success/active), `Amber` `#F7B955` (warning/local transfer), `Rose` `#FB7185` (danger), `Cyan` `#5AD8F5` (info/documents/project graph), `Gold` `#F8C45B`.
- **Dark surfaces:** `Ink` `#07050E` background, `InkSurface` `#0D091A`, `InkCard` `#151026`, `InkCardHigh` `#1D1536`, `InkOutline` `#3C2A66`, `InkOutlineSoft` `#281D47`, `InkText` `#F7F3FF`, `InkMuted` `#A79BC7`.
- **Folder/icon tiles:** `TileOrange`, `TileBlue`, `TileYellow`, `TileCyan`, `TileMint`, `TilePurple`, `TilePink`, `TileIndigo`, plus `SvPalette.folderTones`/`allTones`.
- **Gradients (`SvGradients`):** violet primary/pink-violet/hero/card/dark-blue and mint/cyan/amber/rose action gradients. The central Capture FAB uses `primaryDiagonal` with a violet shadow.
- **Light theme:** complete light palette is available via **Account settings → Appearance** (Dark default, Light, System).
- **Spacing (`SvSpacing`):** 4 dp base grid — xxs 2, xs 4, sm 8, md 12, lg 16, xl 20, xxl 28.
- **Radius (`SvRadius`):** fully rounded pills/chips `50 dp`, tile `15 dp`, control `18 dp`, card `22 dp`, pane `26 dp`, sheet `30 dp`.
- **Typography (`Outfit`):** bundled static instances Regular/Medium/SemiBold/Bold/ExtraBold. Display 32–38 sp, headline 22–26 sp, titles 14–19 sp, body 12–15 sp, labels 10.5–14 sp. Material typography is mapped to Outfit. The app respects Android's system font scale and multiplies it by a clamped large-text factor (`0.85..2.4`) in `MainActivity.kt`; **Account settings → Large text** toggles the extra multiplier rather than using a fixed 1.22 scale.
- **Settings (`AppSettings`):** theme mode, haptics, large text and reduce motion, persisted in `secretvault_settings` and provided through `LocalAppSettings`. App sound effects were removed; visual feedback and optional haptics remain.

## Launcher icon

The launcher icon is one original minimalist identity: a three-facet violet gem with an ink keyhole. Every launcher layer, the notification small icon, the in-app `ic_sv_gem` symbol and the Canvas `GemLogo` use the same gem geometry and violet palette.

- `res/drawable/ic_launcher_background.xml`: violet-to-near-black gradient (`#22124D → #120A2B → #07050E`), `colors.xml` background `#0A0616`.
- `res/drawable/ic_launcher_foreground.xml`: three-facet gem faces with keyhole inside the adaptive safe zone.
- `res/drawable/ic_launcher_monochrome.xml`: single-colour gem/keyhole silhouette for Android 13+ themed icons.
- `res/drawable/ic_stat_vault.xml` and `res/drawable/ic_sv_gem.xml`: matching notification and in-app vector marks.
- `res/mipmap-anydpi-v26/ic_launcher.xml` + `ic_launcher_round.xml`, and `res/mipmap-anydpi-v33/` adaptive/round variants with `<monochrome>`; manifest declares `android:roundIcon="@mipmap/ic_launcher_round"`.
- No launcher preview bitmap or legacy icon variation is stored in the repository.


## Icons & illustrations

- **Icons (`ui/SvIcons.kt`):** 101 project vector drawables `res/drawable/ic_sv_*.xml` generated from **Material Symbols Rounded** SVGs (Apache-2.0, Google). All UI icons go through `SvIcons` + `SvIcon`; Material Icons Core is no longer a dependency. See [ATTRIBUTIONS.md](ATTRIBUTIONS.md).
- **Original Canvas illustrations (`ui/Illustrations.kt`):** unified `GemLogo`, gradient `SecretVaultWordmark`, `AuroraMountains` (onboarding/documents), `RocketHero` (projects/project details), `ShieldIllustration` (security/permissions), `LocalTransferIllustration` (synchronization), `StorageRing` + `RingLegend` (real byte-proportion storage ring), `BrandPromiseStrip` and `HeroGlow`. `CrownIllustration` remains as an unused legacy drawable.
- Illustrations are drawn at runtime with Compose Canvas/gradients, so no bitmap assets or external art are shipped.

## Components (`ui/Components.kt`)

- **Surfaces:** `GradientBackground` (cosmic radial glows + static star field), `GlassCard` (tinted gradient card with optional accent border, press feedback and click), `GradientPillSurface`, `IconTile`, `HeroGlow`.
- **Navigation/scaffold:** `SvScaffold` with status-bar-safe top title, optional back button, subtitle and glass action buttons. The bottom navigation bar (Home, Vault, center Capture FAB, Graph, Account) is defined in `MainActivity.kt`; duplicate tab routes are popped to the dashboard (`popUpTo(DASHBOARD)`) so repeated tab switching cannot stack stale screens.
- **Actions & inputs:** `PrimaryButton`, `SecondaryButton`, `SmallActionLabel`, `SvGlassIconButton`, `SvTextField`, `SvSearchField`, `SvToggle`, `ToggleRow`, `SettingsRow`.
- **Information:** `ScreenTitle`, `SectionTitle`, `SectionHeader`, `Pill`, `SvFilterChip`, `SegmentedToggle`, `StatTile`, `MetaRow`, `CollapsibleCard`, `BrandPromiseStrip`.
- **States:** `ErrorBanner`, `EmptyState`, `SkeletonList`, `LoadingRow`, `ConfirmDialog`, `DestructiveConfirmDialog` (error-styled confirm button, optional required acknowledgement checkbox, busy state and cancel locking), `ActionRunner` (generation-checked suspend call with loading/error handling, cancellation of superseded work and stale-result suppression).
- Touch targets are at least 48 dp where actionable; filter chips and buttons use fully rounded pill shapes. Graph node selection uses a 24 dp hit radius; pan/zoom controls are compact overlay pills. Graph appearance controls persist through Rust per project. Token/project/trash/file/wipe/export destructive actions use explicit confirmation dialogs; project deletion, trash emptying, full app-data deletion and security wipe require acknowledgement.

## Responsive behavior

- Key rows use `FlowRow` or wrap text where labels and pills can exceed the available width (memory cards, onboarding promises, project/MCP/client/audit/storage rows, tags).
- Stat tiles and security stats switch from horizontal rows to stacked columns when width is constrained (`BoxWithConstraints`); Home quick actions use a 2×2 grid; filter and segmented controls wrap.
- Titles and entity names cap at one or two lines with ellipsis; no fixed-height hero card relies on single-line text.
- Scaffolds respect system insets; screens work in portrait and landscape without clipping. Text scales with Android's font scale, with layout-heavy rows wrapping or stacking at large scales.
- Lists use `LazyColumn`; graph canvas label density is throttled on large graphs and the accessible memory list below the canvas exposes the same entries to normal taps/scroll.

## Motion (`ui/Motion.kt` + `ui/Theme.kt`)

Spring press feedback via `Modifier.svPressScale` (scale on press) with short intentional transitions and no looping decorative animation except loading skeletons. `LocalReducedMotion` disables press scale when the user enables **Account settings → Reduce motion** or Android's animator duration scale is 0. `rememberSystemReducedMotion()` dynamically observes system animator-scale changes (not just a one-time read), and `SkeletonList` renders a static placeholder when reduced motion is active. App sound effects/audio cues were removed; feedback is visual with optional short haptic vibrations.

## Screen coverage (17 screens)

1. **Onboarding** — gem wordmark, aurora mountains hero, local-only promises, create/unlock, recovery key reveal.
2. **Home** — vault pulse/hero with compact metadata, 2×2 quick actions (Search, Projects, Graph, Review), minimal MCP status row, active project previews, recent memories with one compact metadata line, and a refresh icon action.
3. **Knowledge Vault** — real Rust folder counts (`folders.list`), compact **All memories** and folder rows, **Document viewer** and **Global graph** links. No stat-tile wall, explainer card, Starter Vault import or duplicate bottom actions.
4. **Memories** — filter chips/search, kind/layer tones, grouped rows, capture entry.
5. **Memory details** — readable decrypted detail, edit/delete/lock, folder/tags, attachments, relationships, history, provenance.
6. **Search** — segmented mode chips, sensitive/project filters, local result summary with measured ms/candidates, scored hit cards.
7. **Projects** — **New project** and **Import ZIP** actions, compact project rows with memory/decision metadata, import preview/naming/conflict dialog, import summary and cancel controls. Imported generic archives report preserved unsupported files.
8. **Project details** — real context counts, **View graph**, **Export ZIP** (privacy warning + save location) and **Delete** actions, export progress/cancel row, collapsible assembled context, decisions, long-term knowledge and recent memories. Delete opens a destructive confirmation naming the project, explaining graph-link/preference removal and memory/attachment preservation, and requiring an acknowledgement checkbox.
9. **Knowledge Graph** — scope-aware redesigned Canvas graph titled with the project name (subtitle **Isolated project graph**) or **Knowledge graph** (subtitle **All projects overview**); metadata pill (**X nodes · Y links**, plus **capped** when truncated); floating appearance button and zoom in/reset/zoom out overlay; search toggle and refresh actions; type legend chips; selected-node card with **Open memory**, **Focus** and **Clear**; modal **Graph appearance** dialog for Force/Hierarchy/Radial/Clusters layouts, node size, link thickness/opacity/style, background, colour scheme/accent, labels/animation and per-type colours; compact memory rows; accessible memory list; empty/error/loading states; **Open global overview** on project graphs.
10. **Document Viewer** — Rust `documents.list` filtering, content header, attachment/document detail.
11. **MCP Connections** — service status hero (**AI bridge running/stopped**, **LIVE/OFF**), setup sections, supported clients, copyable snippets, Rust **Test connection** probe (**Test now**), security warnings, troubleshooting.
12. **Connected Clients** — token registry with status/prefix/created/expiry/last-used/scopes, one-time secret card with **Copy token** / **Dismiss & clear**, **Generate new token** dialog with scopes and expiry, rotation, revoke, **Revoke all**, **Delete permanently** with consequence confirmations.
13. **Permissions** — shield hero, scope catalog, global Rust guarantees, token permissions explanation.
14. **Synchronization** — local transfer illustration, honest "no cloud sync" hero, encrypted backup link, "what stays separate". No Starter Vault card.
15. **Security Settings** — shield hero, real storage/memory/project counts, responsive security stats, security model, content-free audit log, acknowledged destructive wipe dialog.
16. **Storage Management** — measured storage ring/legends and stat tiles, clearly separated **Temporary cache** cleanup, **Stored files** list with per-file delete confirmation, **Trash** list with restore / **Delete forever** and acknowledged **Empty trash**, collapsible vault breakdown, and a separate destructive **Delete all app data** section with explicit acknowledgement.
17. **Account Settings** — compact local-vault hero with unified gem mark, theme segmented toggle, haptics/large text/reduce motion toggles (no sound cues), vault/device links, lock card and community link; no promotional crown/brand strip clutter.

Utility routes: Quick capture, Backup & restore, Review, Document library and About. A dark bottom brand strip appears on onboarding, synchronization and About.

## Verification status

The design system and all screens compile into the release build with R8 minification/resource shrinking, and the release APK resources (including unified adaptive/round/monochrome launcher icons, notification icon and gem symbol) are inspected after assembly. No app sound resources or SoundPool code remain. Rendered screenshots and visual/touch device testing were **not performed** because this environment has no Android device, emulator or display. Future visual QA should verify contrast, spacing, system font scaling, reduced motion, touch targets on real devices, canvas graph gestures/performance, storage/delete dialogs, illustrations/ring rendering, MCP Connections snippets/tester and notification/service screens.
