# ======================================================================
# autostart_windows.ps1 - Miroir Windows de service_linux.sh
#
# Recompile le proxy (cargo build --release) puis l'enregistre comme
# tâche planifiée "llm-proxy" : démarrage à l'ouverture de session de
# l'utilisateur courant, redémarrage automatique en cas d'échec. Windows
# n'offre pas d'équivalent direct à "systemd --user" : un simple exe
# console ne peut pas s'enregistrer comme vrai service SCM (sc.exe create)
# sans implémenter l'API Service Control Manager, ce que llm-proxy ne fait
# pas. Le Planificateur de tâches avec déclencheur "à l'ouverture de
# session" reproduit le même comportement (démarrage automatique par
# utilisateur, sans droits administrateur) sans dépendance externe
# (pas de NSSM, pas de PM2/Node.js).
#
# Si la tâche existe déjà : arrêt, mise à jour du binaire, redémarrage.
# Sinon : proposition de création (copie du binaire, .env depuis
# .env.example si absent, enregistrement de la tâche).
#
# Usage : .\services\autostart_windows.ps1
#
# Encodage : UTF-8 avec BOM, obligatoire pour PowerShell 5.1 (sans BOM, il
# interprète un .ps1 en Windows-1252 et corrompt les caractères accentués) ;
# pwsh/PowerShell 7+ lit correctement les deux formes.
#
# Auteur : O. Booklage
# Date : Juillet 2026
# Licence : Licence Ouverte 2.0 (Etalab)
# ======================================================================

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# Se placer à la racine du dépôt (le script est dans services/).
Set-Location (Join-Path $PSScriptRoot '..')

$TaskName   = 'llm-proxy'
$InstallDir = Join-Path $env:LOCALAPPDATA 'llm-proxy'
$BinDest    = Join-Path $InstallDir 'llm-proxy.exe'
$EnvFile    = Join-Path $InstallDir '.env'
$BinSrc     = 'target\release\llm-proxy.exe'

# Lit le champ Machine de l'en-tête PE (offset donné par e_lfanew à 0x3C)
# pour vérifier que le binaire compilé correspond à l'architecture de la
# machine, même garde-fou que le contrôle "file -b" de service_linux.sh.
function Get-ExeMachineType {
    param([string]$Path)
    $stream = [System.IO.File]::OpenRead($Path)
    try {
        $reader = New-Object System.IO.BinaryReader($stream)
        $stream.Seek(0x3C, 'Begin') | Out-Null
        $peOffset = $reader.ReadUInt32()
        $stream.Seek($peOffset + 4, 'Begin') | Out-Null
        return $reader.ReadUInt16()
    } finally {
        $stream.Close()
    }
}

$ArchMachineMap = @{ 'AMD64' = 0x8664; 'ARM64' = 0xAA64 }
$Arch = $env:PROCESSOR_ARCHITECTURE
if (-not $ArchMachineMap.ContainsKey($Arch)) {
    Write-Error "Architecture non prise en charge par ce script ($Arch)."
    exit 1
}

Write-Host "=== Compilation (cargo build --release) sur $Arch ==="
cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

if (-not (Test-Path $BinSrc)) {
    Write-Error "Binaire absent après compilation ($BinSrc)."
    exit 1
}

$MachineType = Get-ExeMachineType -Path $BinSrc
if ($MachineType -ne $ArchMachineMap[$Arch]) {
    $message = "Le binaire compilé (machine 0x{0:X4}) ne correspond pas à l'architecture de la machine ($Arch)." -f $MachineType
    Write-Error $message
    exit 1
}

$TacheExistante = Get-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue

if ($TacheExistante) {
    Write-Host "=== Tâche $TaskName détectée : mise à jour ==="

    Write-Host "-- Arrêt de la tâche --"
    Stop-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue

    Write-Host "-- Copie du binaire vers $BinDest --"
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Copy-Item -Path $BinSrc -Destination $BinDest -Force

    Write-Host "-- Redémarrage de la tâche --"
    Start-ScheduledTask -TaskName $TaskName

    Write-Host ''
    Get-ScheduledTaskInfo -TaskName $TaskName | Format-List
} else {
    Write-Host "=== Aucune tâche $TaskName installée ==="
    $reponse = Read-Host 'Installer et démarrer la tâche maintenant ? [o/N]'
    if ($reponse -match '^(o|oui)$') {
        Write-Host "-- Préparation de $InstallDir --"
        New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

        if (-not (Test-Path $EnvFile)) {
            Copy-Item -Path '.env.example' -Destination $EnvFile
            Write-Host "ATTENTION : $EnvFile créé depuis .env.example, à compléter (ALBERT_API_KEY notamment)."
        }

        Write-Host "-- Copie du binaire vers $BinDest --"
        Copy-Item -Path $BinSrc -Destination $BinDest -Force

        Write-Host "-- Enregistrement de la tâche planifiée $TaskName --"
        $action    = New-ScheduledTaskAction -Execute $BinDest -WorkingDirectory $InstallDir
        $trigger   = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME
        $principal = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Limited
        $settings  = New-ScheduledTaskSettingsSet -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) `
            -StartWhenAvailable -ExecutionTimeLimit ([TimeSpan]::Zero)

        Register-ScheduledTask -TaskName $TaskName -Action $action -Trigger $trigger `
            -Principal $principal -Settings $settings `
            -Description 'Proxy local de correction des tool calls Albert (Qwen3-Coder)' | Out-Null

        Write-Host "-- Démarrage --"
        Start-ScheduledTask -TaskName $TaskName

        Write-Host ''
        Get-ScheduledTaskInfo -TaskName $TaskName | Format-List
    } else {
        Write-Host 'Installation ignorée. Binaire compilé mais tâche non modifiée.'
    }
}
