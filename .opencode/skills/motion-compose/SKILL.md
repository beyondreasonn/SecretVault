---
name: motion-compose
description: Adapt Motion's interaction principles (spring physics, press feedback, spatial continuity, reduced motion) to Jetpack Compose in SecretVault. Use when adding or reviewing Compose animation, transitions, or gesture feedback.
---

# Motion patterns for Jetpack Compose

Source inspected: `motiondivision/motion` at commit `95c12c6` (MIT). The upstream
library targets JavaScript/React/Vue, so its code is **not** copied into this
Android app. This local skill records the principles that were translated into
`android/app/src/main/java/com/secretvault/app/ui/Motion.kt`.

## Rules

1. Use springs for press and layout feedback; never animate layout size/width.
2. Keep micro-interactions short (120–240 ms) and make motion meaningful.
3. Check the system animator duration scale and disable decorative motion when
   the user prefers reduced motion.
4. Use `graphicsLayer` for scale/alpha so animation stays on the render thread.
5. Never stack effects, glow sweeps, or looping background animation; battery
   and accessibility come first.
6. Use `AnimatedVisibility` / `AnimatedContent` for state changes that would
   otherwise cause a jarring jump, and respect minimum touch targets.

## Compose primitives used in SecretVault

- `Modifier.svPressScale()` — spring press feedback on primary cards.
- `LocalReducedMotion` — provided from Android's animator duration scale.
- `SvAnimatedList` — bounded fade/slide item entrance (no infinite loops).
- `animateContentSize` only on small disclosure panes, never large lists.

## Verification

Build with the Android Gradle task and inspect source for ongoing/infinite
animations outside intentional skeleton loading. Runtime motion testing requires
a device or emulator; disclose when that is unavailable.
