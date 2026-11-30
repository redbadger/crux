# Shared justfile helpers for Crux.
# Import with: mod lib '../lib.just' (adjust path as needed)

set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

boltffi_version := "0.32.1"

# Minimum Binaryen release providing --enable-bulk-memory-opt, which BoltFFI passes
binaryen_version := "123"

# facet is pinned exactly, and every pin must agree. facet_generate depends on
# `facet =<this>`, so the two are locked together; a partial bump puts two
# facet_core versions in one graph and fails with `Facet<'_> is not satisfied`
# rather than as a version conflict.
facet_version := "0.46.5"

# The Kotlin compiler that the `build` workflow installs, so that the tests
# compile the generated Kotlin, and do not skip it. The runner image has its
# own Kotlin, but that Kotlin is not pinned and changes with the image. CI
# installs this release and puts it first on PATH.
kotlin_version := "2.4.21"

# kotlinx-coroutines, on which the generated Kotlin package depends. `Core`
# uses CoroutineScope, launch and StateFlow, and none of them are in the
# standard library. The generator is the source of truth
# (KOTLIN_COROUTINES_VERSION in crux_core). This pin makes sure that the
# Android shells and the jar that CI fetches for the tests name the version
# that the generated build.gradle.kts requests.
kotlinx_coroutines_version := "1.10.2"

# Check if a tool is installed, report status (does not fail build)
[no-cd]
[unix]
[script('bash')]
check-tool tool install_cmd:
    if command -v {{ tool }} >/dev/null 2>&1; then
        echo '  ✓ {{ tool }}'
    else
        echo '  {{ style("error") }}✗ {{ tool }}{{ NORMAL }} — install with: {{ install_cmd }}'
    fi

[no-cd]
[windows]
check-tool tool install_cmd:
    @if (Get-Command "{{ tool }}" -ErrorAction SilentlyContinue) { \
        Write-Host '  ✓ {{ tool }}' \
    } else { \
        Write-Host '  {{ style("error") }}✗ {{ tool }}{{ NORMAL }} — install with: {{ install_cmd }}' \
    }

# Check if a tool is installed, report status, and fail if missing
[no-cd]
[unix]
[script('bash')]
require-tool tool install_cmd:
    if command -v {{ tool }} >/dev/null 2>&1; then
        echo '  ✓ {{ tool }}'
    else
        echo '  {{ style("error") }}✗ {{ tool }}{{ NORMAL }} — install with: {{ install_cmd }}'
        exit 1
    fi

[no-cd]
[windows]
require-tool tool install_cmd:
    @if (Get-Command "{{ tool }}" -ErrorAction SilentlyContinue) { \
        Write-Host '  ✓ {{ tool }}' \
    } else { \
        Write-Host '  {{ style("error") }}✗ {{ tool }}{{ NORMAL }} — install with: {{ install_cmd }}' ; \
        exit 1 \
    }

# Check that the installed BoltFFI CLI matches the version used by the examples
[no-cd]
[unix]
[script('bash')]
check-boltffi:
    install_cmd="cargo install boltffi_cli --version '={{ boltffi_version }}' --locked"
    if ! command -v boltffi >/dev/null 2>&1; then
        echo "  {{ style("error") }}✗ boltffi{{ NORMAL }} — install with: $install_cmd"
        exit 0
    fi
    actual=$(boltffi --version 2>/dev/null | head -n 1)
    expected="boltffi {{ boltffi_version }}"
    if [ "$actual" = "$expected" ]; then
        echo "  ✓ $actual"
    else
        if [ -z "$actual" ]; then actual='boltffi (unknown version)'; fi
        echo "  {{ style("error") }}✗ $actual{{ NORMAL }} — expected $expected; install with: $install_cmd"
    fi

[no-cd]
[windows]
check-boltffi:
    @$install_cmd = "cargo install boltffi_cli --version '={{ boltffi_version }}' --locked" ; \
    if (!(Get-Command boltffi -ErrorAction SilentlyContinue)) { \
        Write-Host "  {{ style("error") }}✗ boltffi{{ NORMAL }} — install with: $install_cmd" ; \
        exit 0 \
    } ; \
    $actual = & boltffi --version 2>$null | Select-Object -First 1 ; \
    $expected = "boltffi {{ boltffi_version }}" ; \
    if ($actual -eq $expected) { \
        Write-Host "  ✓ $actual" \
    } else { \
        if (-not $actual) { $actual = 'boltffi (unknown version)' } ; \
        Write-Host "  {{ style("error") }}✗ $actual{{ NORMAL }} — expected $expected; install with: $install_cmd" \
    }

# Check if a file exists, report status (does not fail build)
[no-cd]
[unix]
[script('bash')]
check-file file setup_cmd:
    if [ -f {{ file }} ]; then
        echo '  ✓ {{ file }}'
    else
        echo '  {{ style("error") }}✗ {{ file }}{{ NORMAL }} — create with: {{ setup_cmd }}'
    fi

[no-cd]
[windows]
check-file file setup_cmd:
    @if (Test-Path "{{ file }}" -PathType Leaf) { \
        Write-Host '  ✓ {{ file }}' \
    } else { \
        Write-Host '  {{ style("error") }}✗ {{ file }}{{ NORMAL }} — create with: {{ setup_cmd }}' \
    }

# Check if a Rust target is installed
[no-cd]
[unix]
[script('bash')]
check-rust-target target:
    if rustup target list --installed 2>/dev/null | grep -q '{{ target }}'; then
        echo '  ✓ {{ target }}'
    else
        echo '  {{ style("error") }}✗ {{ target }}{{ NORMAL }} — install with: rustup target add {{ target }}'
    fi

[no-cd]
[windows]
check-rust-target target:
    @if ((rustup target list --installed 2>$null) -like '*{{ target }}*') { \
        Write-Host '  ✓ {{ target }}' \
    } else { \
        Write-Host '  {{ style("error") }}✗ {{ target }}{{ NORMAL }} — install with: rustup target add {{ target }}' \
    }

# (internal) check java version is between 17 and 24
[no-cd]
[unix]
[script('bash')]
_check-java-version:
    if ! command -v java >/dev/null 2>&1; then exit 0; fi
    ver=$(java -version 2>&1 | head -1 | sed -E 's/.*"([0-9]+).*/\1/')
    if [ "$ver" -ge 17 ] && [ "$ver" -le 24 ] 2>/dev/null; then
        echo "  ✓ java version $ver (17–24)"
    else
        echo "  {{ style("error") }}✗ java version $ver — need 17–24 (Gradle does not support 25+){{ NORMAL }}"
    fi

[no-cd]
[windows]
_check-java-version:
    @if (!(Get-Command java -ErrorAction SilentlyContinue)) { exit 0 } ; \
    $ver_str = & java -version 2>&1 | Select-Object -First 1 ; \
    if ($ver_str -match '"([0-9]+)') { \
        $ver = [int]$Matches[1] ; \
        if ($ver -ge 17 -and $ver -le 24) { \
            Write-Host "  ✓ java version $ver (17–24)" \
        } else { \
            Write-Host "  {{ style("error") }}✗ java version $ver — need 17–24 (Gradle does not support 25+){{ NORMAL }}" \
        } \
    } else { \
        Write-Host "  {{ style("error") }}✗ Could not parse java version from: $ver_str{{ NORMAL }}" \
    }

# (internal) check Binaryen's wasm-opt is new enough for BoltFFI
[no-cd]
[unix]
[script('bash')]
_check-wasm-opt-version:
    if ! command -v wasm-opt >/dev/null 2>&1; then exit 0; fi
    ver=$(wasm-opt --version 2>/dev/null | head -n 1 | sed -E 's/.*version ([0-9]+).*/\1/')
    if [ "$ver" -ge {{ binaryen_version }} ] 2>/dev/null; then
        echo "  ✓ wasm-opt version $ver (>= {{ binaryen_version }})"
    else
        echo "  {{ style("error") }}✗ wasm-opt version $ver — need {{ binaryen_version }}+ (BoltFFI passes --enable-bulk-memory-opt, added in Binaryen {{ binaryen_version }}){{ NORMAL }}"
    fi

[no-cd]
[windows]
_check-wasm-opt-version:
    @if (!(Get-Command wasm-opt -ErrorAction SilentlyContinue)) { exit 0 } ; \
    $ver_str = & wasm-opt --version 2>$null | Select-Object -First 1 ; \
    if ($ver_str -match 'version ([0-9]+)') { \
        $ver = [int]$Matches[1] ; \
        if ($ver -ge {{ binaryen_version }}) { \
            Write-Host "  ✓ wasm-opt version $ver (>= {{ binaryen_version }})" \
        } else { \
            Write-Host "  {{ style("error") }}✗ wasm-opt version $ver — need {{ binaryen_version }}+ (BoltFFI passes --enable-bulk-memory-opt, added in Binaryen {{ binaryen_version }}){{ NORMAL }}" \
        } \
    } else { \
        Write-Host "  {{ style("error") }}✗ Could not parse wasm-opt version from: $ver_str{{ NORMAL }}" \
    }

# Check tools for Apple shells
[no-cd]
check-apple:
    @just lib::check-tool cargo "https://rustup.rs"
    @just lib::check-boltffi
    @just lib::check-tool xcodegen "brew install xcodegen"
    @just lib::check-tool xcodebuild "install Xcode from the App Store"
    @just lib::check-tool xcrun "xcode-select --install"
    @just lib::check-tool swiftlint "brew install swiftlint"
    @just lib::check-rust-target aarch64-apple-ios
    @just lib::check-rust-target aarch64-apple-ios-sim
    @just lib::check-rust-target x86_64-apple-ios

# Check tools for Windows / WinUI3 shells
[no-cd]
[windows]
check-windows:
    @just lib::check-tool cargo "https://rustup.rs"
    @just lib::check-boltffi
    @just lib::check-tool dotnet "install the .NET 10 SDK: https://dotnet.microsoft.com/download"
    @just lib::_check-vswhere
    @just lib::check-rust-target x86_64-pc-windows-msvc
    @just lib::check-rust-target aarch64-pc-windows-msvc

# (internal) check for Visual Studio via vswhere at its canonical install path.
# Windows-only: there is no [unix] variant because the check is meaningless off
# Windows, and [unix] excludes Windows (the attribute keys off just's target OS,
# not the interpreter, so a bash variant could never run where it matters).
[no-cd]
[windows]
_check-vswhere:
    @if (Test-Path "C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe" -PathType Leaf) { \
        Write-Host '  ✓ Visual Studio (vswhere)' \
    } else { \
        Write-Host '  {{ style("error") }}✗ Visual Studio vswhere{{ NORMAL }} — install Visual Studio 2022+ with the Windows App SDK workload' \
    }

# Check tools for Android shells
[no-cd]
check-android:
    @just lib::check-tool cargo "https://rustup.rs"
    @just lib::check-boltffi
    @just lib::check-tool rustup "https://rustup.rs"
    @just lib::check-tool java "install JDK 17+"
    @just lib::_check-java-version
    @just lib::check-tool python3 "install Python 3"
    @just lib::check-tool sdkmanager "install Android SDK command-line tools"
    @just lib::check-rust-target aarch64-linux-android
    @just lib::check-rust-target x86_64-linux-android
    @just lib::check-rust-target armv7-linux-androideabi
    @just lib::check-rust-target i686-linux-android

# Check tools for web shells using BoltFFI WASM packages (nextjs, react-router)
[no-cd]
check-web-wasm:
    @just lib::check-tool cargo "https://rustup.rs"
    @just lib::check-boltffi
    @just lib::check-tool wasm-opt "install Binaryen: brew install binaryen"
    @just lib::_check-wasm-opt-version
    @just lib::check-tool node "https://nodejs.org"
    @just lib::check-tool pnpm "npm install -g pnpm"
    @just lib::check-rust-target wasm32-unknown-unknown

# Check tools for web shells using trunk (leptos, yew)
[no-cd]
check-web-trunk:
    @just lib::check-tool cargo "https://rustup.rs"
    @just lib::check-tool trunk "cargo install trunk"
    @just lib::check-rust-target wasm32-unknown-unknown

# Open the current directory in Android Studio
[no-cd]
[unix]
open-android-studio:
    echo '{{ style("command") }}open:{{ NORMAL }}'
    open -b com.google.android.studio .

[no-cd]
[windows]
open-android-studio:
    @echo '{{ style("command") }}open:{{ NORMAL }}'
    studio64 .

# Run a dev server in the foreground, and open its URL in the browser when the
# server answers. The command must accept `--port <port>`. The port is $PORT,
# or else the first free port from 3000.
[no-cd]
[unix]
[script('bash')]
serve-and-open +command:
    set -euo pipefail
    in_use() {
        if command -v lsof >/dev/null 2>&1; then
            lsof -nP -iTCP:"$1" -sTCP:LISTEN >/dev/null 2>&1
        else
            (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null
        fi
    }
    port="${PORT:-}"
    if [ -z "$port" ]; then
        port=3000
        while in_use "$port"; do port=$((port + 1)); done
    fi
    url="http://localhost:$port"
    if [ "$(uname)" = Darwin ]; then opener=open; else opener=xdg-open; fi
    (
        until curl -s -o /dev/null "$url"; do sleep 1; done
        echo "  Opening $url"
        "$opener" "$url"
    ) &
    waiter=$!
    trap 'kill "$waiter" 2>/dev/null || true' EXIT
    {{ command }} --port "$port"

[no-cd]
[windows]
[script('powershell')]
serve-and-open +command:
    $port = if ($env:PORT) { [int]$env:PORT } else { 3000 }
    if (-not $env:PORT) {
        while (Get-NetTCPConnection -State Listen -LocalPort $port -ErrorAction SilentlyContinue) { $port++ }
    }
    $url = "http://localhost:$port"
    $waiter = Start-Job -ArgumentList $url -ScriptBlock {
        param($url)
        while ($true) {
            try { Invoke-WebRequest $url -UseBasicParsing -TimeoutSec 120 | Out-Null; break }
            catch { if ($_.Exception.Response) { break } ; Start-Sleep -Seconds 1 }
        }
        Start-Process $url
    }
    try {
        {{ command }} --port $port
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } finally {
        Stop-Job $waiter
        Remove-Job $waiter -Force
    }

# Build an iOS app for the iOS Simulator, then install and start it there.
# Set SIMULATOR to a device name or UDID to choose the simulator. If SIMULATOR
# is not set, the recipe uses a booted iPhone. If no iPhone is booted, it uses
# an iPhone on the newest iOS runtime, and prefers "iPhone <N> Pro".
[no-cd]
[macos]
[script('bash')]
run-ios-simulator project scheme:
    set -euo pipefail
    pick='
      [.devices | to_entries[]
        | select(.key | test("SimRuntime\\.iOS-"))
        | (.key | capture("iOS-(?<v>[0-9-]+)$").v | split("-") | map(tonumber)) as $ver
        | .value[]
        | . + {ver: $ver, runtime: ("iOS " + ($ver | map(tostring) | join("."))),
               n: ((.name | capture("^iPhone (?<n>[0-9]+)").n | tonumber) // 0)}]
      | sort_by(.ver) | reverse
      | (if $want != "" then
           (map(select(.udid == $want or .name == $want)) | first | select(. != null)
             | . + {why: "SIMULATOR is set"})
         else
           (map(select(.state == "Booted" and (.name | startswith("iPhone")))) | first
             | select(. != null) | . + {why: "it is already booted"})
           // ((map(.ver) | max) as $top
               | map(select(.ver == $top and (.name | startswith("iPhone")))) as $new
               | ($new | map(select(.name | test("^iPhone [0-9]+ Pro$"))) | max_by(.n)
                   | select(. != null)
                   | . + {why: "it is the newest iPhone Pro on the newest iOS runtime"})
                 // ($new | map(select(.n > 0))
                   | sort_by([.n, (.name | test("^iPhone [0-9]+$"))]) | last
                   | select(. != null)
                   | . + {why: "it is the newest numbered iPhone on the newest iOS runtime"})
                 // ($new | first | select(. != null)
                   | . + {why: "it is an iPhone on the newest iOS runtime"}))
         end)
      | select(. != null)
      | [.udid, .name, .runtime, .state, .why] | @tsv'
    choice=$(xcrun simctl list devices available --json | jq -r --arg want "${SIMULATOR:-}" "$pick")
    if [ -z "$choice" ]; then
        if [ -n "${SIMULATOR:-}" ]; then
            echo "{{ style("error") }}No available iOS simulator has the name or UDID '$SIMULATOR'.{{ NORMAL }}"
        else
            echo "{{ style("error") }}No iPhone simulator is available. Add one in Xcode (Window > Devices and Simulators).{{ NORMAL }}"
        fi
        exit 1
    fi
    IFS=$'\t' read -r udid name runtime state why <<<"$choice"
    echo "  Simulator: $name ($runtime, $udid), because $why"
    if [ "$state" != Booted ]; then xcrun simctl boot "$udid"; fi
    # Xcode 27 replaces Simulator.app with DeviceHub.app
    apps="$(xcode-select -p)/../Applications"
    if [ -d "$apps/Simulator.app" ]; then open "$apps/Simulator.app"; else open "$apps/DeviceHub.app"; fi
    xcodebuild \
        -project {{ project }} \
        -scheme {{ scheme }} \
        -configuration Debug \
        -destination "id=$udid" \
        -derivedDataPath build \
        -skipPackagePluginValidation \
        build
    app=$(find build/Build/Products/Debug-iphonesimulator -maxdepth 1 -name '*.app' | head -n 1)
    bundle_id=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Info.plist")
    xcrun simctl bootstatus "$udid" >/dev/null
    xcrun simctl install "$udid" "$app"
    xcrun simctl launch "$udid" "$bundle_id"

# Install the debug build of an Android app on each attached device, and start
# the app on each one. If no device is attached, start an emulator first. Set
# AVD to choose the Android Virtual Device. The default is the first AVD that
# `emulator -list-avds` shows.
[no-cd]
[unix]
[script('bash')]
run-android app_id:
    set -euo pipefail
    sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}"
    if [ -z "$sdk" ]; then
        if [ "$(uname)" = Darwin ]; then sdk="$HOME/Library/Android/sdk"; else sdk="$HOME/Android/Sdk"; fi
    fi
    adb="$sdk/platform-tools/adb"
    if [ ! -x "$adb" ]; then adb=adb; fi
    emulator="$sdk/emulator/emulator"
    if ! "$adb" devices | grep -qE '[[:space:]]device$'; then
        avd="${AVD:-$("$emulator" -list-avds | grep -v '^INFO' | head -n 1 || true)}"
        if [ -z "$avd" ]; then
            echo "{{ style("error") }}No Android Virtual Device found. Create one in Android Studio, or set AVD.{{ NORMAL }}"
            exit 1
        fi
        log="${TMPDIR:-/tmp}/crux-emulator-$avd.log"
        echo "  Starting emulator $avd (log: $log)"
        # The emulator ignores Ctrl-C, so that it continues to run after this recipe
        (trap '' INT; exec "$emulator" -avd "$avd" </dev/null >"$log" 2>&1) &
        emulator_pid=$!
        tries=0
        until [ "$("$adb" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ]; do
            if ! kill -0 "$emulator_pid" 2>/dev/null; then
                echo "{{ style("error") }}The emulator stopped. See $log.{{ NORMAL }}"
                exit 1
            fi
            tries=$((tries + 1))
            if [ "$tries" -gt 150 ]; then
                echo "{{ style("error") }}The emulator did not boot in 5 minutes. See $log.{{ NORMAL }}"
                exit 1
            fi
            sleep 2
        done
    fi
    ./gradlew --no-daemon :app:installDebug
    # `adb` needs `-s` when more than one device is attached.
    for serial in $("$adb" devices | awk 'NR > 1 && $2 == "device" { print $1 }'); do
        "$adb" -s "$serial" shell monkey -p {{ app_id }} -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1
    done

[no-cd]
[windows]
[script('powershell')]
run-android app_id:
    $sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } elseif ($env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT } else { Join-Path $env:LOCALAPPDATA 'Android\Sdk' }
    $adb = Join-Path $sdk 'platform-tools\adb.exe'
    $emulator = Join-Path $sdk 'emulator\emulator.exe'
    if (-not ((& $adb devices) -match '\sdevice$')) {
        $avd = if ($env:AVD) { $env:AVD } else { & $emulator -list-avds | Where-Object { $_ -and $_ -notmatch '^INFO' } | Select-Object -First 1 }
        if (-not $avd) {
            Write-Host "{{ style("error") }}No Android Virtual Device found. Create one in Android Studio, or set AVD.{{ NORMAL }}"
            exit 1
        }
        Write-Host "  Starting emulator $avd"
        $process = Start-Process -FilePath $emulator -ArgumentList '-avd', $avd -PassThru
        $deadline = (Get-Date).AddMinutes(5)
        while ((((& $adb shell getprop sys.boot_completed 2>$null) -join '').Trim()) -ne '1') {
            if ($process.HasExited) {
                Write-Host "{{ style("error") }}The emulator stopped.{{ NORMAL }}"
                exit 1
            }
            if ((Get-Date) -gt $deadline) {
                Write-Host "{{ style("error") }}The emulator did not boot in 5 minutes.{{ NORMAL }}"
                exit 1
            }
            Start-Sleep -Seconds 2
        }
    }
    .\gradlew.bat --no-daemon :app:installDebug
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    # `adb` needs `-s` when more than one device is attached.
    $serials = & $adb devices | Select-Object -Skip 1 | Where-Object { $_ -match '\sdevice$' } | ForEach-Object { ($_ -split '\s+')[0] }
    foreach ($serial in $serials) {
        & $adb -s $serial shell monkey -p {{ app_id }} -c android.intent.category.LAUNCHER 1 | Out-Null
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

# Check tools for shared crate
[no-cd]
check-shared:
    @just lib::check-tool cargo "https://rustup.rs"
    @just lib::check-tool cargo-nextest "cargo install cargo-nextest"
