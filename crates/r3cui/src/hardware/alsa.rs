//! Playback through the kernel's own ALSA PCM interface (`/dev/snd/pcmC*D*p` and its ioctls), with no library: the
//! remote ships none we could link. Enough to set a card up for interleaved 16- or 32-bit samples and write them.

use std::ffi::c_ulong;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;

#[repr(C)]
#[derive(Clone, Copy)]
struct Mask {
    bits: [u32; 8],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Interval {
    min: u32,
    max: u32,
    /// Bit 0 openmin, 1 openmax, 2 integer, 3 empty.
    flags: u32,
}

/// `struct snd_pcm_hw_params` of `sound/asound.h`.
#[repr(C)]
struct HwParams {
    flags: u32,
    masks: [Mask; 3],
    mres: [Mask; 5],
    intervals: [Interval; 12],
    ires: [Interval; 9],
    rmask: u32,
    cmask: u32,
    info: u32,
    msbits: u32,
    rate_num: u32,
    rate_den: u32,
    fifo_size: c_ulong,
    reserved: [u8; 64],
}

/// `struct snd_pcm_info`.
#[repr(C)]
struct Info {
    device: u32,
    subdevice: u32,
    stream: i32,
    card: i32,
    id: [u8; 64],
    name: [u8; 80],
    subname: [u8; 32],
    rest: [u8; 96],
}

const _: () = assert!(size_of::<HwParams>() == 608 && size_of::<Info>() == 288);

const MASK_ACCESS: usize = 0;
const MASK_FORMAT: usize = 1;
const CHANNELS: usize = 2;
const RATE: usize = 3;
const BUFFER_SIZE: usize = 9;
const ACCESS_RW_INTERLEAVED: u32 = 3;
const INTEGER: u32 = 1 << 2;

const fn ioc(dir: c_ulong, nr: c_ulong, size: usize) -> c_ulong {
    (dir << 30) | ((size as c_ulong) << 16) | ((b'A' as c_ulong) << 8) | nr
}
const READ: c_ulong = 2;
const READ_WRITE: c_ulong = 3;
const IOCTL_INFO: c_ulong = ioc(READ, 0x01, size_of::<Info>());
const IOCTL_HW_REFINE: c_ulong = ioc(READ_WRITE, 0x10, size_of::<HwParams>());
const IOCTL_HW_PARAMS: c_ulong = ioc(READ_WRITE, 0x11, size_of::<HwParams>());
const IOCTL_PREPARE: c_ulong = ioc(0, 0x40, 0);
const IOCTL_DROP: c_ulong = ioc(0, 0x43, 0);

/// A sample format a card may take, by its ALSA number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    S16 = 2,
    S32 = 10,
}

impl Format {
    pub(crate) const ALL: [Format; 2] = [Format::S16, Format::S32];
}

/// What a card was set up for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Setup {
    pub format: Format,
    pub channels: u32,
    pub rate: u32,
    /// Frames the card buffers: a clip no longer than this is written without waiting.
    pub buffer: u32,
}

/// What a card says it can do, before anything is asked of it.
#[derive(Debug)]
pub(crate) struct Abilities {
    pub name: String,
    /// ALSA format numbers.
    pub formats: Vec<u32>,
    pub channels: (u32, u32),
    pub rates: (u32, u32),
}

impl HwParams {
    /// Everything allowed: what `snd_pcm_hw_params_any` makes.
    fn any() -> Self {
        // SAFETY: the struct is integers and arrays of them, for which all zeroes is a value.
        let mut p: Self = unsafe { std::mem::zeroed() };
        p.masks = [Mask { bits: [u32::MAX; 8] }; 3];
        p.intervals = [Interval { min: 0, max: u32::MAX, flags: 0 }; 12];
        (p.rmask, p.info) = (u32::MAX, u32::MAX);
        p
    }

    fn only(&mut self, mask: usize, bit: u32) {
        self.masks[mask].bits = [0; 8];
        self.masks[mask].bits[(bit / 32) as usize] = 1 << (bit % 32);
    }

    fn exactly(&mut self, interval: usize, value: u32) {
        self.intervals[interval] = Interval { min: value, max: value, flags: INTEGER };
    }
}

fn check(result: i32) -> io::Result<()> {
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// The playback nodes under `/dev/snd`, in name order.
pub(crate) fn nodes() -> io::Result<Vec<String>> {
    let mut nodes: Vec<String> = std::fs::read_dir("/dev/snd")?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("pcm") && n.ends_with('p')).collect();
    nodes.sort();
    Ok(nodes)
}

pub(crate) struct Pcm {
    file: File,
    pub setup: Setup,
}

/// Opens a node without waiting for one that is in use, which fails with `EAGAIN` instead.
fn open(node: &str) -> io::Result<File> {
    let file = OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(format!("/dev/snd/{node}"))?;
    // Writes are to wait for room, though.
    // SAFETY: a plain fcntl on a descriptor we own.
    check(unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, 0) })?;
    Ok(file)
}

/// What `node` can do. Opens it, so it fails while something else plays through it.
pub(crate) fn abilities(node: &str) -> io::Result<Abilities> {
    let file = open(node)?;
    // SAFETY: zeroes are a value for `Info`; each ioctl gets the struct its number was built from.
    let mut info: Info = unsafe { std::mem::zeroed() };
    let name = match check(unsafe { libc::ioctl(file.as_raw_fd(), IOCTL_INFO, &mut info) }) {
        Ok(()) => String::from_utf8_lossy(&info.name).trim_end_matches('\0').to_string(),
        Err(_) => String::new(),
    };
    let mut p = HwParams::any();
    p.only(MASK_ACCESS, ACCESS_RW_INTERLEAVED);
    check(unsafe { libc::ioctl(file.as_raw_fd(), IOCTL_HW_REFINE, &mut p) })?;
    let formats = (0..64).filter(|f| p.masks[MASK_FORMAT].bits[(f / 32) as usize] & (1 << (f % 32)) != 0).collect();
    let range = |i: usize| (p.intervals[i].min, p.intervals[i].max);
    Ok(Abilities { name, formats, channels: range(CHANNELS), rates: range(RATE) })
}

impl Pcm {
    /// Opens `node` set up for the first of `rates` it takes, in the fewest channels it has, 16-bit if it can.
    pub(crate) fn open(node: &str, rates: &[u32]) -> io::Result<Self> {
        let file = open(node)?;
        let mut last = io::Error::other("no rate to try");
        // A buffer that holds a whole cue is asked for first, so a write never waits; a card may refuse it.
        for roomy in [true, false] {
            for format in Format::ALL {
                for &rate in rates {
                    let mut p = HwParams::any();
                    p.only(MASK_ACCESS, ACCESS_RW_INTERLEAVED);
                    p.only(MASK_FORMAT, format as u32);
                    p.exactly(RATE, rate);
                    if roomy {
                        p.intervals[BUFFER_SIZE].min = rate / 2;
                    }
                    // SAFETY: the ioctl gets the struct its number was built from.
                    match check(unsafe { libc::ioctl(file.as_raw_fd(), IOCTL_HW_PARAMS, &mut p) }) {
                        Ok(()) => {
                            let setup = Setup { format, channels: p.intervals[CHANNELS].min, rate: p.intervals[RATE].min, buffer: p.intervals[BUFFER_SIZE].min };
                            return Ok(Self { file, setup });
                        }
                        Err(e) => last = e,
                    }
                }
            }
        }
        Err(last)
    }

    /// Stops whatever is playing and readies the card for what is written next.
    pub(crate) fn restart(&mut self) -> io::Result<()> {
        // SAFETY: argument-less ioctls on a descriptor we own. Drop fails on a stream never started, which is fine.
        unsafe { libc::ioctl(self.file.as_raw_fd(), IOCTL_DROP) };
        check(unsafe { libc::ioctl(self.file.as_raw_fd(), IOCTL_PREPARE) })
    }

    /// Hands the card `frames` (interleaved, in its own setup) to play after what it already has, waiting for room.
    pub(crate) fn write(&mut self, frames: &[u8]) -> io::Result<()> {
        self.file.write_all(frames)
    }
}

/// `struct snd_ctl_elem_id`.
#[repr(C)]
#[derive(Clone, Copy)]
struct ElemId {
    numid: u32,
    iface: i32,
    device: u32,
    subdevice: u32,
    name: [u8; 44],
    index: u32,
}

/// `struct snd_ctl_elem_list`.
#[repr(C)]
struct ElemList {
    offset: u32,
    space: u32,
    used: u32,
    count: u32,
    pids: *mut ElemId,
    reserved: [u8; 50],
}

/// `struct snd_ctl_elem_info`, its value union as the words the kinds read here keep in it.
#[repr(C)]
struct ElemInfo {
    id: ElemId,
    kind: i32,
    access: u32,
    count: u32,
    owner: i32,
    /// An integer's min, max and step; or an enumeration's item count and item (two `u32` in the first), then the
    /// item's name from the second on.
    value: [i64; 16],
    reserved: [u8; 64],
}

/// `struct snd_ctl_elem_value`.
#[repr(C)]
struct ElemValue {
    id: ElemId,
    indirect: u32,
    /// `long` for a switch or an integer; an enumeration's are `u32` packed into them.
    value: [i64; 128],
    reserved: [u8; 128],
}

const _: () = assert!(size_of::<ElemId>() == 64 && size_of::<ElemList>() == 80 && size_of::<ElemInfo>() == 272 && size_of::<ElemValue>() == 1224);

const fn ctl(nr: c_ulong, size: usize) -> c_ulong {
    (READ_WRITE << 30) | ((size as c_ulong) << 16) | ((b'U' as c_ulong) << 8) | nr
}
const IOCTL_ELEM_LIST: c_ulong = ctl(0x10, size_of::<ElemList>());
const IOCTL_ELEM_INFO: c_ulong = ctl(0x11, size_of::<ElemInfo>());
const IOCTL_ELEM_READ: c_ulong = ctl(0x12, size_of::<ElemValue>());

const KIND_BOOLEAN: i32 = 1;
const KIND_INTEGER: i32 = 2;
const KIND_ENUMERATED: i32 = 3;

/// One of a card's mixer controls, as it stands.
#[derive(Debug)]
pub(crate) struct Control {
    pub name: String,
    /// A value per channel: a level, a switch as 0 or 1, or an item's place in `items`.
    pub values: Vec<i64>,
    /// A level's least and most.
    pub range: Option<(i64, i64)>,
    /// What an enumeration's values name.
    pub items: Vec<String>,
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes.split(|b| *b == 0).next().unwrap_or_default()).into_owned()
}

/// Every switch, level and choice of the mixer at `/dev/snd/<node>` (`controlC0`). Read only.
pub(crate) fn controls(node: &str) -> io::Result<Vec<Control>> {
    let file = File::open(format!("/dev/snd/{node}"))?;
    let fd = file.as_raw_fd();
    // SAFETY, for every block here: all zeroes is a value for these structs, and each ioctl gets the struct its
    // number was built from; `pids` points at `space` ids that outlive the call.
    let mut list: ElemList = unsafe { std::mem::zeroed() };
    check(unsafe { libc::ioctl(fd, IOCTL_ELEM_LIST, &mut list) })?;
    let mut ids: Vec<ElemId> = vec![unsafe { std::mem::zeroed() }; list.count as usize];
    (list.space, list.pids) = (list.count, ids.as_mut_ptr());
    check(unsafe { libc::ioctl(fd, IOCTL_ELEM_LIST, &mut list) })?;
    ids.truncate(list.used as usize);

    let mut controls = Vec::new();
    for id in ids {
        let mut info: ElemInfo = unsafe { std::mem::zeroed() };
        info.id = id;
        if check(unsafe { libc::ioctl(fd, IOCTL_ELEM_INFO, &mut info) }).is_err() || ![KIND_BOOLEAN, KIND_INTEGER, KIND_ENUMERATED].contains(&info.kind) {
            continue;
        }
        let mut value: ElemValue = unsafe { std::mem::zeroed() };
        value.id = id;
        if check(unsafe { libc::ioctl(fd, IOCTL_ELEM_READ, &mut value) }).is_err() {
            continue;
        }
        let count = (info.count as usize).min(8);
        let enumerated = info.kind == KIND_ENUMERATED;
        // An enumeration's values are `u32`, two to each `long` here.
        let values = (0..count).map(|i| if enumerated { (value.value[i / 2] >> (32 * (i % 2))) & 0xFFFF_FFFF } else { value.value[i] }).collect();
        let mut items = Vec::new();
        if enumerated {
            for item in 0..(info.value[0] & 0xFFFF_FFFF).min(64) {
                let mut one: ElemInfo = unsafe { std::mem::zeroed() };
                one.id = id;
                one.value[0] = item << 32;
                if check(unsafe { libc::ioctl(fd, IOCTL_ELEM_INFO, &mut one) }).is_ok() {
                    let name: Vec<u8> = one.value[1..9].iter().flat_map(|w| w.to_le_bytes()).collect();
                    items.push(text(&name));
                }
            }
        }
        controls.push(Control { name: text(&id.name), values, range: (info.kind == KIND_INTEGER).then_some((info.value[0], info.value[1])), items });
    }
    Ok(controls)
}
