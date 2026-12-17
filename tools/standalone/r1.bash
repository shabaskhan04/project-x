r1_owned() {
  [[ -s $DATA_DIR/r1.pid ]] || return 1
  read -r r1_pid <"$DATA_DIR/r1.pid"
  [[ $r1_pid =~ ^[1-9][0-9]+$ && /proc/$r1_pid/exe -ef $REPO/llama-server ]]
}
stop_r1() {
  local r1_pid
  if r1_owned; then
    kill "$r1_pid" || true
    for _ in {1..100}; do r1_owned || break; sleep .1; done
    if r1_owned; then die 'Model process still shutting down. Retry later.'; fi
  fi
  rm -f "$DATA_DIR/r1.pid"
}
start_r1() {
  local port threads r1_pid
  read -r port threads <"$DATA_DIR/r1.settings"
  if ! r1_owned; then
    (
      cd "$DATA_DIR" || exit 1
      nohup env -i PATH="$PATH" "$REPO/llama-server" --host 127.0.0.1 --port "$port" \
        -m models/chat.gguf -c 1024 -t "$threads" -np 1 -b 128 -ub 64 \
        </dev/null >r1.log 2>&1 &
      echo $! >r1.pid
    )
  fi
  for _ in {1..120}; do
    sleep 1
    r1_owned || die "Model failed. Check port $port and $DATA_DIR/r1.log."
    if curl -qfs --noproxy '*' --max-time 2 "http://127.0.0.1:$port/health" >/dev/null; then
      return 0
    fi
  done
  stop_r1
  die 'Model readiness timed out.'
}
