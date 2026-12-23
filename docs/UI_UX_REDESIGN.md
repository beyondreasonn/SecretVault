# UI/UX redesign report — SecretVault v0.1.0 polish

## Direction

The redesign keeps SecretVault's identity — a private, local-first vault — while removing
the generic "AI dark app" treatment of the baseline (violet glow gradients, glass-style
bordered cards, `✦` glyphs, tracked uppercase section labels, rainbow accent borders,
undersized filter pills). The new direction is a quiet utility surface:

- **Surfaces:** near-black `#08080A` background, `#0F0F13` surface, `#15151B` cards and
  `#2B2B35` outlines. Flat fills, 1 dp borders, 14 dp card radius, 12 dp button/field radius.
  No decorative gradients or glow.
- **Accent:** one restrained violet (`#8A70F5` dark / `#5B43C9` light) for primary actions,
  selection and focus. Cyan, mint, amber and rose are used only for semantic state
  (layers, review, locked/sensitive, destructive, success).
- **Typography:** system sans, compact hierarchy — 28/22/19/17/15/13/12 sp with semibold titles.
  Section labels are sentence case (no uppercase tracking), 14 sp medium, muted onSurfaceVariant.
- **Spacing:** 16 dp horizontal screen padding, 10-14 dp card padding, 18 dp above section
  labels, 48 dp minimum interactive height for buttons/chips/toggles/icon buttons.
- **Motion & feedback:** subtle skeleton pulse, short cross-fades for banners/expanded key,
  light haptics and configurable local sound cues through one app-scoped player. Large-text
  mode still scales the whole UI via density fontScale.
- **Honest copy:** encryption claims, master-key warning, sync model and "what this build
  does not claim" are written plainly and match implementation.

## Theme and components changed

| File | Change |
|---|---|
| `ui/Theme.kt` | New dark/light color schemes, shape scale, typography scale; `SoundCues` is now a lazy singleton (`SoundCues.get`) reusing one `SoundPool`; `SoundCues` still plays generated local WAV cues. |
| `ui/Components.kt` | `GradientBackground` is a flat background; `GlassCard` is a flat 14 dp surface with optional semantic outline; `SectionTitle` sentence case; `PrimaryButton`/`SecondaryButton` 48 dp min height; new 48 dp `SvFilterChip`; `Pill` is compact metadata chip (non-clickable); `StatTile` flat tile; `SkeletonList` infinite pulse; `EmptyState` uses a neutral list icon instead of `✦`; `ErrorBanner` uses a 48 dp dismiss target; `feedback()` uses the app-scoped sound player. |
| `MainActivity.kt` | Applies outer Scaffold padding to `NavHost` (fixes content under bottom navigation), passes singleton sound player. |
| All 14 screen files | Use `FlowRow` for wrap-safe chip groups, accessible chips, theme-aware graph labels, selectable memory content, corrected labels and copy, secure sync-token storage. |

## Screen-by-screen

All 17 destinations were reviewed in source and restyled through the shared components:

1. **Lock** — flat surface icon tile instead of gradient circle; clear locked/create states;
   prominent single primary action; honest master-key explanation with selectable 64-hex key.
2. **Dashboard** — two rows of six flat stat tiles, primary quick-capture next to search,
   grouped navigation actions, recent memory cards, storage summary; loading skeleton + error banner.
3. **Quick capture** — wrapping choice chips for type/layer/sensitivity, labeled fields,
   clear lock/pin explanations, saved confirmation with "Open saved memory".
4. **Search** — mode chips (Keyword/Semantic/Hybrid), optional project filter, sensitive toggle,
   result count/timing summary, hit cards with score chips and source line; empty and loading states.
5. **Memories list** — search field + layer filter chips, capture/apply actions, count subtitle,
   skeleton/empty/error states, tappable memory cards with layer/kind/lock/sensitivity/file chips.
6. **Memory detail** — status chips, selectable summary/content, edit form, lock/confirm/attach/
   reprocess/delete actions, provenance table, tags/entities, attachments, relationships, history.
7. **Projects list** — create-project dialog with wrapping color chips, cards showing memory and
   decision counts, empty/loading states.
8. **Project detail** — project header, graph shortcut, delete action, assembled context card,
   decision/long-term/recent sections, vault tags.
9. **Knowledge graph** — canvas graph with theme-aware labels, legend, node count/edge chips,
   node cards; empty/loading/error states.
10. **Review queue** — Needs review / Decisions chips, item count, cards with confirm/archive/
    supersede/open actions and clear source/layer pills.
11. **Files & documents** — import action, file-type filter chips, validation/privacy explanation,
    memory cards for imported documents and attachments.
12. **MCP server & clients** — server status card, port field, connection guide, one-time token
    card with copy/dismiss, client list with scopes and revoke; create dialog with 48 dp scope chips.
13. **Cloud sync** — prominent honest server-side-encryption notice, state summary, gateway URL +
    Keystore-wrapped token field, save/sync/disconnect actions, conflict policy note.
14. **Backup & restore** — encrypted backup explanation, passphrase field, attachment toggle,
    export/import actions (fixed layout), import summary, history/conflict note.
15. **Settings** — Dark/Light/System chips, sound/haptics/large-text toggles, lock action,
    navigation to Security, About, Sync, Backup, MCP and Files.
16. **Security & audit** — security model card, storage stats, audit cards with actor/action/
    resource/time, danger-zone wipe with confirmation dialog.
17. **About** — version card, architecture facts, explicit "What this build does not claim",
    package/license/repo metadata.

## Accessibility and safety review

- Minimum 48 dp touch height for primary/secondary buttons, filter chips, toggle rows and
  banner dismiss; icon buttons use Material defaults (48 dp).
- Text colors use theme tokens (onSurface/onSurfaceVariant) rather than hardcoded white,
  including the Canvas graph labels.
- Memory content, summary and master key are selectable.
- Destructive actions require confirmation dialogs.
- Loading, empty and error states exist for the data-backed screens (dashboard, memories,
  detail, projects, graph, review, files, MCP, sync, backup, security).
- Read-only indicators (chips/tags) are not tappable, avoiding tiny accidental targets.

## Visual verification — what was and was not possible

**Not possible in this environment:** no Android device, emulator, adb, or display is
available (`/dev/kvm` absent, no emulator/system images, `adb` not runnable for device
control). JVM Compose screenshot runners (Paparazzi/Roborazzi) were not present in the
offline Gradle cache and rely on desktop layoutlib natives that are not available for this
aarch64 host. No fake or generated "screenshots" were substituted for real renders.

**Performed instead:**

- Full source-level visual audit of every screen against the requested criteria (hierarchy,
  spacing, typography, contrast, consistency, touch targets, navigation, density, aesthetic).
- Release Kotlin compilation and APK packaging/lint-vital passed after the changes, catching
  unresolved references, illegal composable try/catch usage and resource issues.
- Confirmed removal of decorative patterns via grep (no `Brush`/gradient/`✦`/uppercase
  section-label remains in app UI).
- Before baseline is documented in the audit summary and git commit `3bc9c46`; the redesign
  is in the commits on `improvement/v0.1.0-polish`.

**Remaining verification gap:** actual rendered before/after screenshots and touch/scroll
behavior on a physical Android device must be captured when hardware is available
(`docs/KNOWN_ISSUES.md`).
