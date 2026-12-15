# Local Android actions

Use the owner Unix socket with the daemon running. Run `jarvis doctor` to see
`android_probes`. False means unsupported or unverified here. True means the
read succeeded or help advertised the command. Intent and key probes are
shared across related actions. Permissions, camera IDs, handlers and the
physical effect still need checking. No automatic privilege escalation.

Try `jarvis device dry-run volume 40%`. Dry runs validate syntax and show
risk without touching the phone. Then use `jarvis device volume 40%` and
`jarvis device confirm volume 40%` within 30 seconds. A different request
can replace the pending action. Confirmation is single use. The latest
successful volume or brightness change can be reversed once with
`jarvis device undo` until another successful change or restart.

| Arguments after jarvis device | Behavior |
|---|---|
| battery, network, storage, apps | Read battery percentage, default route presence, free KiB or package names |
| notify, vibrate | Fixed test notification or 250 ms vibration |
| open settings, open wifi | Launch fixed Android settings intents |
| brightness 0–255, volume 0–100%, volume N | Change brightness or music volume within the observed stream range |
| wifi, bluetooth, airplane, hotspot, dnd, torch, screen | Append on or off. DND uses priority or all |
| media play, media pause, media next, media previous | Media keys |
| key home, key back | Navigation keys |
| alarm HH:MM, timer N | Open an Android intent for an alarm or 1–86400 seconds |
| screenshot | Create jarvis-screen.png once in the daemon working directory with mode 0600. Keep that directory private. Move or delete the file before another capture |

Changes from brightness through screenshot require confirmation. Commands
use fixed argument vectors and a 700 ms process deadline. A timeout can occur
after a side effect. Check the device before retrying. A successful exit does
not guarantee a physical change. Unsupported torch syntax fails closed.
Screenshots are limited to 8 MiB, command output to 32 KiB.

Local chat also accepts “turn on the flashlight”, “turn off the flashlight”,
“set volume to 40%” and “open settings”. The brain can suggest a command
for a validated matching “please ACTION” router request. The offline gateway
has no live router model. Only direct local input reaches execution.
The scheduler Delivery adapter posts generic reminders under stable tags
without forwarding reminder bodies. It requires a running scheduler with
that sink selected. No calls or SMS.
