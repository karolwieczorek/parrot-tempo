; Adds a "Requirements" page that shows whether Microsoft's Visual C++ runtime is
; installed. The app can't start without it, but installing is never blocked.
;
; Tauri's template includes this file before it declares any page, so this page
; comes first. The template's own variables, such as $PassiveMode, don't exist yet.

!ifndef VCRUNTIME_KEY
  !define VCRUNTIME_KEY "SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64"
!endif

; The runtime has to be at least as new as the MSVC tools the app is built with,
; so raise this when building with newer tools.
!ifndef VCRUNTIME_MIN_VERSION
  !define VCRUNTIME_MIN_VERSION "14.50"
!endif

!ifndef VCRUNTIME_URL
  !define VCRUNTIME_URL "https://aka.ms/vc14/vc_redist.x64.exe"
!endif

Var VCRuntimeStatus
Var VCRuntimeNote
Var VCRuntimeStatusLabel
Var VCRuntimeNoteLabel

Page custom VCRuntimePage VCRuntimePageLeave

; Sets $VCRuntimeStatus, and $VCRuntimeNote to the warning or to "" if valid.
Function VCRuntimeCheck
  Push $0
  Push $1
  Push $2

  SetRegView 64
  ClearErrors
  ReadRegDWORD $0 HKLM "${VCRUNTIME_KEY}" "Installed"
  ReadRegDWORD $1 HKLM "${VCRUNTIME_KEY}" "Major"
  ReadRegDWORD $2 HKLM "${VCRUNTIME_KEY}" "Minor"
  SetRegView lastused

  StrCpy $VCRuntimeNote "You can install anyway, but Parrot Tempo won't start until the runtime is installed."
  ${If} ${Errors}
  ${OrIf} $0 <> 1
    StrCpy $VCRuntimeStatus "Invalid (not installed)"
  ${Else}
    StrCpy $1 "$1.$2"
    ; 2 means that the second version is newer. A major version above 14 is valid.
    ${VersionCompare} "$1" "${VCRUNTIME_MIN_VERSION}" $0
    ${If} $0 = 2
      StrCpy $VCRuntimeStatus "Invalid ($1 is too old)"
    ${Else}
      StrCpy $VCRuntimeStatus "Valid ($1 installed)"
      StrCpy $VCRuntimeNote ""
    ${EndIf}
  ${EndIf}

  Pop $2
  Pop $1
  Pop $0
FunctionEnd

Function VCRuntimePage
  ; Passive installs show no pages that wait for the user.
  Push $0
  ${GetOptions} $CMDLINE "/P" $0
  Pop $0
  ${IfNot} ${Errors}
    Abort
  ${EndIf}

  !insertmacro MUI_HEADER_TEXT "Requirements" ""
  Call VCRuntimeCheck

  Push $0
  nsDialogs::Create 1018
  Pop $0

  ${NSD_CreateLabel} 0 0 100% 20u "Parrot Tempo needs Microsoft's Visual C++ runtime (${VCRUNTIME_MIN_VERSION} or newer)."
  Pop $0

  ${NSD_CreateLabel} 0 28u 45u 10u "Status:"
  Pop $0
  ${NSD_CreateLabel} 45u 28u -45u 10u "$VCRuntimeStatus"
  Pop $VCRuntimeStatusLabel

  ${NSD_CreateLabel} 0 44u 45u 10u "Download:"
  Pop $0
  ${NSD_CreateLink} 45u 44u -45u 10u "${VCRUNTIME_URL}"
  Pop $0
  ${NSD_OnClick} $0 VCRuntimeOpenLink

  ${NSD_CreateLabel} 0 64u 100% 20u "$VCRuntimeNote"
  Pop $VCRuntimeNoteLabel
  Pop $0

  ${NSD_CreateTimer} VCRuntimeRefresh 1000
  nsDialogs::Show
FunctionEnd

Function VCRuntimePageLeave
  ${NSD_KillTimer} VCRuntimeRefresh
FunctionEnd

; Runs every second while the page is open.
Function VCRuntimeRefresh
  Push $0
  StrCpy $0 $VCRuntimeStatus
  Call VCRuntimeCheck
  ${If} $VCRuntimeStatus != $0
    ${NSD_SetText} $VCRuntimeStatusLabel "$VCRuntimeStatus"
    ${NSD_SetText} $VCRuntimeNoteLabel "$VCRuntimeNote"
  ${EndIf}
  Pop $0
FunctionEnd

Function VCRuntimeOpenLink
  ; nsDialogs passes the link's handle on the stack.
  Exch $0
  Pop $0
  ExecShell "open" "${VCRUNTIME_URL}"
FunctionEnd
