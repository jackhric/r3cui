use std::io;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O: {0}")]
    Io(#[from] io::Error),
    #[error("not connected")]
    NotConnected,
    #[error("the Apple TV closed the connection")]
    Closed,
    #[error("no answer from the Apple TV in time")]
    Timeout,
    #[error("nothing at that address announces an Apple TV remote service")]
    NotFound,
    #[error("the Apple TV does not know this remote: it has to be paired first")]
    NotPaired,
    #[error("the pairing code must be four digits")]
    InvalidCode,
    #[error("wrong pairing code")]
    WrongCode,
    #[error("pairing refused by the Apple TV: error {0}")]
    Refused(u8),
    #[error("the Apple TV asks to wait {0} s before pairing again")]
    BackOff(u64),
    #[error("the Apple TV answered with an error: {0}")]
    Remote(String),
    #[error("unexpected message from the Apple TV: {0}")]
    Unexpected(&'static str),
    #[error("malformed message: {0}")]
    Malformed(&'static str),
    #[error("message of {0} bytes is over the limit")]
    TooLarge(usize),
    #[error("cryptography: {0}")]
    Crypto(&'static str),
    #[error("the stored credentials are not four hexadecimal parts")]
    Credentials,
}
