# Atoshi zsh Command Sensor
# Sends ONLY the top-level binary name (e.g. `cargo`, `pytest`, `git`), exit code,
# and wall-clock duration to `atoshi ingest` — NEVER arguments, paths, or secrets.
#
# Install: add `source /path/to/hackBerlin/adapters/zsh-command-sensor.zsh` to ~/.zshrc

typeset -g _ATOSHI_CMD_START=0
typeset -g _ATOSHI_CMD_BIN=""

_atoshi_preexec() {
  # Extract first word (binary basename only), stripping env assignments and flags.
  local words=("${(z)1}")
  local w
  _ATOSHI_CMD_BIN=""
  for w in "${words[@]}"; do
    local unquoted="${(Q)w}"
    [[ "$unquoted" == *=* || "$unquoted" == "sudo" || "$unquoted" == "env" || "$unquoted" == "time" ]] && continue
    _ATOSHI_CMD_BIN="${unquoted:t}"
    break
  done
  _ATOSHI_CMD_START=$EPOCHSECONDS
}

_atoshi_precmd() {
  local exit_code=$?
  [[ -z "$_ATOSHI_CMD_BIN" || $_ATOSHI_CMD_START -eq 0 ]] && return
  local dur=$(( EPOCHSECONDS - _ATOSHI_CMD_START ))
  local bin="${_ATOSHI_CMD_BIN//[\\\"$'\n'$'\r'$'\t']/}"
  _ATOSHI_CMD_BIN=""
  _ATOSHI_CMD_START=0

  # Ignore sub-second trivial commands unless they failed (errors signal Debugging).
  (( dur < 2 && exit_code == 0 )) && return

  local status_word="ok"
  (( exit_code != 0 )) && status_word="failed (exit $exit_code)"
  local payload
  printf -v payload '{"type":"app","app_id":"shell.zsh","app_name":"Terminal","title":"%s — %s (%ds)","keys":1}' \
    "${bin//\"/}" "$status_word" "$dur"

  command -v atoshi >/dev/null 2>&1 && atoshi ingest "$payload" >/dev/null 2>&1 &!
}

autoload -Uz add-zsh-hook
add-zsh-hook preexec _atoshi_preexec
add-zsh-hook precmd _atoshi_precmd
