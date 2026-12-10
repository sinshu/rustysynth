#![allow(dead_code)]

use std::io::Read;

use crate::binary_reader::BinaryReader;
use crate::error::SoundFontError;
use crate::four_cc::FourCC;
use crate::read_counter::ReadCounter;

#[non_exhaustive]
pub(crate) struct SoundFontSampleData {
    pub bits_per_sample: i32,
    pub wave_data: Vec<i16>,
}

impl SoundFontSampleData {
    pub(crate) fn new<R: Read>(reader: &mut R) -> Result<Self, SoundFontError> {
        let chunk_id = BinaryReader::read_four_cc(reader)?;
        if chunk_id != b"LIST" {
            return Err(SoundFontError::ListChunkNotFound);
        }

        let end = BinaryReader::read_u32(reader)? as usize;
        let reader = &mut ReadCounter::new(reader);

        let list_type = BinaryReader::read_four_cc(reader)?;
        if list_type != b"sdta" {
            return Err(SoundFontError::InvalidListChunkType {
                expected: FourCC::from_bytes(*b"sdta"),
                actual: list_type,
            });
        }

        let mut wave_data: Option<Vec<i16>> = None;

        while reader.bytes_read() < end {
            let id = BinaryReader::read_four_cc(reader)?;
            let size = BinaryReader::read_u32(reader)? as usize;

            match id.as_bytes() {
                b"smpl" => {
                    if wave_data.is_some() || size % 2 != 0 {
                        return Err(SoundFontError::InvalidSampleData);
                    }
                    wave_data = Some(BinaryReader::read_wave_data(reader, size)?);
                }
                b"sm24" => BinaryReader::discard_data(reader, size)?,
                _ => return Err(SoundFontError::ListContainsUnknownId(id)),
            }

            // RIFF chunks are word-aligned: an odd-sized chunk is followed by
            // one pad byte. It is counted in the enclosing LIST size, so only
            // skip it while bytes remain in the list; a list ending exactly
            // at the chunk payload has no pad byte to skip.
            if size % 2 == 1
                && reader.bytes_read() < end
                && !BinaryReader::discard_pad_byte(reader)?
            {
                break;
            }
        }

        let Some(wave_data) = wave_data else {
            return Err(SoundFontError::SampleDataNotFound);
        };

        if wave_data.len() < 2 {
            return Err(SoundFontError::SampleDataNotFound);
        }

        // SoundFont3 compressed sample format
        let four_cc = unsafe { std::slice::from_raw_parts(wave_data.as_ptr() as *const u8, 4) };
        if four_cc == b"OggS" {
            return Err(SoundFontError::UnsupportedSampleFormat);
        }

        Ok(Self {
            bits_per_sample: 16,
            wave_data,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::io::Cursor;

    #[test]
    fn test_load_odd_sized_sm24_chunk_with_pad_byte() {
        let mut payload = Vec::new();
        payload.extend_from_slice(b"sdta");

        // An odd-sized sm24 chunk, followed by its pad byte.
        payload.extend_from_slice(b"sm24");
        payload.extend_from_slice(&3u32.to_le_bytes());
        payload.extend_from_slice(&[0, 0, 0]);
        payload.push(0);

        payload.extend_from_slice(b"smpl");
        payload.extend_from_slice(&4u32.to_le_bytes());
        payload.extend_from_slice(&1i16.to_le_bytes());
        payload.extend_from_slice(&2i16.to_le_bytes());

        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"LIST");
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&payload);

        let mut reader = Cursor::new(bytes);
        let sample_data = SoundFontSampleData::new(&mut reader).unwrap();
        assert_eq!(sample_data.bits_per_sample, 16);
        assert_eq!(sample_data.wave_data, vec![1, 2]);
    }
}
