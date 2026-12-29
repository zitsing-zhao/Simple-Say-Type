#!/usr/bin/env bash
# Git Bash. Uses only this worktree's existing dependencies and target.
set -eu
cd "$(dirname "$0")/../../../client/src-tauri"
export PATH="$HOME/.cargo/bin:/c/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools/Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin:$PATH"
export CARGO_TARGET_DIR="$(cd ../.. && pwd -W)/target" CARGO_BUILD_JOBS=5
export CARGO_NET_OFFLINE=true npm_config_offline=true
export SST_TEST_APP_ID=com.simplesaytype.e2e SST_TEST_AI_URL=http://127.0.0.1:8978
git diff --quiet -- Cargo.toml gen/schemas || { echo "Preserve your local schema/manifest edits first" >&2; exit 1; }
trap 'git restore --worktree -- Cargo.toml gen/schemas' EXIT
npx --prefix .. tauri build --no-bundle --config '{"identifier":"com.simplesaytype.e2e","productName":"Simple Say Type E2E"}'
