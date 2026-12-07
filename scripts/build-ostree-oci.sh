#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
exec bash "$(dirname "$0")/build-aports.sh" "${1:-build}" apk-ostree-oci
