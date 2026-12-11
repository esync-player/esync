; Installer hooks (bundle.windows.nsis.installerHooks in tauri.conf.json).
;
; eSync used to be called Rockbox Sync, which installed to
; %LOCALAPPDATA%\Rockbox Sync. eSync installs to %LOCALAPPDATA%\eSync, so the
; first eSync install (normally the app updating itself) moves the Start menu,
; desktop and taskbar shortcuts over to the new copy, then removes the old
; program files and the old "Rockbox Sync" entry in Settings > Apps.
; Settings, the library and everything else the app keeps live under the
; identifier (dev.rbsync.app), which hasn't changed, so they aren't touched.
; On a PC that never had Rockbox Sync, none of this finds anything to do.

!include LogicLib.nsh

!define OLDNAME "Rockbox Sync"
!define OLDUNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLDNAME}"
!define OLDTASKBARPIN "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\${OLDNAME}.lnk"

Var OldDir
Var OldExe
Var OldTmp

; Sets $OldDir and $OldExe to the old copy, or $OldDir to "" if the old
; folder is the one being installed to.
!macro FindOldInstall
  ReadRegStr $OldDir SHCTX "${OLDUNINSTKEY}" "UninstallString"
  ${If} $OldDir != ""
    StrCpy $OldTmp $OldDir 1
    ${If} $OldTmp == '"'
      StrCpy $OldDir $OldDir -1 1
    ${EndIf}
    ${GetParent} $OldDir $OldDir
  ${Else}
    StrCpy $OldDir "$LOCALAPPDATA\${OLDNAME}"
  ${EndIf}
  ReadRegStr $OldExe SHCTX "${OLDUNINSTKEY}" "MainBinaryName"
  ${If} $OldExe == ""
    StrCpy $OldExe "rockbox-sync.exe"
  ${EndIf}
  ${If} $OldDir == $INSTDIR
    StrCpy $OldDir ""
  ${EndIf}
!macroend

; Close the old copy if it's still open (an update starts the installer as
; the old app exits). The new copy wouldn't start next to it otherwise: only
; one can run at a time.
!macro NSIS_HOOK_PREINSTALL
  !insertmacro FindOldInstall
  ${If} $OldDir != ""
  ${AndIf} ${FileExists} "$OldDir\$OldExe"
    !insertmacro CheckIfAppIsRunning "$OldDir\$OldExe" "${OLDNAME}"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro FindOldInstall

  ; Start menu and desktop: swap each old shortcut for an eSync one. (An
  ; update doesn't make new shortcuts on its own.)
  ${If} ${FileExists} "$SMPROGRAMS\${OLDNAME}.lnk"
    Delete "$SMPROGRAMS\${OLDNAME}.lnk"
    ${IfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}
  ${EndIf}
  ${If} ${FileExists} "$DESKTOP\${OLDNAME}.lnk"
    Delete "$DESKTOP\${OLDNAME}.lnk"
    ${IfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
      CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
  ${EndIf}
  ; A taskbar pin can't be made by an installer, so keep the existing one
  ; and point it at the new copy.
  ${If} ${FileExists} "${OLDTASKBARPIN}"
    !insertmacro SetShortcutTarget "${OLDTASKBARPIN}" "$INSTDIR\${MAINBINARYNAME}.exe"
  ${EndIf}

  ; The old program files: only the two files the old installer put there.
  ${If} $OldDir != ""
  ${AndIf} ${FileExists} "$OldDir\$OldExe"
    StrCpy $OldTmp 0
    ${Do}
      Delete "$OldDir\$OldExe"
      ${IfNot} ${FileExists} "$OldDir\$OldExe"
        ${Break}
      ${EndIf}
      IntOp $OldTmp $OldTmp + 1
      ${If} $OldTmp >= 20
        ${Break}
      ${EndIf}
      Sleep 500
    ${Loop}
  ${EndIf}
  ; If the old program couldn't be deleted, keep its uninstaller and Apps
  ; entry so it can still be removed by hand.
  ${If} $OldDir != ""
  ${AndIfNot} ${FileExists} "$OldDir\$OldExe"
    Delete "$OldDir\uninstall.exe"
    RMDir "$OldDir"
    DeleteRegKey SHCTX "${OLDUNINSTKEY}"
    DeleteRegKey SHCTX "Software\${OLDNAME}\${OLDNAME}"
    DeleteRegKey /ifempty SHCTX "Software\${OLDNAME}"
  ${EndIf}
!macroend
