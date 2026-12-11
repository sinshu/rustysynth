#![allow(dead_code)]

use std::io::Read;

use crate::binary_reader::BinaryReader;
use crate::error::SoundFontError;
use crate::four_cc::FourCC;
use crate::instrument::Instrument;
use crate::preset::Preset;
use crate::sample_header::SampleHeader;
use crate::soundfont_info::SoundFontInfo;
use crate::soundfont_parameters::SoundFontParameters;
use crate::soundfont_sampledata::SoundFontSampleData;

/// Reperesents a SoundFont.
#[derive(Debug)]
#[non_exhaustive]
pub struct SoundFont {
    pub(crate) info: SoundFontInfo,
    pub(crate) bits_per_sample: i32,
    pub(crate) wave_data: Vec<i16>,
    pub(crate) sample_headers: Vec<SampleHeader>,
    pub(crate) presets: Vec<Preset>,
    pub(crate) instruments: Vec<Instrument>,
}

impl SoundFont {
    /// Loads a SoundFont from the stream.
    ///
    /// # Arguments
    ///
    /// * `reader` - The data stream used to load the SoundFont.
    pub fn new<R: Read>(reader: &mut R) -> Result<Self, SoundFontError> {
        let chunk_id = BinaryReader::read_four_cc(reader)?;
        if chunk_id != b"RIFF" {
            return Err(SoundFontError::RiffChunkNotFound);
        }

        let _size = BinaryReader::read_i32(reader)?;

        let form_type = BinaryReader::read_four_cc(reader)?;
        if form_type != b"sfbk" {
            return Err(SoundFontError::InvalidRiffChunkType {
                expected: FourCC::from_bytes(*b"sfbk"),
                actual: form_type,
            });
        }

        let info = SoundFontInfo::new(reader)?;
        let sample_data = SoundFontSampleData::new(reader)?;
        let parameters = SoundFontParameters::new(reader)?;

        let sound_font = Self {
            info,
            bits_per_sample: sample_data.bits_per_sample,
            wave_data: sample_data.wave_data,
            sample_headers: parameters.sample_headers,
            presets: parameters.presets,
            instruments: parameters.instruments,
        };

        sound_font.sanity_check()?;

        Ok(sound_font)
    }

    fn sanity_check(&self) -> Result<(), SoundFontError> {
        // https://github.com/sinshu/rustysynth/issues/22
        // https://github.com/sinshu/rustysynth/issues/33
        // https://github.com/sinshu/rustysynth/pull/51
        for instrument in &self.instruments {
            for region in &instrument.regions {
                let start = region.get_sample_start();
                let end = region.get_sample_end();
                let start_loop = region.get_sample_start_loop();
                let end_loop = region.get_sample_end_loop();
                // let loop_mode = region.get_sample_modes();

                if start < 0
                    || start_loop < 0
                    || end as usize >= self.wave_data.len()
                    || end_loop as usize >= self.wave_data.len()
                    || end <= start
                // An invalid loop range no longer rejects the whole file.
                // The oscillator plays such a region once without looping.
                // https://github.com/sinshu/rustysynth/issues/55
                // || (loop_mode != LoopMode::NoLoop && start_loop >= end_loop)
                {
                    return Err(SoundFontError::SanityCheckFailed);
                }
            }
        }

        Ok(())
    }

    /// Gets the information of the SoundFont.
    pub fn get_info(&self) -> &SoundFontInfo {
        &self.info
    }

    /// Gets the bits per sample of the sample data.
    pub fn get_bits_per_sample(&self) -> i32 {
        self.bits_per_sample
    }

    /// Gets the sample data.
    pub fn get_wave_data(&self) -> &[i16] {
        &self.wave_data[..]
    }

    /// Gets the samples of the SoundFont.
    pub fn get_sample_headers(&self) -> &[SampleHeader] {
        &self.sample_headers[..]
    }

    /// Gets the presets of the SoundFont.
    pub fn get_presets(&self) -> &[Preset] {
        &self.presets[..]
    }

    /// Gets the instruments of the SoundFont.
    pub fn get_instruments(&self) -> &[Instrument] {
        &self.instruments[..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::{fs::File, path::PathBuf};

    fn samples_dir_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("samples")
    }

    #[test]
    fn test_load_reject_sf3() {
        let path = samples_dir_path().join("dummy.sf3");
        let mut file = File::open(&path).unwrap();
        assert!(matches!(
            SoundFont::new(&mut file),
            Err(SoundFontError::UnsupportedSampleFormat)
        ));
    }

    // smpl sub-chunk exists, but is zero-length.
    #[test]
    fn test_load_empty_samples() {
        let path = samples_dir_path().join("test_empty_samples.sf2");
        let mut file = File::open(&path).unwrap();
        assert!(matches!(
            SoundFont::new(&mut file),
            Err(SoundFontError::SampleDataNotFound)
        ));
    }

    fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = id.to_vec();
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        out
    }

    fn list(list_type: &[u8; 4], chunks: &[u8]) -> Vec<u8> {
        let mut payload = list_type.to_vec();
        payload.extend_from_slice(chunks);
        chunk(b"LIST", &payload)
    }

    fn fixed_name(name: &[u8]) -> Vec<u8> {
        let mut out = name.to_vec();
        out.resize(20, 0);
        out
    }

    fn preset_record(name: &[u8], bag_index: u16) -> Vec<u8> {
        let mut out = fixed_name(name);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&bag_index.to_le_bytes());
        out.extend_from_slice(&[0; 12]);
        out
    }

    fn instrument_record(name: &[u8], bag_index: u16) -> Vec<u8> {
        let mut out = fixed_name(name);
        out.extend_from_slice(&bag_index.to_le_bytes());
        out
    }

    fn bag_records(indices: &[u16]) -> Vec<u8> {
        let mut out = Vec::new();
        for index in indices {
            out.extend_from_slice(&index.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
        }
        out
    }

    fn generator_record(generator_type: u16, value: u16) -> Vec<u8> {
        let mut out = generator_type.to_le_bytes().to_vec();
        out.extend_from_slice(&value.to_le_bytes());
        out
    }

    // Minimal SF2 with one preset, one instrument and one sample. The bag
    // index lists (including terminal records) are parameters so malformed
    // variants can be built by changing a single list.
    fn build_sf2(
        preset_bags: &[u16],
        preset_generators: &[u16],
        instrument_bags: &[u16],
        instrument_generators: &[u16],
    ) -> Vec<u8> {
        let mut phdr = Vec::new();
        for (i, bag_index) in preset_bags.iter().enumerate() {
            let name: &[u8] = if i + 1 == preset_bags.len() {
                b"EOP"
            } else {
                b"preset"
            };
            phdr.extend_from_slice(&preset_record(name, *bag_index));
        }

        let mut inst = Vec::new();
        for (i, bag_index) in instrument_bags.iter().enumerate() {
            let name: &[u8] = if i + 1 == instrument_bags.len() {
                b"EOI"
            } else {
                b"instrument"
            };
            inst.extend_from_slice(&instrument_record(name, *bag_index));
        }

        let mut sample_header = fixed_name(b"sample");
        for value in [0i32, 2, 0, 2, 44100] {
            sample_header.extend_from_slice(&value.to_le_bytes());
        }
        sample_header.push(60);
        sample_header.push(0);
        sample_header.extend_from_slice(&0u16.to_le_bytes());
        sample_header.extend_from_slice(&1u16.to_le_bytes());
        sample_header.extend_from_slice(&[0; 46]);

        let mut pdta = Vec::new();
        pdta.extend_from_slice(&chunk(b"phdr", &phdr));
        pdta.extend_from_slice(&chunk(b"pbag", &bag_records(preset_generators)));
        pdta.extend_from_slice(&chunk(b"pmod", &[0; 4]));
        // One real generator (instrument 0) plus the terminator record.
        let mut pgen = generator_record(41, 0);
        pgen.extend_from_slice(&generator_record(0, 0));
        pdta.extend_from_slice(&chunk(b"pgen", &pgen));
        pdta.extend_from_slice(&chunk(b"inst", &inst));
        pdta.extend_from_slice(&chunk(b"ibag", &bag_records(instrument_generators)));
        pdta.extend_from_slice(&chunk(b"imod", &[0; 4]));
        // One real generator (sample 0) plus the terminator record.
        let mut igen = generator_record(53, 0);
        igen.extend_from_slice(&generator_record(0, 0));
        pdta.extend_from_slice(&chunk(b"igen", &igen));
        pdta.extend_from_slice(&chunk(b"shdr", &sample_header));

        let mut smpl = Vec::new();
        for _ in 0..4 {
            smpl.extend_from_slice(&0i16.to_le_bytes());
        }

        let mut body = b"sfbk".to_vec();
        body.extend_from_slice(&list(b"INFO", &[]));
        body.extend_from_slice(&list(b"sdta", &chunk(b"smpl", &smpl)));
        body.extend_from_slice(&list(b"pdta", &pdta));

        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn test_load_minimal_sf2() {
        let data = build_sf2(&[0, 1], &[0, 1], &[0, 1], &[0, 1]);
        assert!(SoundFont::new(&mut data.as_slice()).is_ok());
    }

    #[test]
    fn test_load_non_monotonic_instrument_bag_rejected() {
        let data = build_sf2(&[0, 1], &[0, 1], &[0, 3], &[0, 65535, 0, 65535]);
        assert!(matches!(
            SoundFont::new(&mut data.as_slice()),
            Err(SoundFontError::InvalidZoneList)
        ));
    }

    #[test]
    fn test_load_terminal_instrument_bag_index_rejected() {
        let data = build_sf2(&[0, 1], &[0, 1], &[0, 1], &[0, 5]);
        assert!(matches!(
            SoundFont::new(&mut data.as_slice()),
            Err(SoundFontError::InvalidZoneList)
        ));
    }

    #[test]
    fn test_load_terminal_instrument_index_rejected() {
        let data = build_sf2(&[0, 1], &[0, 1], &[0, 5], &[0, 1]);
        assert!(matches!(
            SoundFont::new(&mut data.as_slice()),
            Err(SoundFontError::InvalidInstrument(0))
        ));
    }

    #[test]
    fn test_load_non_monotonic_preset_bag_rejected() {
        let data = build_sf2(&[0, 65535, 0, 65535], &[0, 1], &[0, 1], &[0, 1]);
        assert!(matches!(
            SoundFont::new(&mut data.as_slice()),
            Err(SoundFontError::InvalidPresetList)
        ));
    }

    #[test]
    fn test_load_terminal_preset_index_rejected() {
        let data = build_sf2(&[0, 5], &[0, 1], &[0, 1], &[0, 1]);
        assert!(matches!(
            SoundFont::new(&mut data.as_slice()),
            Err(SoundFontError::InvalidPreset(0))
        ));
    }

    #[test]
    fn test_load_non_monotonic_instrument_list_rejected() {
        let data = build_sf2(&[0, 1], &[0, 1], &[1, 0, 1], &[0, 1]);
        assert!(matches!(
            SoundFont::new(&mut data.as_slice()),
            Err(SoundFontError::InvalidInstrumentList)
        ));
    }

    #[test]
    fn test_load_non_monotonic_preset_generator_rejected() {
        let data = build_sf2(&[0, 1], &[1, 0, 1], &[0, 1], &[0, 1]);
        assert!(matches!(
            SoundFont::new(&mut data.as_slice()),
            Err(SoundFontError::InvalidZoneList)
        ));
    }

    #[test]
    fn test_load_terminal_preset_bag_index_rejected() {
        let data = build_sf2(&[0, 1], &[0, 5], &[0, 1], &[0, 1]);
        assert!(matches!(
            SoundFont::new(&mut data.as_slice()),
            Err(SoundFontError::InvalidZoneList)
        ));
    }

    #[test]
    fn test_load_decreasing_instrument_modulator_rejected() {
        let mut data = build_sf2(&[0, 1], &[0, 1], &[0, 1], &[0, 1]);

        // The builder writes a zero modulator index in every bag record.
        // Patch the first ibag record's modulator index to 1, so the
        // indices decrease (1, 0). The chunk payload follows the 4-byte
        // ID and the 4-byte size; each record is (generator, modulator).
        let payload_start = data
            .windows(4)
            .position(|window| window == b"ibag")
            .unwrap()
            + 8;
        data[payload_start + 2..payload_start + 4].copy_from_slice(&1u16.to_le_bytes());

        assert!(matches!(
            SoundFont::new(&mut data.as_slice()),
            Err(SoundFontError::InvalidZoneList)
        ));
    }
}
