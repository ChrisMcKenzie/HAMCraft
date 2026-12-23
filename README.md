<img src="brand/icon-512.png" width="96" alt="">

# HAMCraft

Find the repeaters around you, build a channel list, and program your radio.

![My channels](shots/light-channels.png)
![Find repeaters](shots/dark-finder.png)

## What it does
- Searches the open hearham.com listing around a town, postcode or map position
- Edits channel lists and opens and saves them as CSV files
- Reads and programs radios, saving a safety copy before every send
- Light and dark, or following the computer

## Radios
The Baofeng UV-5R, BF-F8HP, UV-82 and UV-82HP are built in. The other radios, about 590 names in all, use the drivers from the free, open-source [CHIRP](https://chirpmyradio.com) project. CHIRP does not need to be installed: the first time you pick one of these radios, HAMCraft downloads the drivers (CHIRP's source code from GitHub, a private copy of Python and pyserial, about 28 MB), checks each file against a fixed fingerprint, and keeps them in its own data folder. If the CHIRP app is installed anyway, that is used instead until the download is done.

**Not every radio has been tried yet.** HAMCraft can use every driver in CHIRP's list, but most of those radios haven't been tested with HAMCraft, so results may vary. Read from your radio first and check the channels before sending anything.

## Build and run
Needs [Rust](https://rustup.rs). Developed on macOS; other systems are untested.

```
cargo run --release
cargo test
```

`MECHANICS.md` explains the rules the app follows and where each value comes from. `brand/BRAND.md` covers the logo and colours.
