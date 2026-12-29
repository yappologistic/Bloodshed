#!/usr/bin/env bash
# container.sh IMAGE SCRIPT [ARGS...]: runs one of our scripts inside a distribution's container.
# DOCKER_ARGS adds options, for a proxy for example.
source "$(dirname "$0")/../lib.sh"
need docker
image=$1; shift
home=${CONTAINER_HOME:-$ROOT/target/home}
mkdir -p "$home"
# shellcheck disable=SC2086
exec docker run --rm -v "$ROOT:/src" -v "$home:/root" -w /src -e OWNER="$(id -u):$(id -g)" -e PROFILE \
  -e SOURCE_DATE_EPOCH -e GH_TOKEN -e DIST=/src/dist ${DOCKER_ARGS:-} "$image" bash "$@"
