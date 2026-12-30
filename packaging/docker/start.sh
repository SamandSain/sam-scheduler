#!/bin/sh
# Starts SAM's server in its container: the first time with a certificate, a key and an administrator, every time with the
# database's tables brought up to this version.
#   CERT_NAMES      the names and addresses people type to reach it, with spaces between them (for the certificate SAM makes itself)
#   ADMIN_NAME      the first administrator, admin unless you say otherwise
#   ADMIN_PASSWORD  its password, at least 15 characters; without one SAM makes one and leaves it in /data/first-sign-in.txt
set -eu
umask 077
mkdir -p /data/keys /data/backups
if [ "$(id -u)" = 0 ]; then chown 1000:1000 /data /data/keys /data/backups; fi
if [ -z "${SAM_JOB_TIME_ZONE:-}" ] && [ -n "${TZ:-}" ]; then export SAM_JOB_TIME_ZONE="$TZ"; fi
if [ ! -e "$SAM_TLS_CERT_PEM" ] && [ ! -e "$SAM_TLS_KEY_PEM" ]; then
  # shellcheck disable=SC2086
  sam-server new-certificate "$SAM_TLS_CERT_PEM" "$SAM_TLS_KEY_PEM" ${CERT_NAMES:-} localhost 127.0.0.1
fi
if [ -e /data/keys/set-up ]; then
  sam-server migrate
else
  name=${ADMIN_NAME:-admin}; password=${ADMIN_PASSWORD:-}; made=
  if [ -z "$password" ]; then password=$(head -c 18 /dev/urandom | base64 | tr '+/' 'xy'); made=yes; fi
  printf '%s\n' "$password" | sam-server setup "$name"
  if [ -n "$made" ]; then
    printf 'SAM Scheduler: sign in as %s with the password %s\nThen delete this file.\n' "$name" "$password" > /data/first-sign-in.txt
    if [ "$(id -u)" = 0 ]; then chown 1000:1000 /data/first-sign-in.txt; fi
    echo "The first sign-in is in /data/first-sign-in.txt: docker compose exec sam cat /data/first-sign-in.txt"
  fi
  : > /data/keys/set-up
fi
unset ADMIN_PASSWORD
exec sam-server serve
