# eSync privacy policy

_Last updated: December 24, 2026_

eSync is a free, open-source music player and library manager. It runs on your
own computer and phone. There is no eSync server, no account, no ads and no
tracking.

## What eSync reads

- **Your music files and playlists**, in the folders you choose, to show and play them.
- **Google Drive (phone app, only if you sign in)**: eSync reads the music folder you
  pick on your Drive so it can list and play your songs, and it writes one small file
  (`.esync/phone-library.db`) in that folder so your ratings and play counts reach
  eSync on your computer. It doesn't read, change or share anything else in your Drive.
- **Dropbox, OneDrive or a WebDAV server such as Nextcloud (phone app, only if you sign
  in)**: the same as for Google Drive. eSync reads the music folder you pick and writes
  its small `.esync` files there. Your sign-in (or, for WebDAV, the server address, user
  name and password you type) is kept only in eSync's private storage on your phone.

## Where your data goes

- Everything eSync knows about your library (ratings, play counts, listening history,
  DJ settings) is stored on your own devices, and in your own cloud storage (Google Drive,
  Dropbox, OneDrive or your WebDAV server) if you use it with the phone app.
- Nothing is sent to the eSync developers or to anyone else.
- eSync's use of information received from Google APIs adheres to the
  [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy),
  including the Limited Use requirements.

## Other services eSync contacts

- **GitHub**, to check for eSync updates.
- **MusicBrainz, Wikidata and music news feeds**, if you use the DJ's news and
  artist-fact features. These requests contain artist names from your library, not
  anything that identifies you.
- **LRCLIB** (lrclib.net), only if you turn on "Find lyrics online". For each song you play that has no
  timed lyrics of its own, eSync sends its artist, title, album and length, not anything that identifies you.
- **Google sign-in and the Google Drive API**, only on the phone and only if you sign in.
- **Dropbox, Microsoft (OneDrive) or your WebDAV server**, only on the phone and only if
  you sign in to that service.

## Removing your data

Uninstall eSync and delete its folder (and the `.esync` folder in your music library,
if you used cloud sharing). To withdraw eSync's access, remove eSync at
<https://myaccount.google.com/permissions> (Google Drive),
<https://www.dropbox.com/account/connected_apps> (Dropbox) or
<https://account.live.com/consent/Manage> (OneDrive), or delete the app password
you made for it on your WebDAV server.

## Questions

Open an issue at <https://github.com/esync-player/esync/issues>.
