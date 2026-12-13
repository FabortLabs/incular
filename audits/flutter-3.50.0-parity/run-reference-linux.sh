#!/usr/bin/env bash
set -euo pipefail

usage() {
  printf '%s\n' 'Usage: bash run-reference-linux.sh probe FILE_test.dart' \
    '       CHROME_EXECUTABLE=/path/to/chrome bash run-reference-linux.sh web-probe FILE_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh upstream LIBRARY/FILE_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-raw-keyboard services/raw_keyboard_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-services-binding services/binding_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-text-input services/text_input_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-autocomplete widgets/autocomplete_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-editable widgets/editable_text_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-editable-shortcuts widgets/editable_text_shortcuts_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-semantics widgets/semantics_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-app widgets/app_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-basic widgets/basic_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-image widgets/image_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-html-view widgets/html_element_view_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-selectable widgets/selectable_region_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-system-context-menu widgets/system_context_menu_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-selectable-menu widgets/selectable_region_context_menu_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-focus widgets/focus_traversal_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-paragraph rendering/paragraph_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh web-render-first-frame rendering/first_frame_test.dart "Exact full test name"' \
    '       bash run-reference-linux.sh tooling WIDGET_PREVIEW_FILE_test.dart "Exact full test name" [...]' \
    '       CHROME_EXECUTABLE=/path/to/chrome bash run-reference-linux.sh tooling-integration WIDGET_PREVIEW_FILE_test.dart "Exact full test name"' \
    '       bash run-reference-linux.sh web-scaffold WIDGET_PREVIEW_FILE_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh scaffold WIDGET_PREVIEW_FILE_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh scaffold-cli dtd_services_test.dart "Exact full test name" [...]' \
    '       bash run-reference-linux.sh scaffold-probe FILE_test.dart "Exact full test name" [...]' >&2
  exit 2
}

(( $# >= 2 )) || usage
mode=$1
test_file=$2
shift 2
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
flutter_root="$root/.tmp/flutter"
revision=ab2912035e160d9cad6306df307576da6128ebdb
if [[ $(git -C "$flutter_root" rev-parse HEAD) != "$revision" ]]; then
  printf 'Expected pinned Flutter checkout %s\n' "$revision" >&2
  exit 1
fi

case "$mode" in
  probe)
    (( $# == 0 )) || usage
    [[ "$test_file" =~ ^[a-z0-9_]+_test\.dart$ ]] || usage
    fixture="$audit/reference-probes/test/$test_file"
    ;;
  upstream|web-probe|web-services-binding|web-raw-keyboard|web-text-input|web-autocomplete|web-editable|web-editable-shortcuts|web-semantics|web-app|web-basic|web-image|web-html-view|web-selectable|web-selectable-menu|web-system-context-menu|web-focus|web-paragraph|web-render-first-frame|web-scaffold|tooling|tooling-integration|scaffold|scaffold-cli|scaffold-probe)
    (( $# >= 1 && $# <= 5 )) || usage
    if [[ "$mode" == web-probe ]]; then
      [[ "$test_file" =~ ^[a-z0-9_]+_test\.dart$ ]] || usage
      fixture="$audit/reference-probes/test/$test_file"
    elif [[ "$mode" == tooling-integration ]]; then
      (( $# == 1 )) || usage
      case "$test_file" in
        widget_preview_detection_test.dart|widget_preview_legacy_test.dart|widget_preview_machine_test.dart|widget_preview_pubspec_test.dart|widget_preview_smoke_test.dart) ;;
        *) usage ;;
      esac
      [[ -n ${CHROME_EXECUTABLE:-} && -x ${CHROME_EXECUTABLE:-} ]] || {
        printf '%s\n' 'Set CHROME_EXECUTABLE to an executable Chrome or Chromium browser.' >&2
        exit 1
      }
      tool_root="$flutter_root/packages/flutter_tools"
      fixture="$tool_root/test/integration.shard/$test_file"
    elif [[ "$mode" == tooling ]]; then
      [[ "$test_file" =~ ^([a-z0-9_]+/)*[a-z0-9_]+_test\.dart$ ]] || usage
      tool_root="$flutter_root/packages/flutter_tools"
      case "$test_file" in
        migrations/widget_preview_gitignore_migration_test.dart)
          fixture="$tool_root/test/general.shard/$test_file"
          ;;
        preview_detector_regression_178472_test.dart|widget_preview_test.dart)
          fixture="$tool_root/test/commands.shard/permeable/widget_preview/$test_file"
          ;;
        *)
          fixture="$tool_root/test/commands.shard/hermetic/widget_preview/$test_file"
          ;;
      esac
    elif [[ "$mode" == scaffold-cli ]]; then
      [[ "$test_file" == dtd_services_test.dart ]] || usage
      scaffold_root="$flutter_root/dev/integration_tests/widget_preview_scaffold"
      fixture="$scaffold_root/test/$test_file"
      package_config="$flutter_root/packages/flutter_tools/.dart_tool/package_config.json"
      if [[ ! -f "$package_config" ]]; then
        printf '%s\n' 'Initialize the pinned flutter_tools package first.' >&2
        exit 1
      fi
    elif [[ "$mode" == scaffold || "$mode" == web-scaffold || "$mode" == scaffold-probe ]]; then
      [[ "$test_file" =~ ^[a-z0-9_]+_test\.dart$ ]] || usage
      scaffold_root="$flutter_root/dev/integration_tests/widget_preview_scaffold"
      if [[ "$mode" != scaffold-probe ]]; then
        fixture="$scaffold_root/test/$test_file"
      else
        fixture="$audit/reference-probes/scaffold/$test_file"
      fi
    else
      if [[ "$mode" == web-services-binding && "$test_file" != services/binding_test.dart ]] ||
         [[ "$mode" == web-raw-keyboard && "$test_file" != services/raw_keyboard_test.dart ]] ||
         [[ "$mode" == web-text-input && "$test_file" != services/text_input_test.dart ]] ||
         [[ "$mode" == web-autocomplete && "$test_file" != widgets/autocomplete_test.dart ]] ||
         [[ "$mode" == web-editable && "$test_file" != widgets/editable_text_test.dart ]] ||
         [[ "$mode" == web-editable-shortcuts && "$test_file" != widgets/editable_text_shortcuts_test.dart ]] ||
         [[ "$mode" == web-semantics && "$test_file" != widgets/semantics_test.dart ]] ||
         [[ "$mode" == web-app && "$test_file" != widgets/app_test.dart ]] ||
         [[ "$mode" == web-basic && "$test_file" != widgets/basic_test.dart ]] ||
         [[ "$mode" == web-image && "$test_file" != widgets/image_test.dart ]] ||
         [[ "$mode" == web-html-view && "$test_file" != widgets/html_element_view_test.dart ]] ||
         [[ "$mode" == web-selectable && "$test_file" != widgets/selectable_region_test.dart ]] ||
         [[ "$mode" == web-system-context-menu && "$test_file" != widgets/system_context_menu_test.dart ]] || \
         [[ "$mode" == web-selectable-menu && "$test_file" != widgets/selectable_region_context_menu_test.dart ]] ||
         [[ "$mode" == web-paragraph && "$test_file" != rendering/paragraph_test.dart ]] ||
         [[ "$mode" == web-render-first-frame && "$test_file" != rendering/first_frame_test.dart ]] ||
         [[ "$mode" == web-focus && "$test_file" != widgets/focus_traversal_test.dart ]]; then
        usage
      fi
      [[ "$test_file" =~ ^(animation|foundation|gestures|painting|physics|rendering|scheduler|semantics|services|widget_previews|widgets)/([a-z0-9_]+/)*[a-z0-9_]+_test\.dart$ ]] || usage
      fixture="$flutter_root/packages/flutter/test/$test_file"
    fi
    pattern=$(python3 - "$@" <<'PY'
import re
import sys

names = sys.argv[1:]
if any(not name.strip() for name in names):
    raise SystemExit("Give exact test names, including group prefixes.")
# Repeated names select distinct registrations with the same full name.
# The result check below still requires an exact count for each name.
print("^(?:" + "|".join(map(re.escape, dict.fromkeys(names))) + ")$")
PY
    )
    ;;
  *) usage ;;
esac
[[ -f "$fixture" ]] || { printf 'Unknown test: %s\n' "$fixture" >&2; exit 1; }

# A pre-resolved project avoids package solving for a shallow SDK
# checkout. Never accept a package config pointing at a different SDK.
if [[ "$mode" == probe && -v INCULAR_REFERENCE_PROBE_PROJECT ]]; then
  reference=$(cd -- "$INCULAR_REFERENCE_PROBE_PROJECT" && pwd -P)
  python3 - "$reference/.dart_tool/package_config.json" "$flutter_root" <<'CONFIG'
import json
from pathlib import Path
import sys
from urllib.parse import unquote, urljoin, urlsplit

config = Path(sys.argv[1]).resolve()
root = Path(sys.argv[2]).resolve()
packages = {p["name"]: p for p in json.loads(config.read_bytes())["packages"]}
for name in ("flutter", "flutter_test"):
    uri = urlsplit(urljoin(config.as_uri(), packages[name]["rootUri"]))
    resolved = Path(unquote(uri.path)).resolve()
    if uri.scheme != "file" or resolved != root / "packages" / name:
        raise SystemExit(f"{name} does not point to pinned Flutter: {resolved}")
CONFIG
  if [[ -d "$audit/reference-probes/fixtures/${test_file%.dart}" ]]; then
    printf '%s\n' 'Pre-resolved probe projects do not yet support extra fixture assets.' >&2
    exit 1
  fi
  mkdir -p "$reference/test"
  cp -- "$fixture" "$reference/test/$test_file"
  cd "$reference"
  CI=true FLUTTER_SUPPRESS_ANALYTICS=true DART_SUPPRESS_ANALYTICS=1 \
    exec nice -n 12 "$flutter_root/bin/flutter" test --no-pub --concurrency=1 --reporter expanded "test/$test_file"
fi

scratch_root="$root/.tmp/flutter350-full-audit"
mkdir -p "$scratch_root"
scratch=$(mktemp -d "$scratch_root/linux-${mode}-XXXXXXXX")
if [[ "$mode" == probe || "$mode" == web-probe ]]; then
  mkdir "$scratch/test"
  cp -- "$audit/reference-probes/pubspec.yaml" "$scratch/pubspec.yaml"
  cp -- "$fixture" "$scratch/test/$test_file"
  fixture_assets="$audit/reference-probes/fixtures/${test_file%.dart}"
  if [[ -d "$fixture_assets" ]]; then
    cp -R -- "$fixture_assets" "$scratch/fixtures"
  fi
  fixture="test/$test_file"
elif [[ "$mode" == scaffold-cli ]]; then
  cat > "$scratch/pubspec.yaml" <<'YAML'
name: incular_preview_dtd_reference
publish_to: none
environment:
  sdk: ^3.13.0-0
dependencies:
  flutter:
    sdk: flutter
dev_dependencies:
  flutter_test:
    sdk: flutter
YAML
elif [[ "$mode" == scaffold || "$mode" == web-scaffold || "$mode" == scaffold-probe ]]; then
  cp -R -- "$scaffold_root/lib" "$scaffold_root/test" "$scratch/"
  if [[ "$mode" == scaffold-probe ]]; then
    cp -- "$fixture" "$scratch/test/$test_file"
  fi
  # Widget tests do not need the CLI's separate Dart process or its pinned
  # host-native dependencies. Fixtures importing CLI internals are not
  # runnable through this isolated widget-test package.
  if grep -q 'package:flutter_tools/' "$fixture"; then
    printf '%s\n' 'This fixture requires Flutter CLI tooling dependencies.' >&2
    exit 1
  fi
  python3 - "$scaffold_root/pubspec.yaml" > "$scratch/pubspec.yaml" <<'PYTHON'
from pathlib import Path
import sys

manifest = Path(sys.argv[1]).read_text(encoding="utf-8")
manifest = manifest.replace("resolution: workspace\n", "")
manifest = manifest.replace("  flutter_tools:\n    path: ../../../packages/flutter_tools/\n", "")
print(manifest)
PYTHON
  fixture="test/$test_file"
elif [[ "$mode" == upstream || "$mode" == web-* ]]; then
  python3 - "$flutter_root/packages/flutter_goldens" > "$scratch/pubspec.yaml" <<'PY'
import json
import sys

print("""name: incular_upstream_reference_probe
publish_to: none
environment:
  sdk: ^3.13.0-0
dependencies:
  flutter:
    sdk: flutter
dev_dependencies:
  flutter_test:
    sdk: flutter
  flutter_goldens:
    path: """ + json.dumps(sys.argv[1]))
PY
  if [[ "$mode" == web-selectable-menu || "$mode" == web-html-view ]]; then
    # Pinned flutter/pubspec.lock dependency for the unchanged DOM fixture.
    printf '  web: 1.1.1\n' >> "$scratch/pubspec.yaml"
  fi
  if [[ "$mode" == web-* ]]; then
    # The browser compiler cannot import tests outside its package root.
    # Copy only this fixture and its pinned local helper/config files.
    source_root="$flutter_root/packages/flutter/test"
    destination="$scratch/test/${test_file%/*}"
    mkdir -p "$destination"
    if [[ "$mode" == web-services-binding || "$mode" == web-raw-keyboard || "$mode" == web-render-first-frame ]]; then
      cp -- "$fixture" "$destination/"
    elif [[ "$mode" == web-text-input ]]; then
      cp "$fixture" "$source_root/services/text_input_utils.dart" "$destination/"
    elif [[ "$mode" == web-editable-shortcuts ]]; then
      cp "$fixture" "$source_root/widgets/"{clipboard_utils,keyboard_utils}.dart "$destination/"
    elif [[ "$mode" == web-autocomplete ]]; then
      cp "$fixture" "$source_root/widgets/"{editable_text_tester,list_tile_tester,multi_view_testing}.dart "$destination/"
    elif [[ "$mode" == web-editable ]]; then
      cp "$fixture" "$source_root/widgets/"{clipboard_utils,editable_text_tester,editable_text_utils,live_text_utils,semantics_tester}.dart "$destination/"
    elif [[ "$mode" == web-selectable ]]; then
      cp "$fixture" "$source_root/widgets/"{button_tester,clipboard_utils,editable_text_tester,keyboard_utils,process_text_utils,semantics_tester,test_page_tester}.dart "$destination/"
    elif [[ "$mode" == web-system-context-menu ]]; then
      cp "$fixture" "$source_root/widgets/editable_text_tester.dart" "$destination/"
      cp "$source_root/system_context_menu_utils.dart" "$scratch/test/"
    elif [[ "$mode" == web-selectable-menu ]]; then
      cp "$fixture" "$source_root/widgets/"{editable_text_tester,web_platform_view_registry_utils}.dart "$destination/"
    elif [[ "$mode" == web-image ]]; then
      cp "$fixture" "$source_root/widgets/semantics_tester.dart" "$destination/"
      cp "$source_root/image_data.dart" "$scratch/test/"
    elif [[ "$mode" == web-html-view ]]; then
      cp "$fixture" "$source_root/widgets/web_platform_view_registry_utils.dart" "$destination/"
    elif [[ "$mode" == web-app ]]; then
      cp "$fixture" "$source_root/widgets/test_page_tester.dart" "$destination/"
    elif [[ "$mode" == web-focus ]]; then
      cp "$fixture" "$source_root/widgets/"{button_tester,semantics_tester,test_page_tester,utils}.dart "$destination/"
    elif [[ "$mode" == web-semantics ]]; then
      cp "$fixture" "$source_root/widgets/"{button_tester,semantics_tester}.dart "$destination/"
    elif [[ "$mode" == web-paragraph ]]; then
      cp "$fixture" "$source_root/rendering/rendering_tester.dart" "$destination/"
    else
      cp "$fixture" "$source_root/widgets/button_tester.dart" "$destination/"
    fi
    cp "$source_root/flutter_test_config.dart" "$source_root"/_goldens_{io,web}.dart "$scratch/test/"
    cmp "$fixture" "$scratch/test/$test_file"
    fixture="test/$test_file"
  fi
fi

printf 'Pinned reference run: %s\n' "$scratch"
export CI=true FLUTTER_SUPPRESS_ANALYTICS=true
flutter="$flutter_root/bin/flutter"
pub_args=(--offline)
if [[ ${INCULAR_BOOTSTRAP_PUB:-0} == 1 ]]; then
  pub_args=()
fi
cd "$scratch"
if [[ "$mode" == tooling || "$mode" == tooling-integration ]]; then
  package_config="$tool_root/.dart_tool/package_config.json"
  if [[ ! -f "$package_config" ]]; then
    printf '%s\n' 'Initialize the pinned flutter_tools package and its Dart test dependencies first.' >&2
    exit 1
  fi
  runner=$(python3 - "$package_config" <<'CONFIG'
import json
from pathlib import Path
import sys
from urllib.parse import unquote, urlparse

config = Path(sys.argv[1])
for package in json.loads(config.read_text(encoding="utf-8"))["packages"]:
    if package["name"] == "test":
        uri = urlparse(package["rootUri"])
        path = Path(unquote(uri.path))
        print((path if uri.scheme else config.parent / path) / "bin/test.dart")
        break
else:
    raise SystemExit("Missing test package in the pinned flutter_tools package config")
CONFIG
  )
  (
    cd "$tool_root"
    export FLUTTER_ROOT="$flutter_root"
    deadline=()
    if [[ "$mode" == tooling-integration ]]; then
      export FLUTTER_SKIP_UPDATE_CHECK=true
      deadline=(timeout --kill-after=15s 240s)
    fi
    "${deadline[@]}" "$flutter_root/bin/cache/dart-sdk/bin/dart" --packages="$package_config" "$runner" \
      --concurrency=1 --reporter expanded --name "$pattern" "$fixture"
  ) 2>&1 | tee result.log
else
  if ! "$flutter" pub get "${pub_args[@]}" > pub.log 2>&1; then
    cat pub.log >&2
    exit 1
  fi
  if [[ "$mode" == scaffold-cli ]]; then
    # The preview DTD fixture needs both the Flutter test engine (for
    # framework listenables) and the pinned CLI packages (for the real
    # daemon). Resolve relative URIs at their original configs, then
    # overlay newer tool packages without modifying either checkout.
    python3 - .dart_tool/package_config.json "$package_config" "$scaffold_root" <<'CONFIG'
import json
import sys
from pathlib import Path
from urllib.parse import urljoin

framework, cli, scaffold = map(Path, sys.argv[1:])
combined = {}
for path in (framework, cli):
    source = json.loads(path.read_text(encoding="utf-8"))
    for package in source["packages"]:
        package["rootUri"] = urljoin(path.resolve().as_uri(), package["rootUri"])
        combined[package["name"]] = package
combined["widget_preview_scaffold"] = {
    "name": "widget_preview_scaffold",
    "rootUri": scaffold.resolve().as_uri() + "/",
    "packageUri": "lib/",
    "languageVersion": "3.12",
}
framework.write_text(
    json.dumps({"configVersion": 2, "packages": list(combined.values())}),
    encoding="utf-8",
)
CONFIG
    export FLUTTER_ROOT="$flutter_root"
  fi

  test_args=(--no-pub --concurrency=1 --reporter expanded)
  if [[ "$mode" == web-* ]]; then
    test_args=(--no-pub --platform chrome --reporter expanded)
  fi
  if [[ "$mode" == upstream || "$mode" == web-* || "$mode" == scaffold || "$mode" == scaffold-cli || "$mode" == scaffold-probe ]]; then
    test_args+=(--name "$pattern")
  fi
  "$flutter" test "${test_args[@]}" "$fixture" 2>&1 | tee result.log
fi
if [[ "$mode" != probe ]]; then
  python3 - "$@" <<'PY'
from collections import Counter
from pathlib import Path
import re
import sys

expected = Counter(sys.argv[1:])
reported = []
for line in Path("result.log").read_text(encoding="utf-8").splitlines():
    match = re.fullmatch(r"\d+:\d+ \+\d+(?: ~\d+)?: (.+)", line)
    if not match:
        continue
    name = match[1]
    if name.startswith("loading ") or name in {"All tests passed!", "All tests skipped."}:
        continue
    # Expanded reporting prefixes group lifecycle hooks with the group path.
    # A requested test whose literal name ends this way still counts.
    if name not in expected and re.fullmatch(r"(?:.* )?\((?:setUpAll|tearDownAll)\)", name):
        continue
    reported.append(name)
if Counter(reported) != expected:
    raise SystemExit(f"Selected test names do not match the reporter: {reported!r}")
PY
fi

# Logs and source probes are the evidence. Don't accumulate a compiled
# Dart kernel for every successful isolated reference runner invocation.
if [[ "$mode" != tooling && "$mode" != tooling-integration && ${INCULAR_AUDIT_KEEP_DART_BUILD:-0} != 1 ]]; then
  rm -rf -- "$scratch/build"
fi
