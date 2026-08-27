@echo off
chcp 65001 >nul
REM ====================================================================
REM autostart_windows.cmd - Lanceur double-clic de autostart_windows.ps1
REM
REM Positionne le répertoire courant à l'emplacement du script, puis
REM invoque autostart_windows.ps1 avec ExecutionPolicy Bypass strictement
REM local à cette invocation. Aucun paramètre. Un .ps1 seul ne s'exécute
REM pas au double-clic sous Windows (ouverture dans un éditeur par
REM défaut, et la politique d'exécution par défaut le bloquerait de
REM toute façon) : ce .cmd est le point d'entrée à double-cliquer.
REM
REM Encodage : UTF-8 sans BOM (un BOM casse la lecture de @echo off par
REM cmd.exe). La page de code est basculée en UTF-8 (chcp 65001) avant tout
REM affichage de texte accentué.
REM
REM Auteur : O. Booklage
REM Date : Juillet 2026
REM Licence : Licence Ouverte 2.0 (Etalab)
REM ====================================================================
title llm-proxy - Installation/mise à jour du démarrage automatique
cd /d "%~dp0"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File ".\autostart_windows.ps1"
if errorlevel 1 (
    echo.
    echo Une erreur s'est produite. Voir le message ci-dessus.
)
pause
