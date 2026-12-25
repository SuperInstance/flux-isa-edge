//! The envelope around a program that says which FLUX version it is for.
//!
//! The five FLUX versions use the same opcode numbers for different things.
//! The envelope goes around [`Bytecode::encode`]'s bytes and renumbers
//! nothing. Specification:
//! <https://github.com/SuperInstance/flux-isa/blob/main/docs/ENVELOPE.md>
//!
//! | Offset | Size | What |
//! |---|---|---|
//! | 0 | 4 | `89 46 4C 58` |
//! | 4 | 1 | envelope version: 1 |
//! | 5 | 1 | dialect |
//! | 6 | 2 | zero |
//! | 8 | 4 | payload length, little-endian |
//! | 12 | 4 | CRC-32 of bytes 4 to 11 and the payload, little-endian |
//! | 16 | | payload |
//!
//! The CRC finds accidents, not attackers.

use thiserror::Error;

use crate::bytecode::Bytecode;

/// First four bytes of every envelope.
pub const MAGIC: [u8; 4] = [0x89, b'F', b'L', b'X'];
/// Envelope version written and read here.
pub const VERSION: u8 = 1;
/// The dialect of this crate.
pub const DIALECT: u8 = 3;
const HEADER: usize = 16;

/// Why [`open`] refused.
#[derive(Debug, Error)]
pub enum EnvelopeError {
    #[error("not a FLUX envelope")]
    NotAnEnvelope,
    #[error("unsupported envelope version {0}")]
    UnsupportedVersion(u8),
    #[error("bytes 6 and 7 of the envelope are not zero")]
    NotZero,
    #[error("program is for dialect {0} ({name}), this is {DIALECT} (edge)", name = dialect_name(*.0))]
    WrongDialect(u8),
    #[error("wrong length: more or fewer bytes than the envelope says")]
    WrongLength,
    #[error("CRC does not match: the program is damaged")]
    BadCrc,
    #[error("bad program in a sound envelope")]
    Payload,
}

/// The name of a dialect number.
pub fn dialect_name(dialect: u8) -> &'static str {
    match dialect {
        1 => "python",
        2 => "std",
        3 => "edge",
        4 => "c",
        5 => "mini",
        _ => "unknown",
    }
}

/// The zlib CRC-32 of the two slices one after the other.
fn crc32(head: &[u8], payload: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in head.iter().chain(payload) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

/// Put the envelope around a program.
///
/// Panics on a program of 4 GiB or more.
pub fn seal(program: &Bytecode) -> Vec<u8> {
    let payload = program.encode();
    let length = u32::try_from(payload.len()).expect("program too large for an envelope");
    let mut out = Vec::with_capacity(HEADER + payload.len());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&[VERSION, DIALECT, 0, 0]);
    out.extend_from_slice(&length.to_le_bytes());
    let crc = crc32(&out[4..12], &payload);
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&payload);
    out
}

/// Take a sealed program out of its envelope. Never accepts a bare program.
pub fn open(bytes: &[u8]) -> Result<Bytecode, EnvelopeError> {
    if bytes.len() < HEADER {
        return Err(EnvelopeError::WrongLength);
    }
    let (head, payload) = bytes.split_at(HEADER);
    if head[..4] != MAGIC {
        return Err(EnvelopeError::NotAnEnvelope);
    }
    if head[4] != VERSION {
        return Err(EnvelopeError::UnsupportedVersion(head[4]));
    }
    if head[6..8] != [0, 0] {
        return Err(EnvelopeError::NotZero);
    }
    if head[5] != DIALECT {
        return Err(EnvelopeError::WrongDialect(head[5]));
    }
    let length = u32::from_le_bytes([head[8], head[9], head[10], head[11]]);
    if u64::from(length) != payload.len() as u64 {
        return Err(EnvelopeError::WrongLength);
    }
    let crc = u32::from_le_bytes([head[12], head[13], head[14], head[15]]);
    if crc32(&head[4..12], payload) != crc {
        return Err(EnvelopeError::BadCrc);
    }
    Bytecode::decode(payload).ok_or(EnvelopeError::Payload)
}
