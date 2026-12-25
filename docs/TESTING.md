# Testing on your own phone

Every phone tested helps, also when the answer is "it doesn't start".

> [!WARNING]
> - **Emergency calls (112, 911) don't work.** Always carry another phone.
> - **Everything on the phone is erased** the first time.
> - Your files aren't encrypted: use a phone with nothing private on it.
> - Something can go wrong. Use a phone you can do without.

## Which phones

| Phone | What you can do |
| --- | --- |
| **Pixel 7 Pro** | Install and test everything: [INSTALL.md](INSTALL.md) |
| Pixel 7, 7a, Fold | **Don't install the Pixel 7 Pro's image.** They need their own device tree first: [PORTING.md](PORTING.md) |
| Any other | Tell us about it, or start a port |
| None | Run the tests, or the apps, on a PC (below) |

## Without a phone

```sh
cargo run -p azulejo-shell       # the start screen in a window
cargo run -p azulejo-telefone    # an app
cargo test --workspace           # everything
```

Every change is also tested by GitHub, which starts the whole image without a phone. Fork the repository, and the **system** workflow makes your own image.

## What to test on a phone

Try them in this order and stop at the first thing that breaks everything after it.

| # | Test | Good when |
| --- | --- | --- |
| 1 | Recovery | It shows, touch works, the page opens on the computer |
| 2 | Start | Animation, then the start screen, with no long black screen |
| 3 | Touch and buttons | Tiles, swipes, power, volume |
| 4 | Lock | A wrong PIN is refused, the right one opens |
| 5 | Wi-Fi | Joins WPA2 and WPA3 networks, and again after a restart |
| 6 | Settings | Each switch does what it says and is still there after a restart |
| 7 | SIM | It says ready, then the network's name and 4G |
| 8 | Mobile data | A page opens with Wi-Fi off |
| 9 | Texts and calls | To and from a friend who knows about it |
| 10 | A day | Battery, heat, does it wake up |

**Never call an emergency number to test.** It takes a line from somebody who needs it.

## Reporting

Open an issue with the **Phone test** form. Say which phone, which version (Settings > System > About), what you did, what happened and whether it happens every time.

To send logs, [allow debugging over the cable](DEBUG.md) and take the part around the problem:

```sh
ssh -i azulejo-debug -p 2222 root@172.16.42.1 "journalctl -b -p warning --no-pager" > log.txt
```

**Read the file before sending it.** Take out names, phone numbers, Wi-Fi names, addresses, and any IMEI, IMSI, ICCID or serial number. Never send a backup of the radio's partitions.

If you can edit files, add your result to the phone's `README.md` in [`device/`](../device) and open a pull request.
