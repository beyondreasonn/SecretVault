# Third-Party Design References, Assets & Licenses

SecretVault's Android presentation layer was designed by adapting principles — not by copying runtime code — from the open-source references below and from the project's dark-violet visual direction. No upstream React, Tailwind, JavaScript or CSS bundle is packaged into the APK. All Rust and Kotlin application code and all illustrations in this repository are original project code under the repository's Apache-2.0 license unless noted.

## Design-system references reviewed

| Upstream project | Reference commit | License | What informed SecretVault | What was not used |
|---|---|---|---|---|
| **Magic UI** (`magicui`) | `28abf27` | MIT | Component composition ideas: grouped cards, restrained metadata pills, stat tiles and clear list hierarchy. Earlier compact-card work informed `GlassCard`, `Pill` and `StatTile` in `android/app/src/main/java/com/secretvault/app/ui/Components.kt`. | React/Tailwind components and runtime effects. |
| **Motion** (`motiondivision/motion`) | `95c12c6` | MIT | Interaction principles: spring press feedback, short intentional transitions, no looping decoration, and respect for reduced motion. Translated into Compose in `ui/Motion.kt` (`Modifier.svPressScale`, `LocalReducedMotion`, `SvMotion`), the Reduce motion setting and dynamic system animator-scale observation in `ui/Theme.kt`. | Motion's JavaScript runtime and code. |
| **shadcn/ui** | `b37b8de` | MIT | Component composition conventions, explicit loading/empty/error states, control shapes and token naming. Adapted into `SvSpacing`, `SvRadius`, `SvDesign` in `ui/Theme.kt`, `SvShapes`, and state components in `ui/Components.kt`. | React components, Radix packages and CSS/Tailwind assets. |
| **UI/UX Pro Max** | `8b5fb8c` | MIT | Local design guidance used to review the dark violet direction, contrast hierarchy, 48 dp touch targets, spacing consistency, icon-only navigation and motion restraint. Results are recorded in `docs/DESIGN_SYSTEM.md`. | Its scripts, datasets or search tooling in the app. |

The reference directories and license snapshots used during design review were removed from the maintained repository to keep it production-focused. The license names and upstream project attributions are preserved here. The original cosmic-violet visual direction (bright violet gradients, rounded cards, icon tiles, central Capture FAB, orbital graph and storage ring) was implemented with Jetpack Compose and Compose Canvas for this project; v0.2.0 simplified it into a flat minimalist dark/violet design system with restrained accents and geometric illustrations.

## Runtime/open-source dependencies

SecretVault intentionally keeps its dependency surface small. Dependency advisories were checked against the resolved versions on 2026-12-23; owners should re-run a vulnerability scan before every release.

### Android (Gradle)

| Component | Version/basis | License | Role / packaging impact |
|---|---|---|---|
| AndroidX Core KTX | `1.16.0` | Apache-2.0 | Android platform helpers; compiled into APK |
| AndroidX Activity Compose | `1.10.1` | Apache-2.0 | Compose activity and result contracts; compiled into APK |
| AndroidX Lifecycle runtime/compose | `2.9.1` | Apache-2.0 | Lifecycle-aware state; compiled into APK |
| AndroidX Navigation Compose | `2.9.0` | Apache-2.0 | In-process screen navigation; compiled into APK |
| Jetpack Compose BOM / UI / Graphics / Material 3 | BOM `2025.06.01` | Apache-2.0 | UI toolkit and Material components; largest APK size contributor |
| Kotlin Coroutines Android | `1.10.2` | Apache-2.0 | Main-safe background work for JNI/IO calls; compiled into APK |
| Kotlin standard library / Compose compiler plugin | Kotlin 2.x toolchain | Apache-2.0 | Language/runtime; compiled into APK |

Removed as direct dependencies during the overhaul because they were unused or replaced: `material-icons-core` (app UI icons now use project vector drawables; Material 3 still resolves `material-icons-core` transitively for its own components), `lifecycle-viewmodel-compose`, `ui-tooling-preview`, `datastore-preferences` and `documentfile`. Release builds use R8 minification and resource shrinking (`android/app/proguard-rules.pro`) without adding runtime libraries.

### Rust (Cargo workspace)

The workspace resolves dependencies through `rust/Cargo.lock`. Key direct dependencies:

| Crate | Version family | License | Role |
|---|---|---|---|
| `rusqlite` + bundled `libsqlite3-sys` | `0.41.x` / `0.39.1` | MIT (rusqlite); SQLite is public domain | Encrypted local SQLite storage; bundled native SQLite 3.54.1 |
| `chacha20poly1305`, `aead`, `argon2`, `hkdf`, `hmac`, `sha2`, `zeroize` | resolved in `Cargo.lock` | MIT / Apache-2.0 | Field encryption, backup KDF/sealing, blind indexes, key hygiene |
| `serde`, `serde_json` | `1.0` | MIT / Apache-2.0 | JSON API/JNI envelopes and MCP JSON-RPC |
| `getrandom`, `base64`, `hex`, `uuid`, `jni` | resolved in `Cargo.lock` | MIT / Apache-2.0 | Randomness, encodings, IDs and JNI boundary |
| `zip` | `9.10.0` (`default-features=false`, `deflate-flate2-zlib-rs`) | MIT | Safe portable project-package export/import and generic ZIP inspection (central-directory validation, streaming reads, no disk extraction) |
| `flate2` + `zlib-rs` | `1.1.11` (`rust_backend`) + `0.6.10` | MIT OR Apache-2.0; Zlib | Deflate compression/decompression for ZIP packages and bounded PDF content-stream extraction |
| `miniz_oxide`, `simd-adler32`, `adler2` | resolved in `Cargo.lock` (`0.9.1`, `0.3.10`, `2.0.1`) | MIT OR Zlib OR Apache-2.0; MIT; 0BSD OR MIT OR Apache-2.0 | Transitive checksum/compression support for `flate2`/`zip` |

`zip` and `flate2` were restored only for the Rust-owned portable project package pipeline (`docs/PACKAGE_FORMAT.md`); they are not used for a bundled starter vault or any network download. All added versions were queried against OSV on 2026-12-23 with no advisories reported.

Android ships `libsecretvault_jni.so` (release profile with size optimization, LTO, one codegen unit, panic unwind for JNI panic containment and stripping). The release APK is minified and resource-shrunk. Desktop/host-only crates and test code are not packaged in the APK.

## Bundled assets

- **Outfit typeface (SIL Open Font License 1.1):** Copyright 2021 The Outfit Project Authors (https://github.com/Outfitio/Outfit-Fonts). Five static Latin/punctuation subsets (`outfit_regular.ttf`, `outfit_medium.ttf`, `outfit_semibold.ttf`, `outfit_bold.ttf`, `outfit_extrabold.ttf`, **170,548 bytes / ~167 KiB total**) are bundled under `android/app/src/main/res/font/`. Full license text: [`docs/licenses/OFL-Outfit.txt`](licenses/OFL-Outfit.txt).
- **Material Symbols Rounded icons (Apache License 2.0):** Copyright Google LLC. 101 vector drawables (`ic_sv_*.xml`, viewport 960, **78,362 bytes / ~77 KiB total**) under `android/app/src/main/res/drawable/` were generated from the official Material Symbols Rounded SVGs (`fonts.gstatic.com/s/i/short-term/release/materialsymbolsrounded/...`). Attribution is recorded here and the license text is the Apache License 2.0 in the repository root [`LICENSE`](../LICENSE). The icons are used as UI glyphs throughout the app through `android/app/src/main/java/com/secretvault/app/ui/SvIcons.kt`.
- **Illustrations:** `GemLogo`, `SecretVaultWordmark`, `AuroraMountains`, `RocketHero`, `ShieldIllustration`, `LocalTransferIllustration`, `CrownIllustration` and `StorageRing` in `android/app/src/main/java/com/secretvault/app/ui/Illustrations.kt` are original Compose Canvas drawings authored for SecretVault; no external image files are bundled.
- **Launcher/notification icons:** one original SecretVault symbol authored for this project — adaptive background (`res/drawable/ic_launcher_background.xml`), unified three-facet gem/keyhole foreground (`res/drawable/ic_launcher_foreground.xml`), matching source-tree gem vector (`res/drawable/ic_sv_gem.xml`; the runtime in-app brand mark is Canvas `GemLogo`), monochrome themed layer (`res/drawable/ic_launcher_monochrome.xml`), adaptive/round icon XML (`res/mipmap-anydpi-v26/`, `res/mipmap-anydpi-v33/`) and notification icon (`res/drawable/ic_stat_vault.xml`). No preview bitmaps are stored in the repository.
- **No app sound effects or audio resources** are bundled.
- **No external photos, stock illustrations, analytics SDKs or web assets** are bundled.

## License texts

- Project license: [`LICENSE`](../LICENSE) (Apache License 2.0), which also covers the Material Symbols Rounded drawables and original project code/illustrations.
- Outfit font license: [`docs/licenses/OFL-Outfit.txt`](licenses/OFL-Outfit.txt).
- MIT reference licenses (Magic UI, Motion, shadcn/ui, UI/UX Pro Max) permit use, modification and redistribution provided their copyright/license notices are retained; no upstream source code from these projects is included in SecretVault, and their attribution is recorded in this document.
- Full dependency license texts are available in the upstream crates and Maven artifacts resolved by `Cargo.lock` and Gradle. Review them again before redistributing modified builds.
