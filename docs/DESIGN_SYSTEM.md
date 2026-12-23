# Design System

SecretVault uses a restrained dark-first visual language: deep black/near-black surfaces, rich violet accents, muted purple supporting tones, high-contrast text, compact 14 dp cards with thin borders, sentence-case section labels and no decorative glows, glass blur, emoji icons or oversized headings.

## Upstream references

Design principles were adapted from a small set of MIT-licensed open-source references: Magic UI (compact bordered cards/pills/stat tiles), Motion (press feedback, short transitions, reduced motion), shadcn/ui (composition/state coverage/tokens) and UI/UX Pro Max (palette/contrast/touch/motion review). No upstream runtime code is bundled. Full attribution, commits and license notes are in [ATTRIBUTIONS.md](ATTRIBUTIONS.md).

## Tokens (`android/app/src/main/java/com/secretvault/app/ui/Theme.kt`)

- **Palette (`SvDesign`):** accent `Violet`, strong `VioletBright`, muted `VioletDeep`, surfaces `InkSurface`/`InkCard`/`InkCardHigh`, outline `InkOutline`, semantic `Mint` (success/active), `Amber` (warning/templates/boot), `Rose` (danger), `Cyan` (info/projects), muted body `#A6A2B2`.
- **Spacing (`SvSpacing`):** 4 dp base grid — xxs 2, xs 4, sm 8, md 12, lg 16, xl 24, xxl 32.
- **Radius (`SvRadius`):** chip 8, control 10, card 14, pane 16; no fully rounded large cards.
- **Typography:** Material 3 hierarchy with compact headings, readable 13–15 sp body text, 11 sp labels; large-text accessibility scales fontScale to 1.22.
- **Shapes:** `SvShapes` keep controls compact and technical.

## Components (`ui/Components.kt`)

- `GlassCard`: flat bordered card (despite the historical name, no blur/glass effect), optional accent border and press feedback; used as the primary grouping unit.
- `Pill`/`SvFilterChip`: compact metadata vs. 48 dp touch-target filter chips.
- `PrimaryButton`/`SecondaryButton`: 48 dp minimum height, loading state, consistent radius.
- `StatTile`, `MetaRow`, `ToggleRow`, `SectionTitle`, `SvTextField` (including password visual transformation for token entry), `ErrorBanner`, `EmptyState`, `SkeletonList`, `LoadingRow`, `ConfirmDialog`, `SvScaffold`.
- Icons are Material vector icons only; no emoji labels.

## Motion (`ui/Motion.kt`)

Adapted from Motion (`95c12c6`) principles: spring press feedback via `Modifier.svPressScale` on card clicks using `graphicsLayer`; short intentional transitions; no looping decorative animations (only intentional loading skeletons). `LocalReducedMotion` is set when the user enables **Reduce motion** or Android's animator duration scale is 0, disabling press scale. See [ATTRIBUTIONS.md](ATTRIBUTIONS.md).

## AI connections screen

The **AI connections** screen (`ui/McpScreen.kt`) is a setup-focused hub built from the same primitives: live service status card with mode/port/token pills, a simple three-node data-flow diagram, numbered setup sections (server settings, authorize a client, supported clients, copyable snippets, connection tester), security warnings, troubleshooting and honest background limits. The token field uses password masking; snippets have one-tap copy buttons; the connection tester calls the Rust loopback probe rather than implementing networking in Kotlin.

## Screen coverage (17 screens)

Onboarding, Home dashboard, Knowledge vault, Memory browser, Memory details, Search, Projects, Project details, Knowledge graph, Document viewer, AI connections, Connected clients, Permissions, Synchronization, Security settings, Storage management, Account settings. Utility routes add Quick capture, Backup & restore, Review, Document library and About. Dashboard prioritizes quick capture, recent memories, important projects, search and AI/MCP status.

## Verification status

The design system and all screens compile into the release APK, including R8 minification/resource shrinking. Rendered screenshots and visual device testing were **not performed** because this environment has no Android device, emulator or display. Any future visual QA should verify contrast, spacing, font scaling, reduced motion, touch targets, the AI connections snippets/tester and notification/service screens on-device.
