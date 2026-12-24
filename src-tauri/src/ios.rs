//! iPhone and iPad: the few things only iOS needs.
//!
//! - The audio session is set to "playback", so music keeps going with the
//!   screen locked or another app open, and the lock screen shows it.
//!   A phone call, Siri or an alarm pauses the music and it carries on
//!   afterwards; unplugging the headphones pauses it.
//! - The music folder is eSync's own Documents/Music, which the Files app
//!   shows under On My iPhone > eSync (copy songs there from a computer).
//! - The DJ speaks with the iPhone's own voice (AVSpeechSynthesizer), like
//!   the Android phone does with its text-to-speech.

use crate::player::PlayerState;
use rbsync_player::engine::{Cmd, PlayState};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// eSync's Documents folder (what the Files app shows).
pub fn documents() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Documents"))
}

/// The music folder, made on first use.
pub fn music_folder() -> Option<PathBuf> {
    let p = documents()?.join("Music");
    let _ = std::fs::create_dir_all(&p);
    Some(p)
}

pub fn init(app: &AppHandle) {
    // Only the kind of sound for now: taking the speaker over would stop
    // another app's music just because eSync was opened.
    set_audio_category();
    rbsync_player::output::before_playing(take_over_audio);
    watch_audio(app);
    let _ = music_folder();
}

/// A path saved earlier, in the app's folder as it is now.
pub fn here(path: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) => crate::rebase_container(path, &home),
        Err(_) => path.to_string(),
    }
}

/// Songs from the cloud can be fetched again: keep them out of the device's
/// iCloud backup, which they would fill.
pub fn keep_out_of_backup(folder: &Path) {
    use objc2_foundation::{NSNumber, NSString, NSURLIsExcludedFromBackupKey, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&folder.to_string_lossy()));
    let yes = NSNumber::new_bool(true);
    if let Err(e) = unsafe { url.setResourceValue_forKey_error(Some(&yes), NSURLIsExcludedFromBackupKey) } {
        eprintln!("[ios] keeping songs out of the backup: {e:?}");
    }
}

fn set_audio_category() {
    use objc2_avf_audio::{AVAudioSession, AVAudioSessionCategoryPlayback};
    unsafe {
        let s = AVAudioSession::sharedInstance();
        let Some(cat) = AVAudioSessionCategoryPlayback else { return };
        // Setting it again would count as a change and close the open output.
        if &*s.category() == cat {
            return;
        }
        if let Err(e) = s.setCategory_error(cat) {
            eprintln!("[ios] audio session category: {e:?}");
        }
    }
}

/// Just before sound starts: eSync becomes the app that's playing. (The
/// category again too: iOS forgets it when its audio service restarts.)
fn take_over_audio() {
    objc2::rc::autoreleasepool(|_| {
        set_audio_category();
        if let Err(e) = unsafe { objc2_avf_audio::AVAudioSession::sharedInstance().setActive_error(true) } {
            eprintln!("[ios] audio session: {e:?}");
        }
    });
}

/// The music was playing when a call, Siri or another app took the sound.
static CUT_OFF: AtomicBool = AtomicBool::new(false);

/// Pause for calls, Siri and other apps' sound and carry on afterwards when
/// iOS says so; pause when the headphones are unplugged or disconnect.
fn watch_audio(app: &AppHandle) {
    use block2::RcBlock;
    use objc2_avf_audio::*;
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSNumber, NSString};
    use std::ptr::NonNull;

    fn number(n: &NSNotification, key: Option<&NSString>) -> Option<usize> {
        Some(n.userInfo()?.objectForKey(key?)?.downcast::<NSNumber>().ok()?.unsignedIntegerValue())
    }

    let center = NSNotificationCenter::defaultCenter();
    let h = app.clone();
    let interrupted = RcBlock::new(move |n: NonNull<NSNotification>| {
        let n = unsafe { n.as_ref() };
        let st = h.state::<PlayerState>();
        let Some(kind) = number(n, unsafe { AVAudioSessionInterruptionTypeKey }) else { return };
        if AVAudioSessionInterruptionType(kind) == AVAudioSessionInterruptionType::Began {
            if st.player().status().state == PlayState::Playing {
                CUT_OFF.store(true, Ordering::SeqCst);
                st.player().send(Cmd::Pause);
            }
            return;
        }
        let options = AVAudioSessionInterruptionOptions(number(n, unsafe { AVAudioSessionInterruptionOptionKey }).unwrap_or(0));
        let cut_off = CUT_OFF.swap(false, Ordering::SeqCst);
        if cut_off && options.contains(AVAudioSessionInterruptionOptions::ShouldResume) && st.player().status().state == PlayState::Paused {
            st.player().send(Cmd::Play);
        }
    });
    let h = app.clone();
    let rerouted = RcBlock::new(move |n: NonNull<NSNotification>| {
        let why = number(unsafe { n.as_ref() }, unsafe { AVAudioSessionRouteChangeReasonKey }).map(AVAudioSessionRouteChangeReason);
        if why == Some(AVAudioSessionRouteChangeReason::OldDeviceUnavailable) {
            // Not from the speaker after a call either.
            CUT_OFF.store(false, Ordering::SeqCst);
            h.state::<PlayerState>().player().send(Cmd::Pause);
        }
    });
    // Watched for as long as eSync runs, so the observers are never removed.
    unsafe {
        if let Some(name) = AVAudioSessionInterruptionNotification {
            std::mem::forget(center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &interrupted));
        }
        if let Some(name) = AVAudioSessionRouteChangeNotification {
            std::mem::forget(center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &rerouted));
        }
    }
}

/// Tell the lock screen whether its clock should run (souvlaki leaves that out).
pub fn set_playback_rate(playing: bool) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send, rc::Retained};
    use objc2_foundation::{NSNumber, NSString};
    unsafe {
        let center: Retained<AnyObject> = msg_send![class!(MPNowPlayingInfoCenter), defaultCenter];
        let info: Option<Retained<AnyObject>> = msg_send![&*center, nowPlayingInfo];
        let Some(info) = info else { return };
        let info: Retained<AnyObject> = msg_send![&*info, mutableCopy];
        let rate = NSNumber::new_f64(if playing { 1.0 } else { 0.0 });
        let key = NSString::from_str("MPNowPlayingInfoPropertyPlaybackRate");
        let _: () = msg_send![&*info, setObject: &*rate, forKey: &*key];
        let _: () = msg_send![&*center, setNowPlayingInfo: &*info];
    }
}

/// Full-screen visualizer: don't let the screen dim and lock.
#[tauri::command]
pub fn keep_screen_on(app: AppHandle, on: bool) -> Result<(), String> {
    app.run_on_main_thread(move || {
        use objc2::runtime::{AnyObject, Bool};
        use objc2::{class, msg_send, rc::Retained};
        unsafe {
            let ui: Retained<AnyObject> = msg_send![class!(UIApplication), sharedApplication];
            let _: () = msg_send![&*ui, setIdleTimerDisabled: Bool::new(on)];
        }
    })
    .map_err(|e| e.to_string())
}

/// Speak `text` with the iPhone's voice into a WAV file at `out`.
pub fn speak_to_file(text: &str, out: &Path) -> Result<(), String> {
    use block2::RcBlock;
    use objc2_avf_audio::{AVAudioBuffer, AVAudioCommonFormat, AVAudioPCMBuffer, AVSpeechSynthesisVoice, AVSpeechSynthesizer, AVSpeechUtterance};
    use objc2_foundation::NSString;
    use std::ptr::NonNull;

    // (rate, mono samples) as they come; an empty buffer means done.
    let (tx, rx) = mpsc::channel::<Option<(u32, Vec<i16>)>>();
    let synth = unsafe { AVSpeechSynthesizer::new() };
    let utterance = unsafe { AVSpeechUtterance::speechUtteranceWithString(&NSString::from_str(text)) };
    unsafe {
        // The phone's language (its default voice), at a relaxed radio pace.
        if let Some(v) = AVSpeechSynthesisVoice::voiceWithLanguage(None) {
            utterance.setVoice(Some(&v));
        }
        utterance.setRate(0.48);
    }
    let block = RcBlock::new(move |buf: NonNull<AVAudioBuffer>| {
        let buf: &AVAudioBuffer = unsafe { buf.as_ref() };
        let Some(pcm) = buf.downcast_ref::<AVAudioPCMBuffer>() else {
            let _ = tx.send(None);
            return;
        };
        unsafe {
            let n = pcm.frameLength() as usize;
            if n == 0 {
                let _ = tx.send(None);
                return;
            }
            let fmt = pcm.format();
            let rate = fmt.sampleRate() as u32;
            let samples: Vec<i16> = match fmt.commonFormat() {
                AVAudioCommonFormat::PCMFormatInt16 => {
                    let ch = pcm.int16ChannelData();
                    if ch.is_null() {
                        Vec::new()
                    } else {
                        std::slice::from_raw_parts((*ch).as_ptr(), n).to_vec()
                    }
                }
                AVAudioCommonFormat::PCMFormatFloat32 => {
                    let ch = pcm.floatChannelData();
                    if ch.is_null() {
                        Vec::new()
                    } else {
                        std::slice::from_raw_parts((*ch).as_ptr(), n).iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
                    }
                }
                _ => Vec::new(),
            };
            let _ = tx.send(Some((rate, samples)));
        }
    });
    unsafe { synth.writeUtterance_toBufferCallback(&utterance, RcBlock::as_ptr(&block)) };
    let mut rate = 22_050;
    let mut all: Vec<i16> = Vec::new();
    loop {
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(Some((r, s))) => {
                rate = r;
                all.extend(s);
            }
            Ok(None) => break,
            Err(_) => return Err("The iPhone's voice didn't answer.".into()),
        }
    }
    drop(synth);
    if all.is_empty() {
        return Err("The iPhone's voice said nothing.".into());
    }
    std::fs::write(out, wav(rate, &all)).map_err(|e| e.to_string())
}

/// A mono 16-bit WAV.
pub fn wav(rate: u32, samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut v = Vec::with_capacity(44 + data as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes()); // PCM
    v.extend_from_slice(&1u16.to_le_bytes()); // mono
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        v.extend_from_slice(&s.to_le_bytes());
    }
    v
}
