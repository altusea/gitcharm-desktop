#!/usr/bin/env bash
# Creates a clean repository for trying the Interactive Rebase Plan:
# it branches off the demo's feature/color commit and adds four linear commits.
# Usage: scripts/make_rebase_sandbox.sh   (run scripts/make_demo.sh first)
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
SANDBOX="$HERE/demo/rebase-sandbox"
ORIGIN="$HERE/demo/origin/aurora-notes.git"
if [ ! -d "$ORIGIN" ]; then
  echo "Demo origin not found — run scripts/make_demo.sh first." >&2
  exit 1
fi
rm -rf "$SANDBOX"
git clone -q "$ORIGIN" "$SANDBOX"
cd "$SANDBOX"
git config user.name "Alex Rivera"
git config user.email "alex@aurora.dev"
git switch -q -c plan-demo origin/feature/color

printf '\n## Color palette\n\n`render::palette` exposes `HEADING`, `MUTED` and `RESET`.\n' >> docs/architecture.md
GIT_AUTHOR_DATE="2026-12-08T10:00:00+08:00" GIT_COMMITTER_DATE="2026-12-08T10:00:00+08:00" git commit -qam "docs(render): document the palette usage"

printf '\n/// Reset a string using the palette RESET code.\npub fn reset(s: &str) -> String {\n    format!("{}{}{}", super::palette::RESET, s, super::palette::RESET)\n}\n' >> src/render.rs
GIT_AUTHOR_DATE="2026-12-09T11:00:00+08:00" GIT_COMMITTER_DATE="2026-12-09T11:00:00+08:00" git commit -qam "docs(render): document the ANSI palette constants"

printf '\n#[test]\nfn outline_extracts_headings() {\n    let note = aurora_notes::store::Note { title: "T".into(), body: "# One\\nbody\\n## Two\\n".into() };\n    assert_eq!(aurora_notes::render::outline(&note), vec!["One", "Two"]);\n}\n' > tests/render_test.rs
git add tests/render_test.rs
GIT_AUTHOR_DATE="2026-12-10T12:00:00+08:00" GIT_COMMITTER_DATE="2026-12-10T12:00:00+08:00" git commit -qm "test(render): cover outline extraction"

printf '\n- 24-bit terminal colors for headings.\n' >> CHANGELOG.md
GIT_AUTHOR_DATE="2026-12-11T13:00:00+08:00" GIT_COMMITTER_DATE="2026-12-11T13:00:00+08:00" git commit -qam "docs: mention terminal colors in the changelog"

echo "Rebase sandbox ready: $SANDBOX (branch plan-demo, 4 linear commits)"
echo "Base commit: feat(render): add a small 24-bit color palette"
