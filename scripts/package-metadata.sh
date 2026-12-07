#!/usr/bin/env bash
# Source from a build/verification script after ROOT points to this checkout.
# APKBUILD is parsed as data by the shared Python reader, never sourced as shell.
alcard_package() {
    python3 "$ROOT/tools/package_metadata.py" "$@"
}

# Capture a failed metadata lookup before mapfile, instead of losing its status
# through process substitution. Call with an array name, followed by CLI args.
alcard_package_array() {
    local array_name="$1" values
    shift
    values="$(alcard_package "$@")" || return
    mapfile -t "$array_name" <<< "$values"
}

# Each APK must come from its owner's signed repository. Reject a shadow copy
# before handing both indexes to the solver.
alcard_verify_archives() {
    local board_repo=$1 aports_repo=$2 filename owner other
    shift 2
    local -a external
    local -A external_files=()
    alcard_package_array external aports-filenames || return
    for filename in "${external[@]}"; do external_files["$filename"]=1; done
    for filename; do
        owner=$board_repo other=$aports_repo
        if [[ -n ${external_files[$filename]:-} ]]; then owner=$aports_repo other=$board_repo; fi
        if [[ -e "$other/aarch64/$filename" ]]; then
            echo "Duplicate APK in $other: $filename" >&2
            return 1
        fi
        apk verify "$owner/aarch64/$filename" || return
    done
}
