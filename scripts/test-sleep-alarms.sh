#!/bin/sh
# Regression tests for the Android sleep alarm recurrence, without a device.
set -eu
repo=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
compiler=${KOTLINC:-kotlinc}
output=$(mktemp -d)
trap 'rm -rf "$output"' EXIT HUP INT TERM
"$compiler" \
    "$repo/dioxus/android/kotlin/dev/kofler/timeparagon/sleepalarms/SleepAlarmSchedule.kt" \
    "$repo/dioxus/android/kotlin/dev/kofler/timeparagon/sleepalarms/SleepAlarmRinging.kt" \
    "$repo/dioxus/android/kotlin/dev/kofler/timeparagon/sleepalarms/SleepAlarmVolume.kt" \
    "$repo/dioxus/android/tests/SleepAlarmScheduleTest.kt" \
    -include-runtime -d "$output/tests.jar"
java -jar "$output/tests.jar"
