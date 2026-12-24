; Quinti: additions to the installer that Tauri generates.
;
; Opening the installer of a newer version updates Quinti without asking anything: it closes the
; app, installs over it and opens it again. Installing for the first time, or again the same
; version, shows the usual pages.

!define QUINTI_UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Quinti"
!define MUI_CUSTOMFUNCTION_GUIINIT QuintiUpdateWithoutAsking

Var QuintiInstalled
Var QuintiNew
Var QuintiCompared

Function QuintiUpdateWithoutAsking
  ; Versions up to 1.1.5 kept the folder under another name: stay where they were installed
  ${If} $INSTDIR == "$LOCALAPPDATA\${PRODUCTNAME}"
    ReadRegStr $QuintiInstalled HKCU "Software\github\Quinti" ""
    ${If} $QuintiInstalled != ""
      StrCpy $INSTDIR $QuintiInstalled
    ${EndIf}
  ${EndIf}
  ClearErrors

  ; Already updating, or launched by someone who chose the mode
  ${GetOptions} $CMDLINE "/P" $QuintiCompared
  ${IfNot} ${Errors}
    Return
  ${EndIf}
  ClearErrors
  ReadRegStr $QuintiInstalled HKCU "${QUINTI_UNINSTALL_KEY}" "DisplayVersion"
  ${If} $QuintiInstalled == ""
    Return
  ${EndIf}
  ; Version of this very file, such as 1.2.0.0
  GetDLLVersion "$EXEPATH" $0 $1
  ${If} ${Errors}
    ClearErrors
    Return
  ${EndIf}
  IntOp $2 $0 / 0x00010000
  IntOp $3 $0 & 0x0000FFFF
  IntOp $4 $1 / 0x00010000
  StrCpy $QuintiNew "$2.$3.$4"
  ${VersionCompare} "$QuintiNew" "$QuintiInstalled" $QuintiCompared
  ${If} $QuintiCompared = 1
    Exec '"$EXEPATH" /P /UPDATE /R'
    Quit
  ${EndIf}
FunctionEnd

!macro NSIS_HOOK_PREINSTALL
  ; Quinti stays next to the clock when its window is closed, so it is usually running. Its
  ; open documents, saved or not, are offered again the next time it starts.
  nsis_tauri_utils::KillProcessCurrentUser "${MAINBINARYNAME}.exe"
  Pop $0
  ${If} $0 = 0
    ; Until Windows lets go of the file
    Sleep 800
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Versions up to 1.1.5 kept the folder under another name
  DeleteRegKey HKCU "Software\github\Quinti"
  DeleteRegKey /ifempty HKCU "Software\github"
!macroend
