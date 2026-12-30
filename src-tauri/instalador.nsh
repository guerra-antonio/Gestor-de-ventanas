; Lo que el instalador hace además de copiar el programa.

!macro CERRAR_PROGRAMA
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --salir'
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro CERRAR_PROGRAMA
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro CERRAR_PROGRAMA
  ; Al actualizar se conserva todo.
  ${If} $UpdateMode <> 1
    ; Quita la tarea que lo abre con permisos de administrador, si existe.
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --tarea=no'
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${PRODUCTNAME}"
    ; Casilla «Eliminar los datos de aplicación».
    ${If} $DeleteAppDataCheckboxState = 1
      SetShellVarContext current
      RmDir /r "$APPDATA\${PRODUCTNAME}"
    ${EndIf}
  ${EndIf}
!macroend
