#!/usr/bin/env bash
case $- in *x*) set +x ;; esac
set -euo pipefail

repo_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
env_file="$repo_dir/.env"
example_file="$repo_dir/.env.example"

if [[ -f "$env_file" ]]; then
  source_file="$env_file"
elif [[ -f "$example_file" ]]; then
  source_file="$example_file"
else
  printf 'Neither .env nor .env.example exists.\n' >&2
  exit 1
fi

printf 'Paste INDSTOCKS_ACCESS_TOKEN (input hidden): ' >&2
if ! IFS= read -r -s token; then
  printf '\nNo token was read.\n' >&2
  exit 1
fi
printf '\n' >&2

if [[ -z "$token" || "$token" == *[[:space:]]* ]]; then
  printf 'Token is empty or contains whitespace; .env was not changed.\n' >&2
  exit 1
fi

umask 077
tmp_file="$(mktemp "$repo_dir/.env.tmp.XXXXXX")"
trap 'rm -f -- "$tmp_file"' EXIT
chmod 600 "$tmp_file"

found=0
while IFS= read -r line || [[ -n "$line" ]]; do
  line="${line%$'\r'}"
  case "$line" in
    INDSTOCKS_ACCESS_TOKEN=*)
      if (( found == 0 )); then
        printf 'INDSTOCKS_ACCESS_TOKEN=%s\n' "$token" >> "$tmp_file"
        found=1
      fi
      ;;
    *) printf '%s\n' "$line" >> "$tmp_file" ;;
  esac
done < "$source_file"

if (( found == 0 )); then
  printf '\nINDSTOCKS_ACCESS_TOKEN=%s\n' "$token" >> "$tmp_file"
fi

mv -f -- "$tmp_file" "$env_file"
chmod 600 "$env_file"
unset token
trap - EXIT
printf 'Token saved to .env. The file is private; do not commit or share it.\n'
