# sourced by the shell runners: what differs between macOS, Linux and Windows (Git Bash).
# sets ENGINE (the Fraymakers engine binary), ENGINE_LIBS (the variable that points it at the
# libraries beside it, empty where it needs none) and gives default_fray_dir + end_matching.

case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) PLATFORM=windows ;;
  Darwin*)              PLATFORM=macos ;;
  *)                    PLATFORM=linux ;;
esac

case "$PLATFORM" in
  windows) ENGINE="${FRAY_ENGINE:-Fraymakers.exe}"; ENGINE_LIBS="" ;;
  macos)   ENGINE="${FRAY_ENGINE:-hl}";             ENGINE_LIBS="DYLD_LIBRARY_PATH" ;;
  *)       ENGINE="${FRAY_ENGINE:-hl}";             ENGINE_LIBS="LD_LIBRARY_PATH" ;;
esac

# where Steam keeps Fraymakers on this platform: the first place it is found, else the usual one
default_fray_dir() {
  local d
  for d in \
    "$HOME/Library/Application Support/Steam/steamapps/common/Fraymakers" \
    "/c/Program Files (x86)/Steam/steamapps/common/Fraymakers" \
    "/c/Program Files/Steam/steamapps/common/Fraymakers" \
    "$HOME/.steam/steam/steamapps/common/Fraymakers" \
    "$HOME/.local/share/Steam/steamapps/common/Fraymakers"; do
    [ -d "$d" ] && { printf '%s' "$d"; return; }
  done
  case "$PLATFORM" in
    windows) printf '%s' "/c/Program Files (x86)/Steam/steamapps/common/Fraymakers" ;;
    macos)   printf '%s' "$HOME/Library/Application Support/Steam/steamapps/common/Fraymakers" ;;
    *)       printf '%s' "$HOME/.local/share/Steam/steamapps/common/Fraymakers" ;;
  esac
}

# start the engine on a boot file from inside its own folder, as this process (so $! is the
# engine and a signal sent to it reaches it): ( cd "$FRAY_DIR" && run_engine _conn.dat ) &
run_engine() {
  [ -z "$ENGINE_LIBS" ] || export "$ENGINE_LIBS=."
  exec "./$ENGINE" "$@"
}

# ask every process whose command line holds the text $1 to end (Windows can only end them)
end_matching() {
  if [ "$PLATFORM" = windows ]; then
    PEPTIDE_END="${1%.exe}" powershell -NoProfile -NonInteractive -Command '
      Get-CimInstance Win32_Process | Where-Object {
        $_.ProcessId -ne $PID -and $_.CommandLine -and
        (($_.CommandLine -replace [char]34, "") -replace "\.exe", "").Contains($env:PEPTIDE_END)
      } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }' \
      >/dev/null 2>&1 || true
  else
    pkill -TERM -f "$1" 2>/dev/null || true
  fi
}
