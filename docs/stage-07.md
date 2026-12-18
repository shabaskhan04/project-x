# Stage 07 voice

Run the existing gateway from a private directory. Voice is required in the full setup; the current code starts it off by default. Install whisper.cpp v1.7.6 whisper-cli, FFmpeg with libopus and espeak-ng in PATH. Set WHISPER_MODEL to a local tiny.en q5_1 file for Telegram recognition. Set JARVIS_VOICE_REPLY=1 for best-effort audio in addition to queued text. Owner checks and update deduplication precede file requests. The bot accepts up to 30 seconds and 2 MB. Voice uploads are not retried. JARVIS_PIPER optionally names a local Piper model for ordinary replies.

For local input, set JARVIS_INPUT to the verified /dev/input/eventN and JARVIS_MIC to tinycap or termux. Only getevent runs via su. JARVIS_KEY is a decimal Linux key code (default 114). Hold for 700 ms and release to stop, or set JARVIS_BUTTON=tap for toggle. Press again to interrupt playback. Check vibration before relying on it. Capture stops by 30 seconds. Tinycap also ends after about a second of silence following speech. Termux records to a private working file and trims after capture. Check for stale .voice-* files after abnormal shutdown.

Supported speech includes help, status, jobs, nodes, list reminders and list schedules. Local cancel reminder N, cancel schedule N and vault get LABEL require a second button recording saying “yes confirm” within 20 seconds. Low confidence also requires confirmation. This confirms intent and cannot authenticate a speaker. Keep the button disabled where others have physical access. Vault speech requires an exact lookup, local espeak-ng and tinyplay stdin. It bypasses normalization, Piper, temporary playback files and Telegram. Ordinary playback tries tinyplay, Termux then cmd media.

The governor serializes voice turns in process, reserves an estimated 180 MiB beyond system reserve and chooses Whisper threads. It rejects concurrent voice work. No conversational model runs on these commands. Cloud is a separate library adapter for explicitly public inputs only, with online and opt-in flags. HTTPS POST /stt accepts WAV and returns UTF-8. POST /tts accepts UTF-8 and returns mono 16 kHz signed little-endian PCM. No provider is configured in the gateway.

FFmpeg is an external process to keep codec code out of the daemon. libc enables cancellable nonblocking pipes. JSON and HTTPS use the existing serde_json, ureq and rustls ring stack.

## Laptop verification

Run scripts/check.sh with FFmpeg and loopback access. To repeat the optional speech measurement with whisper-cli on PATH and WHISPER_MODEL exported, run

```sh
cargo test --offline -p jarvis-voice real_wer -- --ignored --nocapture
```

clean.wav is the public-domain Kennedy inaugural excerpt from whisper.cpp v1.7.6 samples/jfk.wav with a canonical PCM header. The test generates the noisy WAV in memory using seed 7. getevent.txt is the multitouch trace from https://source.android.com/docs/core/interaction/input/getevent (Android Open Source Project, CC BY 4.0). Positive key events are synthetic.
