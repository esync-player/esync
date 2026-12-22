//! Writing ripped CD audio to FLAC, checked by decoding it again (like
//! `flac -V`), with the song's tags.

use crate::{Error, Result};
use std::path::Path;

/// Tags for one ripped song (Vorbis comment names and values).
pub type Tags = Vec<(String, String)>;

/// Encode 16-bit stereo little-endian CD audio to FLAC bytes.
pub fn encode(pcm: &[u8]) -> Result<Vec<u8>> {
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;
    let samples: Vec<i32> = pcm.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes([b[0], b[1]]) as i32).collect();
    let mut config = flacenc::config::Encoder::default();
    config.multithread = true;
    let config = config.into_verified().map_err(|e| Error::Other(format!("FLAC settings: {e:?}")))?;
    let source = flacenc::source::MemSource::from_samples(&samples, 2, 16, 44_100);
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
        .map_err(|e| Error::Other(format!("FLAC encoding failed: {e:?}")))?;
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).map_err(|e| Error::Other(format!("FLAC encoding failed: {e:?}")))?;
    Ok(sink.as_slice().to_vec())
}

/// Decode FLAC bytes back to 16-bit stereo little-endian audio.
pub fn decode(flac: &[u8]) -> Result<Vec<u8>> {
    let bad = |e: claxon::Error| Error::Other(format!("the FLAC file didn't decode: {e}"));
    let mut reader = claxon::FlacReader::new(std::io::Cursor::new(flac)).map_err(bad)?;
    let mut out = Vec::with_capacity(flac.len() * 2);
    for s in reader.samples() {
        out.extend_from_slice(&(s.map_err(bad)? as i16).to_le_bytes());
    }
    Ok(out)
}

/// Put a Vorbis comment block (the tags) and some padding (room for a
/// cover later) after the stream info of a fresh FLAC stream.
pub fn with_tags(flac: &[u8], tags: &Tags) -> Result<Vec<u8>> {
    // "fLaC", then the STREAMINFO block: 4-byte header + 34 bytes.
    if flac.len() < 42 || &flac[..4] != b"fLaC" || flac[4] & 0x7f != 0 {
        return Err(Error::Other("unexpected FLAC layout".into()));
    }
    let info_len = u32::from_be_bytes([0, flac[5], flac[6], flac[7]]) as usize;
    let frames_at = 8 + info_len;
    if flac[4] & 0x80 == 0 || frames_at > flac.len() {
        return Err(Error::Other("unexpected FLAC layout".into()));
    }
    let mut vc = Vec::new();
    let vendor = b"eSync";
    vc.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    vc.extend_from_slice(vendor);
    let tags: Vec<String> = tags.iter().filter(|(_, v)| !v.trim().is_empty()).map(|(k, v)| format!("{}={}", k.to_uppercase(), v.trim())).collect();
    vc.extend_from_slice(&(tags.len() as u32).to_le_bytes());
    for t in &tags {
        vc.extend_from_slice(&(t.len() as u32).to_le_bytes());
        vc.extend_from_slice(t.as_bytes());
    }
    if vc.len() >= 1 << 24 {
        return Err(Error::Other("tags too long".into()));
    }
    const PADDING: usize = 8192;
    let mut out = Vec::with_capacity(flac.len() + vc.len() + PADDING + 16);
    out.extend_from_slice(b"fLaC");
    out.push(0); // STREAMINFO, no longer the last block
    out.extend_from_slice(&flac[5..frames_at]);
    out.push(4); // VORBIS_COMMENT
    out.extend_from_slice(&(vc.len() as u32).to_be_bytes()[1..]);
    out.extend_from_slice(&vc);
    out.push(0x80 | 1); // PADDING, the last block
    out.extend_from_slice(&(PADDING as u32).to_be_bytes()[1..]);
    out.extend(std::iter::repeat_n(0, PADDING));
    out.extend_from_slice(&flac[frames_at..]);
    Ok(out)
}

/// Write `pcm` to `path` as FLAC with `tags`, after checking that the file
/// decodes to exactly the same audio (like `flac -V`). Written to a
/// temporary name first, so a half-written file never has the song's name.
pub fn write(path: &Path, pcm: &[u8], tags: &Tags) -> Result<()> {
    let bytes = with_tags(&encode(pcm)?, tags)?;
    if decode(&bytes)? != pcm {
        return Err(Error::Other("the FLAC file didn't decode to the same audio, so it wasn't saved".into()));
    }
    let tmp = path.with_extension("flac.part");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        Error::Other(format!("can't save {}: {e}", path.display()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_with_tags() {
        // A second and a bit of a two-tone signal.
        let pcm: Vec<u8> = (0..50_000u32)
            .flat_map(|i| {
                let l = ((i as f32 * 0.05).sin() * 12_000.0) as i16;
                let r = ((i as f32 * 0.031).sin() * 9_000.0) as i16 ^ (i % 7) as i16;
                [l.to_le_bytes(), r.to_le_bytes()].concat()
            })
            .collect();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("01 - Song.flac");
        write(&path, &pcm, &vec![("TITLE".into(), "Song".into()), ("TRACKNUMBER".into(), "1".into()), ("GENRE".into(), " ".into())]).unwrap();
        let back = decode(&std::fs::read(&path).unwrap()).unwrap();
        assert!(back == pcm);
        let (vals, _, rate) = crate::tags::read_values(&path).unwrap();
        assert_eq!(rate, 44_100);
        assert_eq!(vals.get(&crate::tags::Field::Title).map(String::as_str), Some("Song"));
        assert!(!dir.path().join("01 - Song.flac.part").exists());
    }
}
#[cfg(test)]
mod lofty_check {
    #[test]
    fn lofty_can_edit_our_files() {
        use lofty::config::{ParseOptions, WriteOptions};
        use lofty::file::AudioFile;
        let pcm: Vec<u8> = (0..50_000u32).flat_map(|i| [((i * 7) % 200) as u8, 0, 1, (i % 5) as u8]).collect();
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.flac");
        super::write(&p, &pcm, &vec![("TITLE".into(), "x".into())]).unwrap();
        let mut f = lofty::flac::FlacFile::read_from(&mut std::fs::File::open(&p).unwrap(), ParseOptions::new()).unwrap();
        f.vorbis_comments_mut().unwrap().insert("ALBUM".into(), "Y".into());
        // A cover much bigger than the padding.
        use lofty::ogg::OggPictureStorage;
        let pic = lofty::picture::Picture::new_unchecked(
            lofty::picture::PictureType::CoverFront,
            Some(lofty::picture::MimeType::Jpeg),
            None,
            vec![7u8; 200_000],
        );
        f.insert_picture(pic, None).unwrap();
        f.save_to_path(&p, WriteOptions::default()).unwrap();
        let back = super::decode(&std::fs::read(&p).unwrap());
        assert!(back.is_ok(), "{back:?}");
        assert!(back.unwrap() == pcm);
    }
}
