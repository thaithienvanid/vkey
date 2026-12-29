; Hooks of the Tauri installer. The installer already runs as administrator, so registering the
; engine here needs no second approval. The engine copies itself out of $INSTDIR\engine when it is
; registered, because applications keep the registered DLL open and it could not be replaced.

!define APPPATHKEY "Software\Microsoft\Windows\CurrentVersion\App Paths\vkey-settings.exe"

; The installer is a 32-bit program: Sysnative is the 64-bit System32.
!macro RunRegsvr32 SWITCHES
  ExecWait '"$WINDIR\Sysnative\regsvr32.exe" /s ${SWITCHES} "$INSTDIR\engine\vkey_tsf.dll"' $0
  ${If} ${Errors}
  ${OrIf} $0 <> 0
    ; VKey settings, which opens next, offers to install the engine again.
    DetailPrint "regsvr32 ${SWITCHES}: $0"
    SetErrorLevel 1
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; The engine opens the settings application through this key.
  WriteRegStr HKLM "${APPPATHKEY}" "" "$INSTDIR\${MAINBINARYNAME}.exe"
  !insertmacro RunRegsvr32 "/n /i"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    !insertmacro RunRegsvr32 "/u /n /i"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegKey HKLM "${APPPATHKEY}"
    ; Tauri keeps the installation directory here unless the user deletes their data.
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"
    ${If} $DeleteAppDataCheckboxState = 1
      SetShellVarContext current
      RMDir /r "$APPDATA\vkey"
      SetShellVarContext all
    ${EndIf}
  ${EndIf}
!macroend
