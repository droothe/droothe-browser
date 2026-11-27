Var InstallDdm

!macro NSIS_HOOK_PREINSTALL
  StrCpy $InstallDdm "1"
  IfSilent ddm_install_done
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON1 "Droothe Browser ile Droothe Download Manager (DDM) da kurulsun mu?$\r$\n$\r$\nYes: Browser indirmeleri DDM'ye aktarir.$\r$\nNo: Browser'in kendi indirme davranisi kullanilir." IDYES ddm_install_done
  StrCpy $InstallDdm "0"
  ddm_install_done:
!macroend

!macro NSIS_HOOK_POSTINSTALL
  StrCmp $InstallDdm "1" ddm_install_kept
  Delete "$INSTDIR\resources\ddm-manager.exe"
  ddm_install_kept:
!macroend
