// Phone or computer. The Android app adds `window.eSyncAndroid` (see
// MainActivity.kt) for the few things only the phone itself can do.

interface AndroidBridge {
  /** Music started or stopped: keeps the app alive with the screen off. */
  playing(on: boolean, title: string): void;
  hasMusicAccess(): boolean;
  askMusicAccess(): void;
  musicFolder(): string;
  openUrl(url: string): void;
  /** Google's sign-in for Google Drive (the token goes to the player by itself). */
  driveSignIn?(): void;
  driveError?(): string;
  /** Hide the phone's status and navigation bars (visualizer full screen). */
  immersive?(on: boolean): void;
}

export const android: AndroidBridge | undefined = (window as unknown as { eSyncAndroid?: AndroidBridge }).eSyncAndroid;

export const isPhone = !!android || /Android/i.test(navigator.userAgent);
