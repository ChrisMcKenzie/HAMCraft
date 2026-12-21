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
The Baofeng UV-5R, BF-F8HP, UV-82 and UV-82HP are built in. The other radios, 587 names in all, need the free [CHIRP](https://chirpmyradio.com) app installed on the same Mac: HAMCraft runs the drivers inside it and changes nothing in it.

**Not yet tried on a real radio.** So far it has only been tested with a simulated one. Read from your radio first and check the channels before sending anything.

## Build and run
Needs [Rust](https://rustup.rs). Developed on macOS; other systems are untested.

```
cargo run --release
cargo test
```

`MECHANICS.md` explains the rules the app follows and where each value comes from. `brand/BRAND.md` covers the logo and colours.
