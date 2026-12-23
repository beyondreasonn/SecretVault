# Development skills used for the v0.1.0 polish

Four community skill collections were downloaded, license-checked and adapted for this
Android/Rust repository under `.opencode/skills/`. They are **development-time tooling only**:
none of these files are compiled into, bundled with, or referenced by the Android app, the
Rust crates, or the Cloudflare Worker. `.opencode/` is ignored by the Gradle and Cargo builds.

## Installed collections

| Skill collection | Upstream source | Pinned commit | License | What was installed |
|---|---|---|---|---|
| `obra/superpowers` | https://github.com/obra/superpowers | `522986dabe61efd8bee711a6ffe30df679cf6195` | MIT | All 15 workflow skills (`using-superpowers`, `brainstorming`, `writing-plans`, `executing-plans`, `test-driven-development`, `systematic-debugging`, `verification-before-completion`, `requesting-code-review`, `receiving-code-review`, `dispatching-parallel-agents`, `subagent-driven-development`, `using-git-worktrees`, `finishing-a-development-branch`, `writing-skills`, `diagnosing-superpowers`) and their scripts/references/templates. |
| `heydamir/unslop` | https://github.com/heydamir/unslop | `7b01aa91a3f0074dadc00d6d4b3d098ab12dcbfd` | CC-BY-4.0 | `unslop/SKILL.md`, agent notes, references and helper scripts. |
| `ayghri/i-have-adhd` | https://github.com/ayghri/i-have-adhd | `658a9d0ff51e087300d864d8fa3569426337f997` | MIT | `i-have-adhd/SKILL.md` and agent notes. |
| `Leonxlnx/taste-skill` | https://github.com/Leonxlnx/taste-skill | `bada7b70eb0c0f0d59ebfeac5c3022d54646b0eb` | MIT | `design-taste-frontend/` (`SKILL.md`, references, subskills, library) and `taste-copywriting/`. The upstream 112 MB `assets/` directory and demo scripts were intentionally excluded. |

Each upstream license is preserved verbatim next to the installed skills:

- `.opencode/skills/SUPERPOWERS-LICENSE`
- `.opencode/skills/UNSLOP-LICENSE`
- `.opencode/skills/I-HAVE-ADHD-LICENSE`
- `.opencode/skills/TASTE-SKILL-LICENSE`

## Adaptations for OpenCode + this project

1. **Discovery:** every skill lives at `.opencode/skills/<name>/SKILL.md`, which OpenCode
   discovers as a project-local skill. The installed list was confirmed in the OpenCode
   skill registry after installation.
2. **Frontmatter cleanup:** Claude-specific hook metadata was stripped from the Taste skill
   and `disable-model-invocation` was removed from the ADHD skill so OpenCode can invoke it.
3. **Android/Jetpack Compose framing:** the `unslop` and `design-taste-frontend` descriptions
   were rewritten to say they apply to Android Compose screens in this repository, not only
   web pages. The skill bodies remain upstream guidance.
4. **No shipped assets:** no skill files, references, or scripts are packaged in the APK.
   The APK contains only app code, resources, and the Rust JNI library.
5. **Copywriting skill:** `taste-copywriting` is used to keep UI copy honest and plain
   (for example the sync encryption wording and the master-key warning), without marketing
   claims that the code cannot support.

## How the skills were applied in this polish pass

- **brainstorming / writing-plans / executing-plans:** scoped the pass to a non-breaking
  v0.1.0 polish: audit first, fix bugs with regression tests, redesign the existing 17
  screens without changing functionality, then verify.
- **test-driven-development / verification-before-completion:** new Rust regressions were
  written before the MCP and search fixes and run along with the existing 25 tests; every
  claimed result in the final reports corresponds to a command that was actually run.
- **systematic-debugging:** each reported bug was traced to a concrete line/structure
  (ignored Scaffold padding, `fillMaxSize` in a scroll column, singular/plural URI mismatch,
  candidate caps, sibling-per-call `SoundPool`) before editing.
- **unslop / design-taste-frontend:** removed the gradient/glow card treatment, decorative
  `✦` glyph, tracked uppercase section labels, low-contrast hardcoded white graph labels and
  undersized chips; established one flat near-black surface system with a restrained violet
  accent, sentence-case labels, consistent 14 dp surfaces, 48 dp touch targets and
  light/dark semantic colors.
- **taste-copywriting:** corrected misleading labels ("Violet black" theme, "recovery key"
  wording in the lock screen, sync-token storage note).
- **i-have-adhd:** kept the work ordered as concrete next actions with visible verification
  evidence rather than broad speculative redesigns.
