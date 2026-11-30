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

    /// Plays `frames` (interleaved, in the card's own setup) from now, in place of whatever was playing.
    pub(crate) fn play(&mut self, frames: &[u8]) -> io::Result<()> {
        // SAFETY: argument-less ioctls on a descriptor we own. Drop fails on a stream never started, which is fine.
        unsafe { libc::ioctl(self.file.as_raw_fd(), IOCTL_DROP) };
        check(unsafe { libc::ioctl(self.file.as_raw_fd(), IOCTL_PREPARE) })?;
        self.file.write_all(frames)
    }
}
