# Design System

SecretVault uses a **cosmic violet** visual language designed for a calm, private, phone-only second brain: near-black indigo surfaces, layered violet radial glows, static star dust, glassy tinted cards with thin violet borders, large ~22–26 dp corner radii, pill buttons and chips, strong Outfit typography and colorful rounded icon tiles. Screens are intentionally low-density and scannable, with original Compose Canvas illustrations instead of stock art.

The visual direction was built against the project's 17-screen dark-violet reference. Earlier interaction/composition principles from Magic UI, Motion, shadcn/ui and UI/UX Pro Max remain recorded in [ATTRIBUTIONS.md](ATTRIBUTIONS.md); no upstream runtime code, React, Tailwind or CSS bundle was added.

## Truthfulness rules

UI copy and visuals must reflect what the local Rust core actually does:

- No fake cloud sync, fake upload/download progress, fake quotas, invented storage totals or placeholder percentages.
- Counts, folder totals, project counts, graph data, audit entries, storage bytes, storage ring segments and progress bars come from real Rust responses only (`dashboard`, `folders.list`, `documents.list`, `storage.stats`, `graph`, `audit.list`, …).
- Synchronization is labelled **manual, local, encrypted**; there is no automatic cloud sync or remote gateway.
- Storage shows measured app-private bytes (SQLite + attachments) and real temp-cache size. The `StorageRing` is proportional to measured bytes, never a quota gauge.
- Locked/encrypted, offline and free claims are worded as capabilities, not performance guarantees.

## Tokens (`android/app/src/main/java/com/secretvault/app/ui/Theme.kt`)

- **Brand/accent:** `Violet` `#8B5CF6`, `VioletBright` `#C4A7FF`, `VioletDeep` `#5B2BD9`, `VioletPink` `#C084FC`.
- **Semantic:** `Mint` `#4ADEA0` (success/active), `Amber` `#F7B955` (warning/local transfer/starter), `Rose` `#FB7185` (danger), `Cyan` `#5AD8F5` (info/documents), `Gold` `#F8C45B`.
- **Dark surfaces:** `Ink` `#07050E` background, `InkSurface` `#0D091A`, `InkCard` `#151026`, `InkCardHigh` `#1D1536`, `InkOutline` `#3C2A66`, `InkOutlineSoft` `#281D47`, `InkText` `#F7F3FF`, `InkMuted` `#A79BC7`.
- **Folder/icon tiles:** `TileOrange`, `TileBlue`, `TileYellow`, `TileCyan`, `TileMint`, `TilePurple`, `TilePink`, `TileIndigo`, plus `SvPalette.folderTones`/`allTones`.
- **Gradients (`SvGradients`):** violet primary/pink-violet/hero/card/dark-blue and mint/cyan/amber/rose action gradients. The central Capture FAB uses `primaryDiagonal` with a violet shadow.
- **Light theme:** complete light palette is available via **Account settings → Appearance** (Dark default, Light, System).
- **Spacing (`SvSpacing`):** 4 dp base grid — xxs 2, xs 4, sm 8, md 12, lg 16, xl 20, xxl 28.
- **Radius (`SvRadius`):** fully rounded pills/chips `50 dp`, tile `15 dp`, control `18 dp`, card `22 dp`, pane `26 dp`, sheet `30 dp`.
- **Typography (`Outfit`):** bundled static instances Regular/Medium/SemiBold/Bold/ExtraBold. Display 32–38 sp, headline 22–26 sp, titles 14–19 sp, body 12–15 sp, labels 10.5–14 sp. Material typography is mapped to Outfit; the **Large text** setting scales fontScale to 1.22.
- **Settings (`AppSettings`):** theme mode, local sound cues, haptics, large text and reduce motion, persisted in `secretvault_settings` and provided through `LocalAppSettings`/`LocalSound`.

## Icons & illustrations

- **Icons (`ui/SvIcons.kt`):** 101 project vector drawables `res/drawable/ic_sv_*.xml` generated from **Material Symbols Rounded** SVGs (Apache-2.0, Google). All UI icons go through `SvIcons` + `SvIcon`; Material Icons Core is no longer a dependency. See [ATTRIBUTIONS.md](ATTRIBUTIONS.md).
- **Original Canvas illustrations (`ui/Illustrations.kt`):** `GemLogo`, gradient `SecretVaultWordmark`, `AuroraMountains` (onboarding/documents), `RocketHero` (projects/project details), `ShieldIllustration` (security/permissions), `LocalTransferIllustration` (synchronization), `CrownIllustration` (community promo), `StorageRing` + `RingLegend` (real byte-proportion storage ring), and `HeroGlow`.
- Illustrations are drawn at runtime with Compose Canvas/gradients, so no bitmap assets or external art are shipped.

## Components (`ui/Components.kt`)

- **Surfaces:** `GradientBackground` (cosmic radial glows + static star field), `GlassCard` (tinted gradient card with optional accent border, press feedback and click), `GradientPillSurface`, `IconTile`, `HeroGlow`.
- **Navigation/scaffold:** `SvScaffold` with status-bar-safe top title, optional back button, subtitle and glass action buttons. The bottom navigation bar (Home, Vault, center Capture FAB, Graph, Account) is defined in `MainActivity.kt`.
- **Actions & inputs:** `PrimaryButton`, `SecondaryButton`, `SmallActionLabel`, `SvGlassIconButton`, `SvTextField`, `SvSearchField`, `SvToggle`, `ToggleRow`, `SettingsRow`.
- **Information:** `ScreenTitle`, `SectionTitle`, `SectionHeader`, `Pill`, `SvFilterChip`, `SegmentedToggle`, `StatTile`, `MetaRow`, `CollapsibleCard`, `BrandPromiseStrip`.
- **States:** `ErrorBanner`, `EmptyState`, `SkeletonList`, `LoadingRow`, `ConfirmDialog`, `ActionRunner` (suspend call + loading/error handling).
- Touch targets are at least 48 dp where actionable; filter chips and buttons use fully rounded pill shapes.

## Motion (`ui/Motion.kt`)

Spring press feedback via `Modifier.svPressScale` (scale on press) with short intentional transitions and no looping decorative animation except loading skeletons. `LocalReducedMotion` disables press scale when the user enables **Reduce motion** or Android's animator duration scale is 0. Sound effects are generated local WAV cues played through a single reusable `SoundPool`; haptics are short system vibrations. Both can be disabled.

## Screen coverage (17 screens)

1. **Onboarding** — gem wordmark, aurora mountains hero, local-only promises, create/unlock, recovery key reveal.
2. **Home** — vault pulse/hero, quick actions (Search, Projects, Graph, Review), MCP status card, active projects, recent memories, layer distribution from real counts, brand strip.
3. **Knowledge Vault** — real Rust folder counts (`folders.list`), folder tiles with chevrons, starter vault import card, documents/search/graph actions.
4. **Memories** — filter chips/search, kind/layer tones, grouped rows, capture entry.
5. **Memory details** — readable decrypted detail, edit/delete/lock, folder/Tags, attachments, relationships, history, provenance.
6. **Search** — segmented mode chips, sensitive/project filters, local result summary with measured ms/candidates, scored hit cards.
7. **Projects** — rocket hero, create dialog, project cards with real memory/decision counts.
8. **Project details** — rocket hero, real context counts, collapsible assembled context, decisions, long-term knowledge, recent memories via graph.
9. **Knowledge Graph** — glowing orbital Canvas graph, legend, real nodes/edges, memory/document list.
10. **Document Viewer** — Rust `documents.list` filtering, content header, attachment/document detail.
11. **MCP Connections** — service status hero, setup sections, supported clients, copyable snippets, Rust probe tester, security warnings, troubleshooting.
12. **Connected Clients** — token registry, one-time token reveal, scoped creation dialog, revocation.
13. **Permissions** — shield hero, scope catalog, global Rust guarantees, per-client scope editing.
14. **Synchronization** — local transfer illustration, honest "no cloud sync" hero, Starter Vault import, encrypted backup link, "what stays separate".
15. **Security Settings** — shield hero, real storage/memory/project counts, security model, content-free audit log, wipe flow.
16. **Storage Management** — real StorageRing, legends, stats, by-kind bars, collapsible by-layer list, temp cache cleanup, backup link.
17. **Account Settings** — device-local avatar card, theme segmented toggle, feedback/accessibility toggles, vault/device links, lock action, community promo card with **Join Our Discord** gradient pill and `discord.gg/csnXKkxdt`, brand strip.

Utility routes: Quick capture, Backup & restore, Review, Document library and About. A dark bottom brand strip across appropriate screens reads **Lightning Fast • Bank-Grade Security • Ultra Low RAM • Works Offline • Completely Free**.

## Verification status

The design system and all screens compile into the debug and release builds, including R8 minification/resource shrinking. Rendered screenshots and visual device testing were **not performed** because this environment has no Android device, emulator or display. Future visual QA should verify contrast, spacing, font scaling, reduced motion, touch targets, the illustrations/ring rendering, MCP Connections snippets/tester and notification/service screens on-device.
