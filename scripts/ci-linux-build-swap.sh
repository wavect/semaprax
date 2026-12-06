#!/usr/bin/env bash
# Keep rustc's peak allocation from evicting the hosted job runner.
set -euo pipefail

swap="$(sudo mktemp "${RUNNER_TEMP:?GitHub runner temporary directory required}/semaprax-build-swap.XXXXXX")"
trap 'sudo rm -f "$swap"' EXIT
sudo fallocate -l 8G "$swap"
sudo mkswap "$swap"
sudo swapon "$swap"
trap - EXIT
free -h
