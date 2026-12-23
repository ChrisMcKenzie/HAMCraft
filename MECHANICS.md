# How it works, and where each value comes from

"Ours" marks a deliberate difference from the original.

## Where the original keeps its rules
The main program `chirpwx` (arm64) is only a launcher. Its functions hold no radio rules, and a search
of its text for radio terms finds nothing. What its functions do:

| Address | What it does |
|---|---|
| 0x100003180 | loads Python, then runs each packed start script |
| 0x100006338 | finds the packed module library inside the program and records its position |
| 0x1000061dc | sets the program's folder and loads the start-up modules |
| 0x10000120c | turns "open this file" requests from macOS into arguments |

The rules are in compiled Python modules packed in that same file. A rule's address below is
`module function (source line; +byte position in the function's code)`, and the modules start at:

| Module | File offset in `chirpwx` | Module | File offset |
|---|---|---|---|
| `bandplan` | 818585 (0xC7D99) | `import_logic` | 4116442 (0x3ECFDA) |
| `bandplan_na` | 832209 (0xCB2D1) | `sources/repeaterbook` | 4262862 (0x410BCE) |
| `chirp_common` | 864085 (0xD2F55) | `wxui/clone` | 4321375 (0x41F05F) |
| `drivers/generic_csv` | 1857313 (0x1C5721) | `wxui/memedit` | 4448665 (0x43E199) |
| `drivers/uv5r` | 3769899 (0x39862B) | `wxui/query_sources` | 4538442 (0x45404A) |
| `bandplan_iaru_r2` | 828034 (0xCA282) | | |

## Channel files (`src/model.rs`)
- Column names and order: `drivers/generic_csv` and `chirp_common Memory.CSV_FORMAT`.
- Frequencies are whole hertz. A typed frequency has at most 6 decimals. CTCSS tones 67.0-254.1 Hz (50), DTCS codes 023-754 (104): `chirp_common` module.

## Band plan (`src/bandplan.rs`)
- Rule: all ranges containing the frequency (both ends included), widest first; each later one overrides only what it states: `bandplan Band.contains` (59; +2), `BandPlans.get_defaults_for_frequency` (122; +320 sort, +362 to +636 merge).
- Direction: the plan's own if stated, otherwise + or - from the sign of the shift; no shift = simplex, offset left as it was: `wxui/memedit ChirpMemEdit._set_memory_defaults` (1769; +354 to +784).
- Step: the plan's when it divides the frequency, otherwise the smallest suitable: same function (+784 to +1352).
- Width (FM/NFM): set when the plan names one the radio has, otherwise untouched: same function (+1352 to +1490).
- Smallest suitable step: first of 5, 10, 12.5, 6.25, 2.5, 1, 0.5, 8.33, 0.25 kHz that divides the frequency: `chirp_common required_step` (1833).

Ranges, `bandplan_na` module (code position) and `bandplan_iaru_r2` module (marked R2):

| MHz | Shift MHz | Step kHz | Width | Position |
|---|---|---|---|---|
| 29.52-29.70 | | 10 | NFM | R2 +2976 |
| 29.62-29.69 | -0.1 | | | R2 +3018 |
| 29.52-29.59 | | 10 | FM | +1308 |
| 29.61-29.70 | -0.89 | 10 | FM | +1350 |
| 50.8-51.0 | | 20 | | +1662 |
| 51.12-51.18 | | 10 | | +1738 |
| 51.62-51.98 | -0.5 | | | +1814 |
| 52.02-52.04 | | | FM | +1894 |
| 52.5-52.98 | -0.5 | 20 | FM | +1934 |
| 53.0-53.1 | | | FM | +1978 |
| 53.1-53.4 | | 100 | | +2018 |
| 53.5-53.98 | -0.5 | | | +2058 |
| 53.5-53.8 | | 100 | | +2098 |
| 144.6-144.9 | | | FM | +2450 |
| 144.9-145.1 | | 10 | FM | +2490 |
| 145.1-145.2 | -0.6 | | | +2532 |
| 145.2-145.5 | -0.6 | | FM | +2572 |
| 146.61-146.97 | -0.6 | | | +2722 |
| 147.0-147.39 | +0.6 | | | +2762 |
| 223.4-223.52 | | | FM | +3058 |
| 223.85-224.98 | -1.6 | | FM | +3206 |
| 438-444 | +5 | | | +3616 |
| 442-445 | +5 | | | +3656 |
| 447-450 | -5 | | | +3732 |
| 462.55-462.725 | 5, no direction | | | +3776 |
| 927.0-927.075, 927.125-928 | -25 | 12.5 | | +4146, +4230 |
| 1246-1248, 1258-1260 | | | FM | +4356, +4474 |
| 1270-1276 | | 25 | | +4592 |
| 1282-1288 | -12 | 25 | | +4672 |
| 1290-1294 | -20 | 25 | | +4756 |
| 1294-1295 | | | FM | +4802 |

- Ours: filled in only when the frequency really changed; shift and offset never replace "split" or "listen only". The plan's Morse, sideband and AM ranges are left out because these radios don't have those modes.
- Ours: a + or - shift of 0, or of 70 MHz and more, shows a warning; the original asks in a window: `wxui/memedit ChirpMemEdit._resolve_duplex` (1900).

## Repeaters (`src/repeaters.rs`)
- Distance: haversine, Earth radius 6371 km; kept when distance <= limit, nearest first: `sources/repeaterbook distance` (62), `RepeaterBook.do_fetch` (277).
- Listing kept 30 days, older copy used when offline: `sources/repeaterbook RepeaterBook.get_data` (99-117).
- Band edges exclusive: 28-29.7, 50-54, 144-148, 222-225, 420-450, 902-928, 1240-1300 MHz: `wxui/query_sources`.
- Tones: only sent = Tone; same both ways = TSQL / DTCS; otherwise Cross. More than 70 MHz apart = split: `sources/repeaterbook`, `chirp_common split_to_offset`.
- Ours: the listing is hearham.com (the original's directory now requires approved access), so a town name is looked up with Open-Meteo instead of choosing country and state. Off-air entries and duplicates are dropped. A lone tone in either field is taken as the tone to send. GMRS repeaters are not in that listing.
- Ours: a repeater's channel is named after its site when the listing's remark begins with one ("Council Crest"), otherwise its town, not its call sign, which stays in the notes. Several in one place are numbered; when a radio cuts a name, the number at its end is kept ("Portland 12" becomes "Portl12").

## All other radios (`src/radio/engine.rs`, `src/radio/engine.py`)
The four Baofengs below are programmed by this app itself. Every other model is programmed by the original's own drivers, run in a separate process without a window. None of its driver code is copied here. They come from one of two places:

- **Downloaded once** (`src/radio/support.rs`), into `<data folder>/Radio support/1`. Three parts, each checked by size and sha256 before it is unpacked: CHIRP's source at commit `d8e3d7d6e83b22c2d65c4712ac49f4bc0b1ad094` from GitHub (4,436,228 bytes, sha256 `0d97686579c9f7829fcb50ae5cae6005c623bb6c8517bd81cd8ad2aff646b644`, GPL-3.0); python-build-standalone CPython 3.13.18 (20261215, install_only_stripped; arm64 sha256 `d48c41b0…40c82c8`, x86_64 sha256 `f42a1c21…428cfc0`); pyserial 3.5 wheel (sha256 `c4451db6…02f2cf0`). Python runs with `-I -B`, so nothing else on the computer is loaded. Measured: 592 radio names listed, all loaded. The official download site refuses automated downloads, so it is not used.
- **The installed app**, when there is one and nothing has been downloaded: nothing in it is changed. The packed library is found through the launcher's own layout (0x100003180, 0x100006338 above).

Sending goes straight from the safety copy into the send, with no question in between, so the radio and cable are left alone the whole time. The original has two separate steps (download, then upload), each with its own instructions. HAMCraft stops for the person only when the driver's upload instructions (`get_prompts().pre_upload`) tell them to press a key on the radio to receive: 54 types at commit d8e3d7d, all Yaesu and Alinco clone modes. The other 228 types with upload instructions only repeat the download steps (switch on, cable in), which are already done; the UV-5R family and the UV-5R Mini are among them.

If the radio doesn't take the first block of the send (nothing written yet), HAMCraft waits 2 s and tries once more (the 2 s is our choice, not from the original), then asks the person to switch the radio off and on and tries again. The person's UV-5R Mini needed this: right after the copy it didn't answer the hello (`baofeng_uv17Pro _do_ident` (108) gave RadioNoResponse), and its driver's upload steps start with switching off and on. Once a block has been taken, an error is reported as a possibly partial send.
- Which radios: every registered driver that copies a whole radio or talks to it live; other names for a model are listed too: 587 names, 549 types, in the version examined.
- Cable: 0.25 s read timeout, 2 s write timeout; speed, flow control, RTS and DTR as each driver states: `wxui/clone open_serial` (210). The cable also takes notes (`log()`), as the original's `chirp/serialtrace SerialTrace.log` (185) does; 17 drivers, the UV-5R Mini's among them, call it.
- Reading: driver's notices, open the cable, let the driver recognise the exact version, copy: `wxui/clone ChirpDownloadDialog._actual_action` (836).
- Sending: notice, reopen the cable, send: `ChirpUploadDialog._actual_action` (945).
- Fitting a channel to a radio (name, power, tones, width): `import_logic import_mem` (246).
- Ours: every send starts with a fresh reading and a safety copy; channels fill the slots from the first one, older ones are cleared; a channel that doesn't fit is left out and named; changed shift, tone or lost listen-only is reported; when a radio keeps several separate lists for the same bands, only the first is used.

## Radio cable (`src/radio/uv5r.rs`), all from `drivers/uv5r`
- 9600 baud, 8N1, no flow control, DTR and RTS on; 1 s read timeout: `_do_ident` (382), `wxui/clone open_serial` (210).
- Greeting: 7 bytes, 10 ms apart; answer 06; send 02; 8 or 12 byte identity ending DD; send 06; answer 06. A 12-byte identity keeps bytes 0, 3, 5, 7-11. 2 s wait after a failed greeting: `_do_ident` (382), `_ident_radio` (530).
- Greetings: 291 `50 BB FF 20 12 07 25`, original `50 BB FF 01 25 98 4D`, A58 `50 BB FF 20 14 04 13`, UV-82 `50 BB FF 20 13 01 05`: module.
- Read: `S`, address, size; answer `X`, address, size, data; send 06; 50 ms wait: `_read_block` (445).
- Order: 1E80, 1EC0, 1FC0, then 0000-17FF in 64s, then 1EC0-1FFF; if byte 15 of block 1FC0 is FF, the last 64 bytes are read in 16s: `_do_download` (561).
- Send: `X`, address, 16, data; 50 ms wait; answer 06: `_send_block` (605).
- Ours, for safety: the radio is read and a copy saved before every send; the last answer of the reading is taken off the line so each send is matched to its own answer; only 0000-07FF (channels) and 1000-17FF (names) are ever written. The original also writes settings.

## Channel layout, `drivers/uv5r` MEM_FORMAT, `get_memory` (931), `set_memory` (1071)
- 128 records of 16 bytes at image 0008; names at image 1008, 7 characters, FF padded.
- Receive and send frequency: 4 bytes each, two decimal digits per byte, lowest first, in 10 Hz. FF = empty; send FF or 00 = never sends.
- Tones: 0 or FFFF none; 600 and up = tenths of Hz; 1-105 = DTCS table position; 106-210 = the same, reversed. The table is the 104 codes plus 645, sorted.
- Byte 14 bits 0-1 power (0 strongest); byte 15: 40 wide, 08 busy lock, 04 scan, 03 caller ID.
- Power from another list: the strongest when none is given: `import_logic _import_power` (93). Otherwise the smallest difference in watts, first one on a tie: `find_closest_power` (87). Before comparing, both sides become whole dBm = trunc(10 x log10(W) + 30), then W = round(10^(dBm/10) / 1000, 1 decimal): `chirp_common watts_to_dBm` (168), `dBm_to_watts` (173), `PowerLevel.__int__` (190). So 8, 4, 1 W compare as 7.9, 4.0, 1.0, and 6 W counts as 5.0 and becomes Med.
- Ours: busy lock and caller ID are kept for a channel whose frequencies were already in the radio (the original keeps them per slot).

## Models, `drivers/uv5r`
| Model | VHF MHz | UHF MHz | Power |
|---|---|---|---|
| UV-5R | 130-176 | 400-520 | 4, 1 W |
| BF-F8HP | 130-180 | 400-521 | 8, 4, 1 W |
| UV-82 | 130-176 | 400-521 | 4, 1 W |
| UV-82HP | 136-175 | 400-521 | 8, 4, 1 W |

The upper band is 220-260 MHz when identity byte 3 = 02 (`drivers/uv5r _upper_band_from_data` 351; +4) and the firmware is not first generation (`BaofengUV5R.get_features` 849; +520 to +626).
First generation = "BFB" followed by a number below 291: `BaofengUV5R._is_orig` (1172; +26 to +136). It is always "no" for UV-82 (2279), BF-F8HP (2401) and UV-82HP (2429). If the number can't be read the original stops with an error (+166); so does this app, before sending.
Firmware names per model: module (278-287).

## Not verified
Not every radio in the driver list has been tried with HAMCraft, so results may vary. A Baofeng UV-5R Mini was connected by the person (its first read showed the cable needed `log()`, see above); whether it now reads and sends hasn't been reported yet. The built-in Baofeng conversation, and the original's UV-5R driver run by this app, were tested against the practice radio, which was written from the same notes. For the other drivers, putting channels into a blank radio copy worked for 417 of 536 types tried; the rest gave errors or a mismatch, and those looked into came from the blank data or from test channels outside the radio's range. Sending over a cable has not been tried for them.
