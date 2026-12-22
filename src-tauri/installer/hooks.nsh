; "Sticky note" in the desktop's New menu (src/new_menu.rs) would otherwise
; stay behind and start a program that is gone. An update keeps it.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "Software\Classes\.winknife-note"
    DeleteRegKey HKCU "Software\Classes\WinKnife.Note"
  ${EndIf}
!macroend
