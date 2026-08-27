@echo off
chcp 65001 >nul
REM ====================================================================
REM claude-albert.cmd - Lanceur double-clic de Claude Code vers llm-proxy
REM
REM Positionne le répertoire courant à l'emplacement du script, puis
REM invoque claude-albert.ps1 avec ExecutionPolicy Bypass strictement
REM local à cette invocation. Aucun paramètre.
REM
REM Suppose que llm-proxy tourne déjà (voir claude-albert.ps1).
REM
REM Encodage : UTF-8 sans BOM (un BOM casse la lecture de @echo off par
REM cmd.exe). La page de code est basculée en UTF-8 (chcp 65001) avant tout
REM affichage de texte accentué.
REM
REM Auteur : O. Booklage
REM Date : Juillet 2026
REM Licence : Licence Ouverte 2.0 (Etalab)
REM ====================================================================
title Claude Code - Albert
cd /d "%~dp0"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File ".\claude-albert.ps1"
if errorlevel 1 (
    echo.
    echo Une erreur s'est produite au démarrage. Voir le message ci-dessus.
    pause
)
