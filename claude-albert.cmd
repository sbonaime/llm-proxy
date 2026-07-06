@echo off
REM ====================================================================
REM claude-albert.cmd - Lanceur double-clic de Claude Code vers llm-proxy
REM
REM Positionne le repertoire courant a l'emplacement du script, puis
REM invoque claude-albert.ps1 avec ExecutionPolicy Bypass strictement
REM local a cette invocation. Aucun parametre.
REM
REM Suppose que llm-proxy tourne deja (voir claude-albert.ps1).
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
    echo Une erreur s'est produite au demarrage. Voir le message ci-dessus.
    pause
)
