use std::fmt;
use std::io;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    /// No Stream Deck Plus hidraw node was found.
    NotFound,
    /// Reading from or writing to the device failed.
    Io(io::Error),
    /// Key index outside `0..KEY_COUNT`.
    InvalidKey(u8),
    /// The rectangle does not fit inside the touch strip.
    InvalidRegion { x: u16, y: u16, width: u16, height: u16 },
    /// The JPEG data to send was empty.
    EmptyImage,
    /// Encoding an image to JPEG failed.
    #[cfg(feature = "image")]
    Image(image::ImageError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotFound => write!(f, "no Stream Deck Plus found"),
            Error::Io(e) => write!(f, "device I/O error: {e}"),
            Error::InvalidKey(k) => write!(f, "invalid key index {k}"),
            Error::InvalidRegion { x, y, width, height } => {
                write!(f, "region {width}x{height} at ({x}, {y}) does not fit the touch strip")
            }
            Error::EmptyImage => write!(f, "image data is empty"),
            #[cfg(feature = "image")]
            Error::Image(e) => write!(f, "image encoding error: {e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            #[cfg(feature = "image")]
            Error::Image(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

#[cfg(feature = "image")]
impl From<image::ImageError> for Error {
    fn from(e: image::ImageError) -> Self {
        Error::Image(e)
    }
}
