# ======================================================================
# autostart_windows.ps1 - Miroir Windows de service_linux.sh
#
# Enregistre le proxy comme tâche planifiée "llm-proxy" : démarrage à
# l'ouverture de session de l'utilisateur courant, redémarrage automatique
# en cas d'échec.
#
# Il installe le binaire qu'on lui donne : celui de l'archive de release, ou
# celui d'une compilation locale.
#
# Le Planificateur de tâches tient lieu de systemd --user. Un exe console
# s'enregistre comme vrai service SCM à condition d'implémenter l'API Service
# Control Manager, que llm-proxy laisse de côté ; un déclencheur "à l'ouverture
# de session" donne le même résultat, par utilisateur et sans droits
# administrateur.
#
# Si la tâche existe déjà : arrêt, mise à jour du binaire, redémarrage.
# Sinon : proposition de création (copie du binaire, .env depuis
# .env.example si absent, enregistrement de la tâche).
#
# Il demande si la fenêtre du proxy doit rester visible. Masquée, la tâche
# lance le binaire par wscript, qui n'ouvre pas de console. Une console visible
# se ferme d'un clic, et le proxy avec elle.
#
# Usage : .\autostart_windows.ps1 [chemin du binaire]
#         défaut : le llm-proxy.exe posé à côté du script
#
# Encodage : UTF-8 avec BOM, obligatoire pour PowerShell 5.1 (sans BOM, il
# interprète un .ps1 en Windows-1252 et corrompt les caractères accentués) ;
# pwsh/PowerShell 7+ lit correctement les deux formes.
#
# Auteur : O. Booklage
# Date : Juillet 2026
# Licence : Licence Ouverte 2.0 (Etalab)
# ======================================================================

param([string]$Binaire)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# Le chemin donné en argument est relatif au répertoire de l'appelant : le
# rendre absolu avant de se déplacer, sinon il serait cherché dans services\.
$BinSrc = if ($Binaire) {
    if (Test-Path -LiteralPath $Binaire) {
        (Resolve-Path -LiteralPath $Binaire).Path
    } else {
        $Binaire
    }
} else {
    Join-Path $PSScriptRoot 'llm-proxy.exe'
}

Set-Location $PSScriptRoot

$TaskName   = 'llm-proxy'
$InstallDir = Join-Path $env:LOCALAPPDATA 'llm-proxy'
$BinDest    = Join-Path $InstallDir 'llm-proxy.exe'
$EnvFile    = Join-Path $InstallDir '.env'

if (-not (Test-Path $BinSrc)) {
    Write-Error @"
Binaire introuvable ($BinSrc).
Poser le llm-proxy.exe de l'archive de release à côté de ce script, ou donner
son chemin en argument.
"@
    exit 1
}

# Lit le champ Machine de l'en-tête PE (offset donné par e_lfanew à 0x3C)
# pour vérifier que le binaire correspond à l'architecture de la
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

Write-Host "=== Binaire à installer : $BinSrc ==="

$MachineType = Get-ExeMachineType -Path $BinSrc
if ($MachineType -ne $ArchMachineMap[$Arch]) {
    $message = "Le binaire (machine 0x{0:X4}) ne correspond pas à l'architecture de la machine ($Arch)." -f $MachineType
    Write-Error $message
    exit 1
}

# Identités tentées dans cet ordre pour désigner le compte. Le nom qualifié
# (MACHINE\utilisateur) est lisible ; le SID sert de repli, il se résout
# toujours. $env:USERNAME rend un 0x80070534, ERROR_NONE_MAPPED : le dossier de
# profil ne porte pas toujours le nom du compte.
$Compte = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
$Sid    = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value

$VbsPath = Join-Path $InstallDir 'lancer-cache.vbs'

# Demande si la console doit rester visible. Rend $true ou $false.
function Read-Visible {
    param([bool]$Defaut)
    $invite = if ($Defaut) {
        'Afficher la fenêtre du proxy au démarrage ? [O/n]'
    } else {
        'Afficher la fenêtre du proxy au démarrage ? [o/N]'
    }
    # Trim : la réponse peut porter un espace parasite, au clavier comme par
    # une redirection. Le test étant ancré, "o " tomberait sinon en défaut.
    $reponse = (Read-Host $invite).Trim()
    if ($reponse -match '^(o|oui)$') { return $true }
    if ($reponse -match '^(n|non)$') { return $false }
    return $Defaut
}

# L'action de la tâche. Fenêtre visible : le binaire directement. Fenêtre
# masquée : wscript le lance avec un mode d'affichage nul, sans console.
#
# LogonType reste Interactive dans les deux cas. S4U ferait tourner la tâche
# hors du bureau, mais échoue en 0x80070534 sur un compte Microsoft, Windows ne
# sachant pas mapper le compte pour ce mode.
# Arrête le proxy puis installe le binaire.
#
# Stop-ScheduledTask termine l'action lancée, pas toujours ce qu'elle a
# elle-même démarré : en mode masqué, llm-proxy est un fils de wscript et peut
# survivre. On le termine donc par son nom, et la copie réessaie le temps que
# Windows libère le handle du binaire.
function Copy-Binaire {
    Get-Process -Name 'llm-proxy' -ErrorAction SilentlyContinue |
        Stop-Process -Force -ErrorAction SilentlyContinue

    foreach ($essai in 1..10) {
        try {
            Copy-Item -Path $BinSrc -Destination $BinDest -Force
            return
        } catch {
            if ($essai -eq 10) { throw }
            Start-Sleep -Milliseconds 300
        }
    }
}

function New-ActionTache {
    param([bool]$Visible)
    if ($Visible) {
        return New-ScheduledTaskAction -Execute $BinDest -WorkingDirectory $InstallDir
    }
    # Le troisième argument à True fait attendre wscript jusqu'à la fin du
    # proxy. La tâche reste donc "en cours d'exécution" tant qu'il tourne, et un
    # plantage la fait échouer, ce qui déclenche le redémarrage automatique.
    # Avec False, wscript rendait la main aussitôt : la tâche se terminait avec
    # succès et plus rien ne surveillait le proxy.
    # Le taskkill préalable rend Start-ScheduledTask capable de redémarrer.
    # Stop-ScheduledTask ne termine que wscript : le proxy lui survit, garde le
    # port 8080, et l'instance suivante meurt sans que rien ne le signale.
    Set-Content -Path $VbsPath -Encoding ASCII -Value @"
' Lance llm-proxy sans fenêtre de console. Écrit par autostart_windows.ps1.
CreateObject("WScript.Shell").Run "taskkill /F /IM llm-proxy.exe", 0, True
CreateObject("WScript.Shell").Run """$BinDest""", 0, True
"@
    return New-ScheduledTaskAction -Execute 'wscript.exe' `
        -Argument "//nologo `"$VbsPath`"" -WorkingDirectory $InstallDir
}

$TacheExistante = Get-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue

if ($TacheExistante) {
    Write-Host "=== Tâche $TaskName détectée : mise à jour ==="

    Write-Host "-- Arrêt de la tâche --"
    Stop-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue

    Write-Host "-- Copie du binaire vers $BinDest --"
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Copy-Binaire

    # La tâche lance wscript quand la fenêtre est masquée, le binaire sinon.
    $Actuel = -not ($TacheExistante.Actions[0].Execute -match 'wscript')
    Write-Host "   Fenêtre actuellement $(if ($Actuel) { 'visible' } else { 'masquée' })."
    $Voulu = Read-Visible -Defaut $Actuel

    if ($Voulu -ne $Actuel) {
        Write-Host "-- Passage en fenêtre $(if ($Voulu) { 'visible' } else { 'masquée' }) --"
        Set-ScheduledTask -TaskName $TaskName -Action (New-ActionTache -Visible $Voulu) | Out-Null
    }

    Write-Host "-- Redémarrage de la tâche --"
    Start-ScheduledTask -TaskName $TaskName

    Write-Host ''
    Get-ScheduledTaskInfo -TaskName $TaskName | Format-List
} else {
    Write-Host "=== Aucune tâche $TaskName installée ==="
    $reponse = (Read-Host 'Installer et démarrer la tâche maintenant ? [o/N]').Trim()
    if ($reponse -match '^(o|oui)$') {
        Write-Host "-- Préparation de $InstallDir --"
        New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

        if (-not (Test-Path $EnvFile)) {
            # À côté du script dans l'archive de release, un cran au-dessus
            # dans le dépôt, où le script est sous services\.
            $exemple = @(
                (Join-Path $PSScriptRoot '.env.example'),
                (Join-Path $PSScriptRoot '..\.env.example')
            ) | Where-Object { Test-Path $_ } | Select-Object -First 1

            if (-not $exemple) {
                Write-Host "ATTENTION : .env.example introuvable, $EnvFile est à écrire à la main."
            } else {
                Copy-Item -Path $exemple -Destination $EnvFile
                Write-Host "ATTENTION : $EnvFile créé depuis .env.example, à compléter (ALBERT_API_KEY notamment)."
            }
        }

        Write-Host "-- Copie du binaire vers $BinDest --"
        Copy-Binaire

        $Visible = Read-Visible -Defaut $false

        Write-Host "-- Enregistrement de la tâche planifiée $TaskName --"

        $action   = New-ActionTache -Visible $Visible
        $settings = New-ScheduledTaskSettingsSet -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) `
            -StartWhenAvailable -ExecutionTimeLimit ([TimeSpan]::Zero)

        foreach ($id in @($Compte, $Sid)) {
            try {
                $trigger   = New-ScheduledTaskTrigger -AtLogOn -User $id
                $principal = New-ScheduledTaskPrincipal -UserId $id -LogonType Interactive -RunLevel Limited
                Register-ScheduledTask -TaskName $TaskName -Action $action -Trigger $trigger `
                    -Principal $principal -Settings $settings `
                    -Description 'Proxy local de correction des tool calls Albert (Qwen3-Coder)' | Out-Null
                break
            } catch {
                if ($id -eq $Sid) { throw }
                Write-Host "   $id refusé, seconde tentative avec le SID."
            }
        }

        Write-Host "-- Démarrage --"
        Start-ScheduledTask -TaskName $TaskName

        Write-Host ''
        Get-ScheduledTaskInfo -TaskName $TaskName | Format-List
    } else {
        # Code distinct de 0 : un appelant automatisé doit pouvoir séparer
        # l'installation faite du refus, sans lire la sortie.
        Write-Host 'Installation ignorée. Tâche inchangée.'
        exit 2
    }
}

# Rappelé en dernier : le chemin défile sinon au milieu du déroulé, alors que
# c'est la seule chose qui reste à faire.
Write-Host ''
Write-Host '=== Fichier de configuration ==='
Write-Host "  $EnvFile"
Write-Host '  Y renseigner ALBERT_API_KEY, puis relancer la tâche :'
Write-Host "  Stop-ScheduledTask -TaskName $TaskName ; Start-ScheduledTask -TaskName $TaskName"
Write-Host ''
Write-Host "  notepad `"$EnvFile`""
