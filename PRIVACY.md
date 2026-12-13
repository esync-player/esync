# eSync privacy policy

_Last updated: December 12, 2026_

eSync is a free, open-source music player and library manager. It runs on your
own computer and phone. There is no eSync server, no account, no ads and no
tracking.

## What eSync reads

- **Your music files and playlists**, in the folders you choose, to show and play them.
- **Google Drive (phone app, only if you sign in)**: eSync reads the music folder you
  pick on your Drive so it can list and play your songs, and it writes one small file
  (`.esync/phone-library.db`) in that folder so your ratings and play counts reach
  eSync on your computer. It doesn't read, change or share anything else in your Drive.

## Where your data goes

- Everything eSync knows about your library (ratings, play counts, listening history,
  DJ settings) is stored on your own devices, and in your own Google Drive if you turn
  on Drive sharing.
- Nothing is sent to the eSync developers or to anyone else.
- eSync's use of information received from Google APIs adheres to the
  [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy),
  including the Limited Use requirements.

## Other services eSync contacts

- **GitHub**, to check for eSync updates.
- **MusicBrainz, Wikidata and music news feeds**, if you use the DJ's news and
  artist-fact features. These requests contain artist names from your library, not
  anything that identifies you.
- **Google sign-in and the Google Drive API**, only on the phone and only if you sign in.

## Removing your data

Uninstall eSync and delete its folder (and the `.esync` folder in your music library,
if you used Drive sharing). To withdraw eSync's access to Google Drive, open
<https://myaccount.google.com/permissions> and remove eSync.

## Questions

Open an issue at <https://github.com/esync-player/esync/issues>.
