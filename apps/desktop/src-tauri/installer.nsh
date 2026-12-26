; Following moves in the background is started through the Run key of the current user.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "PathRescue"
  ${EndIf}
!macroend
