# The bridge between HAMCraft and the original app's radio drivers. They come
# either from an installed copy of the app, run with that app's own Python, or
# from the app's published source code, which HAMCraft downloads with a Python
# of its own (see support.rs). HAMCraft starts this in a separate process (see
# engine.rs), sends one request on stdin and reads one JSON object per line
# from the output. Nothing in the original app is changed.
#
# Events sent back:
#   {"progress": 0..1, "text": ...}     how far along
#   {"ask": text, "title": ...}         waits for a line: "go" or anything else = stop
#   {"done": {...}} or {"error": text}  always the last one
import _frozen_importlib
import builtins
import marshal
import os
import sys
import zlib

APP = sys.argv[1]  # an installed app's Contents folder, or a source folder
DATA = sys.argv[2]  # a folder of ours for the drivers' own files
SOURCE = os.path.isfile(os.path.join(APP, "chirp", "__init__.py"))
FRAMEWORKS = os.path.join(APP, "Frameworks")

_out = os.fdopen(os.dup(1), "w", encoding="utf-8")
os.dup2(2, 1)  # drivers may print; keep that out of the answers


def emit(**event):
    _out.write(json.dumps(event) + "\n")
    _out.flush()


# ---- loading modules from the app's program file ----------------------------


def number(data, at):
    return int.from_bytes(data[at : at + 4], "big")


class PackedModules:
    """Finds modules in the library packed at the end of the program file."""

    def __init__(self, program):
        self.file = open(program, "rb")
        size = self.file.seek(0, 2)
        self.file.seek(max(0, size - (1 << 20)))
        tail_at = self.file.tell()
        tail = self.file.read()
        at = tail.rfind(b"MEI\014\013\012\013\016")
        if at < 0:
            raise RuntimeError("no packed library")
        length, toc, toc_len = (number(tail, at + i) for i in (8, 12, 16))
        start = tail_at + at + 88 - length
        self.file.seek(start + toc)
        table = self.file.read(toc_len)
        early = {}  # a few modules sit beside the library, not in it
        pos = 0
        while pos < len(table):
            end = pos + number(table, pos)
            kind = table[pos + 17 : pos + 18]
            if kind == b"z":
                self.base = start + number(table, pos + 4)
            elif kind == b"m":
                name = table[pos + 18 : end].rstrip(b"\0").decode()
                early[name] = (0, start + number(table, pos + 4), number(table, pos + 8))
            pos = end
        self.file.seek(self.base)
        head = self.file.read(12)
        if head[:4] != b"PYZ\0":
            raise RuntimeError("unknown library kind")
        self.file.seek(self.base + number(head, 8))
        self.table = {n: (k, self.base + at, size) for n, (k, at, size) in marshal.load(self.file)}
        self.table.update(early)

    def find_spec(self, name, path=None, target=None):
        found = self.table.get(name)
        if found is None:
            return None
        spec = _frozen_importlib.ModuleSpec(name, self, is_package=found[0] in (1, 3))
        folder = os.path.join(FRAMEWORKS, *name.split("."))
        if found[0] in (1, 3):
            spec.submodule_search_locations = [folder]
            spec.origin = os.path.join(folder, "__init__.pyc")
        else:
            spec.origin = folder + ".pyc"
        return spec

    def create_module(self, spec):
        return None

    def exec_module(self, module):
        spec = module.__spec__
        kind, offset, length = self.table[spec.name]
        module.__file__ = spec.origin
        if kind == 3:
            return
        self.file.seek(offset)
        exec(marshal.loads(zlib.decompress(self.file.read(length))), module.__dict__)

    def get_data(self, path):
        with open(path, "rb") as f:
            return f.read()


if SOURCE:
    # The source folder, then the extra libraries beside it.
    sys.path[:0] = [APP] + sys.argv[3:]
    DRIVERS = os.path.join(APP, "chirp", "drivers")
    DRIVER_NAMES = ["chirp.drivers." + f[:-3] for f in os.listdir(DRIVERS) if f.endswith(".py") and f != "__init__.py"]
else:
    packed = PackedModules(os.path.join(APP, "MacOS", "chirpwx"))
    sys.meta_path.insert(0, packed)
    DRIVER_NAMES = [n for n in packed.table if n.startswith("chirp.drivers.") and n.count(".") == 2]
builtins._ = lambda text: text
builtins.ngettext = lambda one, many, n: one if n == 1 else many

import json
import logging
import re
import time

logging.basicConfig(level=logging.ERROR, stream=sys.stderr)

from chirp import platform as chirp_platform

os.makedirs(DATA, exist_ok=True)
chirp_platform.get_platform(DATA)

from chirp import chirp_common, directory, errors, import_logic, util  # noqa: F401


def load_drivers():
    broken = []
    for name in sorted(DRIVER_NAMES):
        if name.endswith((".fake", ".template", ".generic_csv")):
            continue
        try:
            __import__(name)
        except Exception as e:
            broken.append("%s: %s" % (name, e))
    return broken


# ---- what radios there are --------------------------------------------------


def watts(level):
    return "%.3gW" % (10 ** ((float(level) - 30) / 10))


def describe(rf):
    levels = [[str(p), watts(p)] for p in (rf.valid_power_levels or [])]
    lo, hi = rf.memory_bounds
    return {
        "first": lo,
        "last": hi,
        "modes": list(rf.valid_modes or []),
        "powers": levels,
        "free_power": bool(rf.has_variable_power),
        "bands": [list(b) for b in (rf.valid_bands or [])],
        "name_length": rf.valid_name_length if rf.has_name else 0,
        "characters": "".join(rf.valid_characters or ""),
        "duplexes": list(rf.valid_duplexes or []),
        "tone_modes": list(rf.valid_tmodes or []),
        "sub_devices": bool(rf.has_sub_devices),
    }


def usable(cls):
    if issubclass(cls, chirp_common.NetworkSourceRadio):
        return False
    return issubclass(cls, (chirp_common.CloneModeRadio, chirp_common.LiveRadio))


def list_radios():
    broken = load_drivers()
    out = []
    for ident, cls in sorted(directory.DRV_TO_RADIO.items()):
        # Versions the drivers recognise by themselves aren't offered.
        if not usable(cls) or getattr(cls, "_DETECTED_BY", None):
            continue
        try:
            features = describe(cls(None).get_features())
        except Exception:
            features = None  # only known once the radio has been read
        kind = "live" if issubclass(cls, chirp_common.LiveRadio) else "clone"
        names = [(cls.VENDOR, cls.MODEL, cls.VARIANT)]
        names += [(a.VENDOR, a.MODEL, getattr(a, "VARIANT", "")) for a in getattr(cls, "ALIASES", [])]
        for vendor, model, variant in names:
            out.append(
                {"id": ident, "vendor": vendor, "model": model, "variant": variant or "", "kind": kind, "features": features}
            )
    return {"radios": out, "broken": broken}


# ---- talking to a radio -----------------------------------------------------


class Stop(Exception):
    pass


def ask(title, text):
    emit(ask=str(text), title=title)
    if sys.stdin.readline().strip() != "go":
        raise Stop("Stopped. Nothing more was sent.")


def open_cable(port, cls):
    if port.startswith("test:"):  # pretend radios, for tests only
        from chirp.drivers import fake

        return getattr(fake, port[5:])()
    import serial

    class Cable(serial.Serial):
        # Many drivers (the UV-5R Mini, UV-17, UV-K5 and others) note each step
        # with pipe.log(); the original's cable keeps those notes in a trace file.
        def log(self, message):
            logging.getLogger("cable").debug("%s", message)

    pipe = Cable(baudrate=cls.BAUD_RATE, rtscts=cls.HARDWARE_FLOW, timeout=0.25, write_timeout=2)
    pipe.rts = cls.WANTS_RTS
    pipe.dtr = cls.WANTS_DTR
    pipe.port = port
    pipe.open()
    return pipe


def close(pipe):
    try:
        pipe.close()
    except Exception:
        pass


def reporter(start, span):
    def report(status):
        top = getattr(status, "max", 0) or 0
        part = min(1.0, max(0.0, status.cur / top)) if top else 0.0
        emit(progress=start + span * part, text=str(status.msg or "Talking to the radio"))

    return report


def is_live(radio):
    return isinstance(radio, chirp_common.LiveRadio)


def connect(cls, port, span):
    """Open the cable and copy the radio. Returns the radio object and pipe."""
    prompts = cls.get_prompts()
    for title, text in (
        ("About this radio", prompts.info),
        ("Please read this first", prompts.experimental),
        ("Get the radio ready", prompts.pre_download),
    ):
        if text:
            ask(title, text)
    pipe = open_cable(port, cls)
    try:
        try:
            cls = cls.detect_from_serial(pipe)
        except NotImplementedError:
            pass
        radio = cls(pipe)
        if not is_live(radio):
            radio.status_fn = reporter(0.0, span)
            radio.sync_in()
        return radio, pipe
    except BaseException:
        close(pipe)
        raise


def parts(radio):
    """The channel lists to work with, and a remark about any left alone."""
    rf = radio.get_features()
    if not rf.has_sub_devices:
        return [radio], []
    subs = radio.get_sub_devices()
    if not subs:
        raise errors.RadioError("This radio has no channel group yet. Make one on the radio or with its maker's program first.")
    bands = [sorted(map(tuple, s.get_features().valid_bands or [])) for s in subs]
    if len(subs) < 2 or all(b != bands[0] for b in bands[1:]):
        return subs, []
    names = [str(getattr(s, "VARIANT", "") or i + 1) for i, s in enumerate(subs)]
    return subs[:1], [
        "This radio keeps separate channel lists (%s). Only \"%s\" is used here; the rest stays as it is."
        % (", ".join(names), names[0])
    ]


def read_slots(devices, start, span):
    """Every numbered channel of each list: [{number: memory}], and failures."""
    result, failed = [], 0
    bounds = [d.get_features().memory_bounds for d in devices]
    total = max(1, sum(hi - lo + 1 for lo, hi in bounds))
    seen = 0
    for device, (lo, hi) in zip(devices, bounds):
        slots = {}
        for number in range(lo, hi + 1):
            try:
                slots[number] = device.get_memory(number)
            except Exception as e:
                if is_live(device) and not isinstance(e, (errors.InvalidMemoryLocation, errors.InvalidValueError)):
                    raise
                failed += 1
            seen += 1
            if seen % 10 == 0:
                emit(progress=start + span * seen / total, text="Reading the channels")
        result.append(slots)
    return result, failed


def tenths(value):
    return int(round(float(value) * 10))


def to_dict(m):
    return {
        "name": (m.name or "").rstrip(),
        "freq": int(m.freq),
        "duplex": m.duplex or "",
        "offset": int(m.offset or 0),
        "tmode": m.tmode or "",
        "rtone": tenths(m.rtone),
        "ctone": tenths(m.ctone),
        "dtcs": int(m.dtcs),
        "rx_dtcs": int(m.rx_dtcs),
        "dtcs_polarity": m.dtcs_polarity or "NN",
        "cross_mode": m.cross_mode or "Tone->Tone",
        "mode": m.mode or "FM",
        "tuning_step": int(round(float(m.tuning_step or 5) * 100)),
        "skip": m.skip or "",
        "power": watts(m.power) if m.power is not None else "",
        "comment": m.comment or "",
    }


def fill(m, d):
    m.empty = False
    m.freq = d["freq"]
    m.name = d["name"]
    m.duplex = d["duplex"]
    m.offset = d["offset"]
    m.tmode = d["tmode"]
    m.rtone = d["rtone"] / 10
    m.ctone = d["ctone"] / 10
    m.dtcs = d["dtcs"]
    m.rx_dtcs = d["rx_dtcs"]
    m.dtcs_polarity = d["dtcs_polarity"]
    m.cross_mode = d["cross_mode"]
    m.mode = d["mode"]
    # 8.33 is written that way in channel files; the drivers use the same number.
    m.tuning_step = d["tuning_step"] / 100
    m.skip = d["skip"]
    m.comment = d["comment"]
    text = d["power"].strip().rstrip("Ww").strip()
    try:
        m.power = chirp_common.PowerLevel("wanted", watts=float(text)) if float(text) > 0 else None
    except ValueError:
        m.power = None


def same_place(m, d):
    return m.freq == d["freq"] and (m.duplex or "") == d["duplex"] and (not d["duplex"] or d["duplex"] == "off" or m.offset == d["offset"])


ANY_SOURCE = chirp_common.RadioFeatures()
ANY_SOURCE.has_ctone = True
ANY_SOURCE.has_rx_dtcs = True


def prepare(device, number, d, old):
    """A memory this radio accepts, or raises with the reason it can't."""
    known = next((m for m in old.values() if not m.empty and same_place(m, d)), None)
    if known is not None:
        source = known.dupe()  # keeps what HAMCraft doesn't show
        source.immutable = []
    elif d["mode"] == "DV" and isinstance(device, chirp_common.IcomDstarSupport):
        source = chirp_common.DVMemory()
    else:
        source = chirp_common.Memory()
    fill(source, d)
    source.number = number
    source.extd_number = ""
    rf = device.get_features()
    # Radios without the finer choices get the nearest thing they have.
    if source.mode not in (rf.valid_modes or [source.mode]):
        stand_in = {"NFM": "FM", "FM": "NFM"}.get(source.mode)
        if stand_in == "FM" and stand_in in rf.valid_modes:
            source.mode = stand_in
    if source.skip not in (rf.valid_skips or [""]):
        source.skip = ""
    if rf.valid_tuning_steps and rf.has_tuning_step and source.tuning_step not in rf.valid_tuning_steps:
        source.tuning_step = chirp_common.required_step(source.freq, rf.valid_tuning_steps)
    ready = import_logic.import_mem(device, ANY_SOURCE, source)
    exact = [p for p in (rf.valid_power_levels or []) if d["power"] and watts(p) == d["power"]]
    if exact:
        ready.power = exact[0]
    return ready


FIXED = "this radio only takes its own fixed frequencies here"


def sends_on(freq, duplex, offset):
    at = {"+": freq + offset, "-": freq - offset, "split": offset, "off": 0}.get(duplex, freq)
    return round(at / 1000)


def took(m, d):
    return not m.empty and abs(m.freq - d["freq"]) < 1000


def put_back(device, m):
    try:
        if m.empty:
            device.erase_memory(m.number)
        else:
            device.set_memory(m)
    except Exception:
        pass


def title_of(d):
    return d["name"] or "%.4f" % (d["freq"] / 1e6)


def place(devices, old, channels, notes, start, span):
    """Put the channels into the radio object. Returns how many went in."""
    used = [set() for _ in devices]
    written = 0
    can_send, changed = [], []
    for i, d in enumerate(channels):
        reason = "the radio is full"
        done = False
        for k, device in enumerate(devices):
            lo, hi = device.get_features().memory_bounds
            for number in range(lo, hi + 1):
                if number in used[k] or number not in old[k]:
                    continue
                fixed = bool(old[k][number].immutable)
                try:
                    ready = prepare(device, number, d, old[k])
                    device.set_memory(ready)
                    now = ready if is_live(device) else device.get_memory(number)
                    if not took(now, d):
                        # Some radios keep set frequencies in set slots.
                        reason = FIXED
                        put_back(device, old[k][number])
                        continue
                    if d["duplex"] == "off" and now.duplex != "off":
                        can_send.append(title_of(d))
                    elif sends_on(now.freq, now.duplex, now.offset) != sends_on(d["freq"], d["duplex"], d["offset"]):
                        changed.append(title_of(d))
                    elif d["tmode"] and not now.tmode:
                        changed.append(title_of(d))
                except Exception as e:
                    if is_live(device) and isinstance(e, errors.RadioError) and not isinstance(e, import_logic.DestNotCompatible):
                        raise
                    if not fixed:
                        reason = str(e) or type(e).__name__
                        break  # another slot won't help
                    reason = FIXED
                    continue
                used[k].add(number)
                done = True
                break
            if done:
                break
        if done:
            written += 1
        else:
            notes.append('Left out "%s": %s.' % (title_of(d), reason.rstrip(".")))
        emit(progress=start + span * (i + 1) / len(channels), text="Preparing your channels")
    if not written:
        raise errors.RadioError("Nothing was sent: none of the channels in your list fit this radio.")
    if can_send:
        notes.append(
            "This radio has no listen-only channels, so it may transmit on these. Take care not to: %s." % ", ".join(can_send)
        )
    if changed:
        notes.append("This radio couldn't keep the shift or tone of these, so check them on the radio: %s." % ", ".join(changed))
    stuck = 0
    for k, device in enumerate(devices):
        for number, m in old[k].items():
            if number in used[k] or m.empty:
                continue
            if m.immutable:
                stuck += 1
                continue
            try:
                device.erase_memory(number)
            except Exception:
                stuck += 1
    if stuck:
        notes.append("%d older channels are fixed in this radio and stay in it." % stuck)
    return written


def save_copy(radio, slots, where):
    if is_live(radio):
        path = where + ".json"
        keep = {"id": directory.radio_class_id(type(radio)), "lists": []}
        for one in slots:
            keep["lists"].append([dict(to_dict(m), number=n) for n, m in one.items() if not m.empty])
        with open(path, "w") as f:
            json.dump(keep, f)
        return path
    path = where + ".img"
    radio.save_mmap(path)
    return path


def summary(radio, devices):
    f = describe(devices[0].get_features())
    f["bands"] = sorted({tuple(b) for d in devices for b in (d.get_features().valid_bands or [])})
    f["name"] = ("%s %s %s" % (radio.VENDOR, radio.MODEL, radio.VARIANT)).strip()
    return f


def read(request):
    cls = directory.get_radio(request["id"])
    radio, pipe = connect(cls, request["port"], 0.95)
    try:
        devices, notes = parts(radio)
        slots, failed = read_slots(devices, 0.0 if is_live(radio) else 0.95, 1.0 if is_live(radio) else 0.05)
        copy = save_copy(radio, slots, request["copy"])
    finally:
        close(pipe)
    if failed:
        notes.append("%d channels couldn't be understood and were skipped." % failed)
    channels = [to_dict(m) for one in slots for m in one.values() if not m.empty and m.freq]
    return {"channels": channels, "copy": copy, "notes": notes, "features": summary(radio, devices)}


def send_back(radio, port):
    """Copy a changed image into the radio."""
    # Straight on from the copy, so nothing is touched in between. Only radios
    # that must be set to receive with a key on the radio (Yaesu clone mode and
    # the like; their driver says which key to press) wait for that.
    prompts = radio.get_prompts()
    if prompts.pre_upload and re.search(r"\bpress", prompts.pre_upload, re.I):
        ask("Get the radio ready to receive", prompts.pre_upload)
    # Some drivers settle on another speed while reading.
    speed = (getattr(radio.pipe, "baudrate", None) if radio.pipe else None) or radio.BAUD_RATE
    tries = 0
    while True:
        tries += 1
        sent = [False]  # becomes true once the radio has taken a block
        report = reporter(0.55, 0.45)

        def status(st):
            sent[0] = sent[0] or bool(getattr(st, "cur", 0))
            report(st)

        pipe = open_cable(port, radio)
        try:
            radio.set_pipe(pipe)
            pipe.baudrate = speed
            radio.status_fn = status
            emit(progress=0.55, text="Sending to the radio. Don't touch the cable")
            radio.sync_out()
            return
        except Exception as e:
            if sent[0]:
                raise errors.RadioError(
                    "%s. The radio may now hold only part of the list. Check the cable and send again, or put the safety copy back."
                    % str(e).rstrip(".")
                )
            why = e
        finally:
            close(pipe)
        # Nothing was sent: the radio didn't take the first block. Some radios
        # (the UV-5R Mini, UV-17 and others) only listen again once they have
        # been switched off and on. Try once more by ourselves, then ask.
        logging.getLogger("send").info("attempt %d, nothing sent: %s", tries, why)
        if tries == 1:
            emit(progress=0.55, text="Waiting for the radio")
            time.sleep(2)
            continue
        ask(
            "Switch the radio off and on",
            "Your channels are ready, but the radio isn't listening yet. Nothing has been sent, so it is unchanged. "
            "Leave the cable in, switch the radio off and on again, then continue.",
        )


def write(request):
    cls = directory.get_radio(request["id"])
    radio, pipe = connect(cls, request["port"], 0.45)
    try:
        live = is_live(radio)
        devices, notes = parts(radio)
        slots, _ = read_slots(devices, 0.0 if live else 0.45, 0.5 if live else 0.02)
        copy = save_copy(radio, slots, request["copy"])
        emit(copy=copy)
        if not live:
            close(pipe)
        written = place(devices, slots, request["channels"], notes, 0.5, 0.5 if live else 0.05)
        if not live:
            send_back(radio, request["port"])
    finally:
        close(pipe)
    return {"written": written, "copy": copy, "notes": notes, "features": summary(radio, devices)}


def restore(request):
    cls = directory.get_radio(request["id"])
    source = request["source"]
    wrong = errors.RadioError("Nothing was sent: that safety copy came from a different radio.")
    if source.endswith(".json"):
        with open(source) as f:
            kept = json.load(f)
        radio, pipe = connect(cls, request["port"], 0.45)
        try:
            if not is_live(radio) or kept["id"] != directory.radio_class_id(type(radio)):
                raise wrong
            devices, notes = parts(radio)
            slots, _ = read_slots(devices, 0.0, 0.5)
            copy = save_copy(radio, slots, request["copy"])
            emit(copy=copy)
            written = 0
            for device, old, wanted in zip(devices, slots, kept["lists"]):
                numbers = {d["number"] for d in wanted}
                for d in wanted:
                    now = old.get(d["number"])
                    if now is None or now.empty or to_dict(now) != {k: v for k, v in d.items() if k != "number"}:
                        device.set_memory(prepare(device, d["number"], d, old))
                    written += 1
                    emit(progress=0.5 + 0.5 * written / max(1, len(wanted)), text="Putting the channels back")
                for number, m in old.items():
                    if number not in numbers and not m.empty and not m.immutable:
                        device.erase_memory(number)
        finally:
            close(pipe)
        return {"written": written, "copy": copy, "notes": notes, "features": summary(radio, devices)}

    kept = directory.get_radio_by_image(source)
    radio, pipe = connect(cls, request["port"], 0.45)
    close(pipe)
    if is_live(radio) or directory.radio_class_id(type(radio)) != directory.radio_class_id(kept.__class__.__mro__[1] if kept.__class__.__name__ == "DynamicRadioAlias" else kept.__class__):
        raise wrong
    devices, notes = parts(radio)
    copy = save_copy(radio, [], request["copy"])
    emit(copy=copy)
    kept.pipe = radio.pipe
    send_back(kept, request["port"])
    devices, notes = parts(kept)
    slots, _ = read_slots(devices, 0.99, 0.0)
    written = sum(1 for one in slots for m in one.values() if not m.empty)
    return {"written": written, "copy": copy, "notes": notes, "features": summary(kept, devices)}


def main():
    request = json.loads(sys.stdin.readline())
    try:
        if request["do"] == "list":
            answer = list_radios()
        else:
            load_drivers()
            if request.get("port", "").startswith("test:"):
                from chirp.drivers import fake

                fake.register_fakes()
            answer = {"read": read, "write": write, "restore": restore}[request["do"]](request)
        emit(done=answer)
    except Stop as e:
        emit(error=str(e))
    except Exception as e:
        logging.exception("bridge")
        emit(error=str(e) or type(e).__name__)


if __name__ == "__main__" and not os.environ.get("HAMCRAFT_ENGINE_TEST"):
    main()
