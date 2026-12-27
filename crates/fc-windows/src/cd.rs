//! Audio CD track extraction: sector arithmetic and the WAV file.
//!
//! The behaviour of the original's ripper, including that the last sector of
//! each track is not read and that a failed read ends the file early without
//! reporting an error.

use std::fs::File;
use std::io::{self, Write};
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use fc_engine::platform::CdError;

/// Bytes of audio in one raw CD sector.
pub(crate) const SECTOR_BYTES: usize = 2352;
/// Size of `CDROM_TOC`: length, first and last track, 100 entries of 8 bytes.
pub(crate) const TOC_BYTES: usize = 804;
/// Sectors requested per read.
const CHUNK_SECTORS: i32 = 13;
/// Track addresses count from 00:00:00, two seconds before sector 0.
const LEAD_IN_SECTORS: i32 = 150;
const WAV_HEADER_BYTES: usize = 46;

/// The table of contents of a disc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Toc {
    first_track: u8,
    last_track: u8,
    /// Frame address of each entry; the one after the last track is the
    /// lead-out.
    addresses: [i32; 100],
}

impl Toc {
    /// Decodes a `CDROM_TOC` with addresses in minute, second, frame form.
    pub(crate) fn parse(raw: &[u8; TOC_BYTES]) -> Self {
        let mut addresses = [0; 100];
        // Each TRACK_DATA ends with the address bytes [0, M, S, F].
        for (address, entry) in addresses.iter_mut().zip(raw[4..].as_chunks::<8>().0) {
            *address =
                i32::from(entry[5]) * 60 * 75 + i32::from(entry[6]) * 75 + i32::from(entry[7]);
        }
        Self {
            first_track: raw[2],
            last_track: raw[3],
            addresses,
        }
    }

    /// First sector of `track` and the index of its last sector. The original
    /// uses the latter as an exclusive bound. `None` for a track not listed.
    fn track_sectors(&self, track: u32) -> Option<Range<i32>> {
        let track = u8::try_from(track).ok()?;
        if track < self.first_track.max(1) || track > self.last_track {
            return None;
        }
        // Entries are indexed as if the first track were number 1.
        let start = self.addresses.get(usize::from(track) - 1)? - LEAD_IN_SECTORS;
        let end = self.addresses.get(usize::from(track))? - LEAD_IN_SECTORS - 1;
        Some(start..end)
    }

    /// Index of the last sector of the last track.
    fn last_sector(&self) -> Option<i32> {
        self.track_sectors(u32::from(self.last_track))
            .map(|sectors| sectors.end)
    }
}

/// The drive operations extraction needs.
pub(crate) trait CdDrive {
    fn is_ready(&mut self) -> bool;
    fn read_toc(&mut self) -> Option<Toc>;
    /// Prevents or allows ejection.
    fn set_locked(&mut self, locked: bool) -> bool;
    /// Fills `buffer`, `SECTOR_BYTES` per sector, starting at sector `first`.
    fn read_sectors(&mut self, first: i32, buffer: &mut [u8]) -> bool;
}

/// The header of yeti's `WaveWriter` for 44.1 kHz, 16-bit stereo.
fn wav_header(data_bytes: u32) -> [u8; WAV_HEADER_BYTES] {
    let riff_bytes = data_bytes.wrapping_add(38);
    let fields: [&[u8]; 12] = [
        b"RIFF",
        &riff_bytes.to_le_bytes(),
        b"WAVEfmt ",
        // WAVEFORMATEX, with its (empty) extension size.
        &18u32.to_le_bytes(),
        &1u16.to_le_bytes(),
        &2u16.to_le_bytes(),
        &44_100u32.to_le_bytes(),
        &176_400u32.to_le_bytes(),
        &4u16.to_le_bytes(),
        &16u16.to_le_bytes(),
        &0u16.to_le_bytes(),
        b"data",
    ];
    let mut header = [0; WAV_HEADER_BYTES];
    let size = data_bytes.to_le_bytes();
    let bytes = fields.into_iter().flatten().chain(&size);
    for (target, &byte) in header.iter_mut().zip(bytes) {
        *target = byte;
    }
    header
}

/// Writes track `track` of the disc in `drive` to `output`.
///
/// `progress` receives the fraction read, and `cancel` is polled before the
/// first read and after each one; the partial file is left behind.
pub(crate) fn rip(
    drive: &mut impl CdDrive,
    track: u32,
    output: &Path,
    progress: &mut dyn FnMut(f32),
    cancel: &AtomicBool,
) -> Result<(), CdError> {
    if !drive.is_ready() {
        return Err(CdError::NotReady);
    }
    let toc = drive.read_toc().ok_or(CdError::NotReady)?;
    if !drive.set_locked(true) {
        return Err(CdError::NotReady);
    }
    let result = extract(drive, &toc, track, output, progress, cancel);
    drive.set_locked(false);
    result
}

fn extraction(error: io::Error) -> CdError {
    CdError::Extraction(error.to_string())
}

fn extract(
    drive: &mut impl CdDrive,
    toc: &Toc,
    track: u32,
    output: &Path,
    progress: &mut dyn FnMut(f32),
    cancel: &AtomicBool,
) -> Result<(), CdError> {
    let mut file = File::create(output).map_err(extraction)?;
    let sectors = toc.track_sectors(track);
    // The size is declared up front and never corrected.
    let total = sectors.as_ref().map_or(0, |sectors| {
        (sectors.end.wrapping_sub(sectors.start) as u32).wrapping_mul(SECTOR_BYTES as u32)
    });
    file.write_all(&wav_header(total)).map_err(extraction)?;
    // A track that is not on the disc yields an empty file.
    let (Some(sectors), Some(last_sector)) = (sectors, toc.last_sector()) else {
        return Ok(());
    };

    let canceled = || {
        if cancel.load(Ordering::Relaxed) {
            Err(CdError::Canceled)
        } else {
            Ok(())
        }
    };
    progress(0.0);
    canceled()?;

    let mut buffer = vec![0; CHUNK_SECTORS as usize * SECTOR_BYTES];
    let mut read = 0u32;
    for first in sectors.clone().step_by(CHUNK_SECTORS as usize) {
        let count = (sectors.end - first).min(CHUNK_SECTORS);
        let chunk = &mut buffer[..count as usize * SECTOR_BYTES];
        if first + count > last_sector || !drive.read_sectors(first, chunk) {
            break;
        }
        file.write_all(chunk).map_err(extraction)?;
        read = read.wrapping_add(chunk.len() as u32);
        progress(read as f32 / total as f32);
        canceled()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    /// A TOC whose entries sit at the given sector numbers, the last one being
    /// the lead-out.
    pub(crate) fn raw_toc(sectors: &[i32]) -> [u8; TOC_BYTES] {
        let mut raw = [0; TOC_BYTES];
        raw[2] = 1;
        raw[3] = sectors.len() as u8 - 1;
        for (entry, sector) in raw[4..].as_chunks_mut::<8>().0.iter_mut().zip(sectors) {
            let address = sector + LEAD_IN_SECTORS;
            entry[5] = (address / (60 * 75)) as u8;
            entry[6] = (address / 75 % 60) as u8;
            entry[7] = (address % 75) as u8;
        }
        raw
    }

    #[derive(Debug, Default)]
    struct FakeDrive {
        sectors: Vec<i32>,
        ready: bool,
        unlockable: bool,
        fail_at: Option<i32>,
        reads: Vec<(i32, usize)>,
        locks: Vec<bool>,
    }

    impl FakeDrive {
        fn new(sectors: &[i32]) -> Self {
            Self {
                sectors: sectors.to_vec(),
                ready: true,
                unlockable: true,
                ..Self::default()
            }
        }
    }

    impl CdDrive for FakeDrive {
        fn is_ready(&mut self) -> bool {
            self.ready
        }

        fn read_toc(&mut self) -> Option<Toc> {
            Some(Toc::parse(&raw_toc(&self.sectors)))
        }

        fn set_locked(&mut self, locked: bool) -> bool {
            self.locks.push(locked);
            self.unlockable
        }

        fn read_sectors(&mut self, first: i32, buffer: &mut [u8]) -> bool {
            if self.fail_at == Some(first) {
                return false;
            }
            let count = buffer.len() / SECTOR_BYTES;
            self.reads.push((first, count));
            // Each sector is filled with its number.
            let sectors = buffer.as_chunks_mut::<SECTOR_BYTES>().0;
            for (offset, sector) in sectors.iter_mut().enumerate() {
                sector.fill((first as usize + offset) as u8);
            }
            true
        }
    }

    fn run(
        drive: &mut FakeDrive,
        track: u32,
        cancel: &AtomicBool,
        name: &str,
    ) -> (Result<(), CdError>, Vec<u8>, Vec<f32>) {
        let dir = TestDir::new(name);
        let output = dir.join("piste é.wav");
        let mut progress = Vec::new();
        let result = rip(
            drive,
            track,
            &output,
            &mut |fraction| progress.push(fraction),
            cancel,
        );
        let written = std::fs::read(&output).unwrap_or_default();
        (result, written, progress)
    }

    fn data_size(wav: &[u8]) -> u32 {
        u32::from_le_bytes(wav[42..46].try_into().expect("four bytes"))
    }

    #[test]
    fn header_matches_the_original() {
        #[rustfmt::skip]
        let expected: [u8; 46] = [
            b'R', b'I', b'F', b'F', 0x26, 0x01, 0, 0,
            b'W', b'A', b'V', b'E', b'f', b'm', b't', b' ',
            18, 0, 0, 0, 1, 0, 2, 0,
            0x44, 0xAC, 0, 0, 0x10, 0xB1, 0x02, 0,
            4, 0, 16, 0, 0, 0,
            b'd', b'a', b't', b'a', 0, 1, 0, 0,
        ];
        assert_eq!(wav_header(256), expected);
    }

    #[test]
    fn toc_addresses_are_minutes_seconds_frames() {
        // 1 min 2 s 3 frames = 4653 frames.
        let mut raw = [0; TOC_BYTES];
        (raw[2], raw[3]) = (1, 1);
        raw[4 + 5..4 + 8].copy_from_slice(&[0, 2, 0]);
        raw[12 + 5..12 + 8].copy_from_slice(&[1, 2, 3]);
        let toc = Toc::parse(&raw);
        assert_eq!(toc.track_sectors(1), Some(0..4653 - 151));
        assert_eq!(toc.track_sectors(0), None);
        assert_eq!(toc.track_sectors(2), None);
        assert_eq!(toc.track_sectors(u32::MAX), None);
    }

    #[test]
    fn last_sector_of_a_track_is_left_out() {
        let mut drive = FakeDrive::new(&[0, 30, 100]);
        let (result, wav, progress) = run(&mut drive, 1, &AtomicBool::new(false), "cd-full");
        assert_eq!(result, Ok(()));
        // Track 1 holds sectors 0..=29; sector 29 is never read.
        assert_eq!(drive.reads, [(0, 13), (13, 13), (26, 3)]);
        assert_eq!(wav.len(), 46 + 29 * SECTOR_BYTES);
        assert_eq!(data_size(&wav), 29 * 2352);
        assert_eq!(wav[46 + 28 * SECTOR_BYTES], 28);
        assert_eq!(progress, [0.0, 13.0 / 29.0, 26.0 / 29.0, 1.0]);
        assert_eq!(drive.locks, [true, false]);
    }

    #[test]
    fn last_track_stops_before_the_lead_out() {
        let mut drive = FakeDrive::new(&[0, 30, 57]);
        let (result, wav, _) = run(&mut drive, 2, &AtomicBool::new(false), "cd-last");
        assert_eq!(result, Ok(()));
        assert_eq!(drive.reads, [(30, 13), (43, 13)]);
        assert_eq!(data_size(&wav), 26 * 2352);
    }

    #[test]
    fn a_read_error_leaves_a_short_file_and_succeeds() {
        let mut drive = FakeDrive::new(&[0, 30, 100]);
        drive.fail_at = Some(13);
        let (result, wav, _) = run(&mut drive, 1, &AtomicBool::new(false), "cd-short");
        assert_eq!(result, Ok(()));
        assert_eq!(wav.len(), 46 + 13 * SECTOR_BYTES);
        assert_eq!(data_size(&wav), 29 * 2352);
        assert_eq!(drive.locks, [true, false]);
    }

    #[test]
    fn a_track_that_is_not_on_the_disc_gives_an_empty_file() {
        let mut drive = FakeDrive::new(&[0, 30]);
        let (result, wav, progress) = run(&mut drive, 9, &AtomicBool::new(false), "cd-absent");
        assert_eq!(result, Ok(()));
        assert_eq!(wav, wav_header(0));
        assert!(progress.is_empty());
    }

    #[test]
    fn cancellation_stops_reading_and_unlocks() {
        let mut drive = FakeDrive::new(&[0, 100, 200]);
        let (result, wav, _) = run(&mut drive, 1, &AtomicBool::new(true), "cd-cancel");
        assert_eq!(result, Err(CdError::Canceled));
        assert!(drive.reads.is_empty());
        assert_eq!(wav.len(), 46);
        assert_eq!(drive.locks, [true, false]);

        let dir = TestDir::new("cd-cancel-late");
        let cancel = AtomicBool::new(false);
        let mut drive = FakeDrive::new(&[0, 100, 200]);
        let result = rip(
            &mut drive,
            1,
            &dir.join("t.wav"),
            &mut |fraction| cancel.store(fraction > 0.0, Ordering::Relaxed),
            &cancel,
        );
        assert_eq!(result, Err(CdError::Canceled));
        assert_eq!(drive.reads, [(0, 13)]);
    }

    #[test]
    fn drive_refusals() {
        let mut drive = FakeDrive::new(&[0, 30]);
        drive.ready = false;
        let (result, wav, _) = run(&mut drive, 1, &AtomicBool::new(false), "cd-unready");
        assert_eq!(result, Err(CdError::NotReady));
        assert!(wav.is_empty() && drive.locks.is_empty());

        let mut drive = FakeDrive::new(&[0, 30]);
        drive.unlockable = false;
        let (result, wav, _) = run(&mut drive, 1, &AtomicBool::new(false), "cd-unlock");
        assert_eq!(result, Err(CdError::NotReady));
        assert!(wav.is_empty());
    }

    #[test]
    fn an_unwritable_output_is_reported() {
        let dir = TestDir::new("cd-unwritable");
        let mut drive = FakeDrive::new(&[0, 30]);
        let result = rip(
            &mut drive,
            1,
            &dir.join("no such folder\\t.wav"),
            &mut |_| {},
            &AtomicBool::new(false),
        );
        assert!(matches!(result, Err(CdError::Extraction(_))), "{result:?}");
        assert_eq!(drive.locks, [true, false]);
    }
}
