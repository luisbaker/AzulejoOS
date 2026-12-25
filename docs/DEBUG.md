# Debugging over the USB cable

Like Android's USB debugging: off until the phone's owner allows a computer,
and then only for that computer's key. It listens on the cable alone, never on
Wi-Fi or mobile data, and no password opens it.

**It is a full root shell.** Whoever has the allowed key and the cable can read
and change everything on the phone. Allow only your own computers.

## Allow a computer

1. Make a key on the computer: `ssh-keygen -t ed25519 -f azulejo-debug`
2. Start the phone in the [recovery](../recovery/README.md), with the cable.
3. Put the line of `azulejo-debug.pub` on the phone's data partition, in
   `.azulejo/debug/authorized_keys` (in the system: `/home/.azulejo/debug/`).
   The recovery has no button for this yet; its shell over the cable can do it.

System updates keep it. To stop: `rm -r /home/.azulejo/debug`, and restart.

## Use it

The computer gets the address 172.16.42.2 by itself.

```sh
ssh -i azulejo-debug -p 2222 root@172.16.42.1
journalctl -b                      # everything since the start
journalctl -b -1                   # the start before
journalctl -f -t azulejo-session   # the screen and the apps, live
```

A picture of the screen:

```sh
ssh -i azulejo-debug -p 2222 root@172.16.42.1 \
  'u=$(ls /run/user | head -n 1); runuser -u "$(id -un $u)" -- env XDG_RUNTIME_DIR=/run/user/$u WAYLAND_DISPLAY=wayland-0 grim -' > screen.png
```

Logs and pictures can hold names, numbers and network names: look before you
share them.
