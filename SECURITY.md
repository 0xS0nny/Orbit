# Security

Orbit holds SSH access to every device of a rack and can start, stop and power them. Please report a
security problem privately: use GitHub's **Report a vulnerability** (Security tab of this repository), not a
public issue. You will get an answer, and a fix will be released as soon as it is ready.

Worth knowing:

- The app's own SSH key lives in `~/.config/orbit-app/` on the computer it runs on; it is added to each
  device you prepare (one line in `~/.ssh/authorized_keys`), and host keys are pinned on first sight with
  the fingerprint shown to you.
- Passwords you type (for a login or sudo) are used for that one step and not kept.
- Remote access is a gateway on the head that answers only with the rack's key; "New key" revokes the old
  one at once. It listens on Tailscale or on the home network, never on the internet unless you route it there.
