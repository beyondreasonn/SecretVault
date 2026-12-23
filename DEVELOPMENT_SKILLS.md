# Development Skills

SecretVault keeps technology-specific designer/developer skills project-locally under `.opencode/skills/`. They guide source-level design decisions but are **never packaged into the APK** (Gradle only compiles `android/app/src/main`; `.opencode/` is documentation/agent tooling, not an Android source set).

## Newly integrated design repositories (this overhaul)

| Skill / repo | Upstream commit | Local location | License file | How it was inspected and adapted |
|---|---|---|---|---|
| Magic UI (`magicui`) | `28abf27` | `.opencode/skills/magic-ui/` | `.opencode/skills/MAGIC-UI-LICENSE` | Inspected component patterns (borders, compact badges, restrained surface treatments). Upstream is React/Tailwind, so no code was copied; the useful ideas became the compact bordered `GlassCard`, metadata `Pill` and `StatTile` primitives in `android/app/src/main/java/com/secretvault/app/ui/Components.kt`. Glow/gradient-heavy effects were deliberately rejected. |
| Motion (`motiondivision/motion`) | `95c12c6` | `.opencode/skills/motion-compose/` | `.opencode/skills/MOTION-LICENSE` | Motion targets JavaScript frameworks. Its interaction principles (spring press feedback, no looping decoration, respect reduced motion) were translated into Compose in `ui/Motion.kt`: `Modifier.svPressScale`, `LocalReducedMotion`, `SvMotion` durations, and the "Reduce motion" setting/system animator-scale check in `Theme.kt`. |
| shadcn/ui | `b37b8de` | `.opencode/skills/shadcn/` | `.opencode/skills/SHADCN-LICENSE` | Inspected component composition, state coverage and token conventions. Adapted into the Compose design tokens `SvSpacing`, `SvRadius`, `SvDesign` in `Theme.kt`, plus explicit loading/empty/error states and 48 dp minimum touch targets in `Components.kt`. |
| UI/UX Pro Max | `8b5fb8c` | `.opencode/skills/ui-ux-pro-max/` | `.opencode/skills/UI-UX-PRO-MAX-LICENSE` | Used its local searchable style/palette/typography/UX guidance to review the deep-black + rich-violet direction, contrast hierarchy, touch targets, spacing consistency, icon usage and motion restraint. Results are documented in `docs/DESIGN_SYSTEM.md`. |

## Verification

- Skill directories are discoverable by name through their `SKILL.md` frontmatter under `.opencode/skills/`.
- License texts are kept alongside each skill (and the earlier skills already under `.opencode/skills/`).
- APK exclusion is verified by listing the built APK contents; no `.opencode` files or skills are present.
- These repositories were inspected only as design references. No upstream React/CSS/JS runtime was added to the Android app.
